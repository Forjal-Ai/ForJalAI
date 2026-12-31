//! Catálogo dinámico remoto de motores mediante GitHub Releases (T1.3).
//!
//! # Qué es
//!
//! Consulta de **solo lectura** de las releases publicadas de un motor en su
//! fuente oficial —asociada de forma tipada y declarativa en la definición del
//! motor ([`super::registry::EngineSource`])— para informar de qué versiones
//! existen y dónde se publican. Es un CATÁLOGO: informa; no descarga paquetes,
//! no instala, no ejecuta nada y no modifica instalaciones. El ciclo de vida
//! sigue siendo exclusivo del supervisor (`processes`) y las instalaciones
//! locales las descubre [`super::discovery`] (T1.2), que este módulo reutiliza
//! para señalar *posibles* actualizaciones.
//!
//! Fuente oficial inicial: **Basalt** (`jesdga95/basalt`), verificada por dos
//! vías antes de codificarla (ver el comentario de la definición en
//! `registry.rs`): documentación fiable del propio motor (README empaquetado
//! con el paquete oficial 0.7.0 y su `docs/platforms.md`) y una consulta real
//! de solo lectura a la GitHub API (2026-12-08). Las integraciones planificadas
//! NO tienen fuente declarada: no se anuncian ni se inventan repositorios.
//!
//! # Seguridad (reglas de esta capa)
//!
//! - **HTTPS y destinos oficiales autorizados**: las URLs las construye Rust a
//!   partir de la fuente tipada (`https://api.github.com/repos/<owner>/<repo>/
//!   releases` y `compare`); el frontend solo aporta un identificador de motor
//!   validado contra el registro, NUNCA una URL. El transporte rechaza cualquier otra
//!   forma (esquema, host o segmentos inválidos: `sourceRejected`).
//! - **Sin credenciales**: los repositorios públicos se consultan sin token
//!   alguno; no se solicita ni se adjunta ninguna identidad.
//! - **Sin datos del equipo**: la única cabecera propia es un User-Agent
//!   genérico de la aplicación; no viajan perfiles, hardware ni rutas locales.
//! - **Solo lectura**: no se descargan assets (sus URLs se muestran como dato,
//!   nunca se piden), no se interpreta HTML remoto y ningún metadato externo
//!   se ejecuta: todo lo publicado por la release se trata como DATO NO
//!   CONFIABLE (se valida su forma, se muestra y se descarta lo inválido).
//! - **Cliente separado del de inferencia**: este transporte remoto (HTTPS,
//!   Internet) es independiente del cliente restringido a loopback de
//!   [`super::http`] (HTTP plano, 127.0.0.1): políticas, tiempos y límites
//!   propios; ninguno comparte estado con el otro.
//! - **Sin ampliar la superficie de Tauri**: ni capacidades, ni CSP, ni
//!   permisos nuevos; la interfaz solo ve este módulo por IPC tipado.
//!
//! # Límites (acotamiento deliberado)
//!
//! - Paginación acotada: [`MAX_PAGES`] páginas de [`PER_PAGE`] entradas
//!   (GitHub admite `per_page` ≤ 100; se usa 20 por ser más que suficiente
//!   para catálogos de motores y acotar la respuesta). Alcanzar el límite de
//!   páginas se declara (`truncated`), nunca se oculta.
//! - Tamaño máximo de respuesta por página: [`MAX_RESPONSE_BYTES`]. Si no
//!   cabe, se piden páginas de [`FEWER_PER_PAGE`]: menos versiones, no ninguna.
//! - Tiempos: conexión [`CONNECT_TIMEOUT`], total [`TOTAL_TIMEOUT`] por
//!   petición.
//! - Límite de peticiones: intervalo mínimo de [`MIN_QUERY_INTERVAL_MS`]
//!   entre consultas reales por motor (`cooldown`); dentro del intervalo se
//!   devuelve el estado conservado sin consumir red. Tras un fallo se repite
//!   su motivo, no la espera; sin conexión no se espera, y con las consultas
//!   de esta hora gastadas se espera a la que diga GitHub.
//! - Redirecciones rechazadas (política `none` + rechazo explícito de 3xx),
//!   sin proxy del sistema y sin autenticación.
//!
//! # Caché y honestidad de los datos
//!
//! Por motor, en memoria y en disco ([`super::catalog_store`]): conserva las
//! últimas releases consultadas con su fecha de última consulta exitosa
//! (`fetchedAtMs`) y el resultado del último intento (`lastAttemptMs`). Valen
//! [`FRESH_FOR_MS`] sin volver a preguntar: GitHub contesta 60 consultas por
//! hora a cada conexión a Internet. Si una actualización falla, los resultados
//! anteriores SE CONSERVAN y se etiquetan como antiguos (`stale`), con el
//! error declarado (`error.code`/`error.message`): nunca se muestra un dato
//! viejo como si fuera fresco ni se borra lo bueno ante un fallo de red.
//!
//! # Comparación de versiones
//!
//! Las versiones se comparan NUMÉRICAMENTE por segmentos (`0.10.0` >
//! `0.9.0`; jamás una comparación lexicográfica), con precedencia de
//! prerelease estilo semver cuando los núcleos coinciden. Una versión nueva
//! publicada NO equivale a una versión compatible: la compatibilidad solo se
//! afirma con evidencia (`verified_versions` de la definición); el resto es
//! `unknown`. La versión de una instalación local es SIEMPRE candidata
//! inferida (T1.2): «posible actualización» significa «hay una versión
//! estable publicada más reciente que la candidata instalada», nada más.
//!
//! # Preparación de fases futuras (separación deliberada)
//!
//! Este módulo implementa SOLO el catálogo dinámico. Permanecen separados aquí
//! (y viven en sus propios módulos): manifiestos de compatibilidad y requisitos
//! ([`super::manifest`] + [`super::requirements`], T1.4A), descarga de paquetes
//! ([`super::download`], T1.5A) e instalación ([`super::install`], T1.5A). Las
//! URLs publicadas se muestran como dato en este módulo; la descarga las
//! reconstruye y valida el instalador desde la fuente tipada.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::State;

use super::adapter::BoxFuture;
use super::catalog_store::{self, KeptCatalog};
use super::discovery::DiscoveryWarning;
use super::registry::{
    CapabilitySupport, EngineDefinition, EngineId, EngineInstallation, EngineRegistry,
    EngineSource, VersionBasis, is_github_segment,
};
use super::store::ProfileStore;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Límites del catálogo (constantes documentadas y aplicadas)
// ---------------------------------------------------------------------------

/// Host oficial de la GitHub API: único destino HTTPS autorizado.
const GITHUB_API_HOST: &str = "api.github.com";
/// Páginas de releases consultadas como máximo por actualización.
const MAX_PAGES: usize = 3;
/// Entradas solicitadas por página (`per_page` de la GitHub API; máx. 100).
const PER_PAGE: u32 = 20;
/// Entradas por página cuando no caben más. Con lo que GitHub deja publicar en
/// cada versión (1.000 archivos), cinco siempre caben.
const FEWER_PER_PAGE: u32 = 5;
/// Tamaño máximo admitido de una página de respuesta (16 MiB). Protege la
/// memoria; no dice lo normal, que crece: la página de Strata pasaba de 2 MiB
/// el 2026-12-30, y con ese tope nadie podía instalarla.
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// Tiempo máximo para establecer la conexión HTTPS.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Tiempo máximo total de cada petición.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(20);
/// Número de compilación más alto que se reconoce en un archivo que nombra una
/// compilación (ver [`pointed_build`]).
const MAX_POINTED_BUILD: u32 = 99_999;
/// Intervalo mínimo entre consultas reales por motor (límite de peticiones).
const MIN_QUERY_INTERVAL_MS: u64 = 60_000;
/// Lo consultado vale este tiempo sin volver a preguntar, salvo que lo pida el usuario.
const FRESH_FOR_MS: u64 = 6 * 60 * 60 * 1_000;
/// GitHub renueva las consultas de cada conexión cada hora.
const LONGEST_WAIT_MS: u64 = 60 * 60 * 1_000;
/// User-Agent genérico de la aplicación (única cabecera propia; no revela
/// perfiles, hardware ni rutas).
const USER_AGENT: &str = "ForJalAI";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Errores del catálogo
// ---------------------------------------------------------------------------

/// Error de la consulta del catálogo, con código estable y mensaje legible en
/// español. Nunca representa un fallo de IPC: viaja dentro del informe
/// ([`CatalogReport::error`]) para que la interfaz muestre el error real y
/// conserve los datos anteriores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    /// Sin conexión alcanzable con la fuente oficial (DNS, red caída…).
    Unreachable,
    /// La fuente no respondió dentro del tiempo máximo.
    Timeout,
    /// La API respondió con un código HTTP de error.
    HttpStatus(u16),
    /// Límite de peticiones de la GitHub API alcanzado (403/429), y cuándo
    /// vuelve a contestar si lo dice (epoch ms).
    RateLimited(Option<u64>),
    /// La respuesta supera el tamaño máximo permitido.
    TooLarge,
    /// La respuesta es una redirección (prohibido en esta capa).
    Redirect,
    /// La respuesta no es JSON válido o no tiene la estructura esperada.
    InvalidResponse,
    /// La fuente no es un destino autorizado (política de URLs): rechazo
    /// interno; en producción es inalcanzable (las URLs las construye Rust).
    SourceRejected(UiText),
    /// Intervalo mínimo de peticiones aún vigente (límite del lado cliente).
    Cooldown(u64),
    /// Cualquier otro fallo no clasificable.
    Other,
}

impl CatalogError {
    /// Código estable (camelCase) para que la interfaz diferencie el fallo.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::HttpStatus(_) => "httpStatus",
            Self::RateLimited(_) => "rateLimited",
            Self::TooLarge => "tooLarge",
            Self::Redirect => "redirect",
            Self::InvalidResponse => "invalidResponse",
            Self::SourceRejected(_) => "sourceRejected",
            Self::Cooldown(_) => "cooldown",
            Self::Other => "other",
        }
    }
}

impl CatalogError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::Unreachable => UiText::new("catalog.error.unreachable"),
            Self::Timeout => UiText::new("catalog.error.timeout"),
            Self::HttpStatus(code) => UiText::new("catalog.error.httpStatus").int("code", *code),
            Self::RateLimited(None) => UiText::new("catalog.error.rateLimited"),
            Self::RateLimited(Some(until)) => {
                UiText::new("catalog.error.limitedUntil").int("untilMs", *until)
            }
            Self::TooLarge => UiText::new("catalog.error.tooLarge"),
            Self::Redirect => UiText::new("catalog.error.redirect"),
            Self::InvalidResponse => UiText::new("catalog.error.invalidResponse"),
            Self::SourceRejected(reason) => {
                UiText::new("catalog.error.sourceRejected").ui("reason", reason.clone())
            }
            Self::Cooldown(remaining_ms) => UiText::new("catalog.error.cooldown")
                .int("interval", MIN_QUERY_INTERVAL_MS / 1000)
                .int("remaining", remaining_ms.div_ceil(1000)),
            Self::Other => UiText::new("catalog.error.other"),
        }
    }

    /// Como viaja a la interfaz.
    fn info(&self) -> CatalogErrorInfo {
        CatalogErrorInfo {
            code: self.code().to_string(),
            message: self.text(),
        }
    }

    /// Cuánto se espera para repetir la consulta. Sin conexión, nada: no ha
    /// gastado consultas, y quien vuelve a tenerla quiere probar ya. Con las
    /// de esta hora gastadas, hasta que GitHub las renueve.
    fn wait_ms(&self, now: u64) -> u64 {
        match self {
            Self::Unreachable | Self::Timeout => 0,
            Self::RateLimited(Some(until)) => until
                .saturating_sub(now)
                .clamp(MIN_QUERY_INTERVAL_MS, LONGEST_WAIT_MS),
            _ => MIN_QUERY_INTERVAL_MS,
        }
    }
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for CatalogError {}

// ---------------------------------------------------------------------------
// Transporte de páginas de releases (frontera inyectable para pruebas)
// ---------------------------------------------------------------------------

/// Futuro enboxado para el transporte (mismo patrón que [`super::adapter`]).
type FetchFuture<'a, T> = BoxFuture<'a, T>;

/// Transporte de una página de releases. La implementación de producción es
/// [`GithubReleasesTransport`] (HTTPS contra la GitHub API); las pruebas
/// usan dobles con fixtures, de modo que NINGUNA prueba automatizada depende
/// de la disponibilidad de GitHub. El contrato existe para aislar el límite
/// de red, no como proveedor alternativo: las futuras fuentes distintas de
/// GitHub llegarán como variantes de [`EngineSource`] con su transporte real.
pub trait ReleaseTransport: Send + Sync {
    /// Obtiene los bytes de una URL de páginas de releases ya construida.
    /// Implementaciones de producción deben validar la URL contra la
    /// política de destinos autorizados antes de cualquier petición.
    fn fetch_page<'a>(&'a self, url: &'a str) -> FetchFuture<'a, Result<Vec<u8>, CatalogError>>;
}

/// Transporte de producción: solo lectura contra `https://api.github.com`.
///
/// Política aplicada antes de cada petición: esquema `https`, host exactly
/// [`GITHUB_API_HOST`], ruta bajo `/repos/` y segmentos de fuente validados.
/// Cualquier otra URL se rechaza (`sourceRejected`) sin tocar la red.
pub struct GithubReleasesTransport {
    client: reqwest::Client,
}

impl GithubReleasesTransport {
    /// Transporte con los tiempos de producción.
    pub fn new() -> Self {
        // HTTPS con el stack TLS del sistema (Windows: Schannel; ver la
        // justificación de la dependencia en Cargo.toml). Sin redirecciones,
        // sin proxy del sistema y con timeouts acotados.
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent(USER_AGENT)
            .build()
            .expect("el cliente HTTP remoto del catálogo debe poder crearse");
        Self { client }
    }

    /// Construye la URL de una página de releases a partir de la fuente
    /// tipada. Única vía de construcción: el frontend nunca aporta URLs.
    pub fn releases_url(
        source: &EngineSource,
        page: u32,
        per_page: u32,
    ) -> Result<String, CatalogError> {
        Ok(format!(
            "{}?per_page={per_page}&page={page}",
            Self::releases_base(source)?
        ))
    }

    /// URL de UNA release: la estable más reciente (`None`) o la de un tag.
    pub fn release_url(source: &EngineSource, tag: Option<&str>) -> Result<String, CatalogError> {
        let base = Self::releases_base(source)?;
        match tag {
            None => Ok(format!("{base}/latest")),
            Some(tag) if is_github_segment(tag) => Ok(format!("{base}/tags/{tag}")),
            Some(_) => Err(CatalogError::SourceRejected(UiText::new(
                "source.policy.segments",
            ))),
        }
    }

    /// URL que compara el código de dos etiquetas.
    fn compare_url(source: &EngineSource, one: &str, other: &str) -> Result<String, CatalogError> {
        if !is_github_segment(one) || !is_github_segment(other) {
            return Err(CatalogError::SourceRejected(UiText::new(
                "source.policy.segments",
            )));
        }
        let base = Self::repository_base(source)?;
        Ok(format!("{base}/compare/{one}...{other}"))
    }

    fn releases_base(source: &EngineSource) -> Result<String, CatalogError> {
        Ok(format!("{}/releases", Self::repository_base(source)?))
    }

    /// `https://api.github.com/repos/<owner>/<repo>` con los segmentos validados.
    fn repository_base(source: &EngineSource) -> Result<String, CatalogError> {
        let EngineSource::GitHubReleases { owner, repo, .. } = source;
        if !is_github_segment(owner) || !is_github_segment(repo) {
            return Err(CatalogError::SourceRejected(UiText::new(
                "source.policy.segments",
            )));
        }
        Ok(format!("https://{GITHUB_API_HOST}/repos/{owner}/{repo}"))
    }

    /// Valida una URL contra la política de destinos autorizados antes de
    /// cualquier petición de red. Devuelve un mensaje de rechazo o `None`.
    fn policy_block(url: &str) -> Option<UiText> {
        let parsed = reqwest::Url::parse(url).ok()?;
        if parsed.scheme() != "https" {
            return Some(
                UiText::new("source.policy.notHttps").text("scheme", parsed.scheme().to_string()),
            );
        }
        if parsed.host_str() != Some(GITHUB_API_HOST) {
            return Some(
                UiText::new("source.policy.notGithubApi")
                    .text("host", parsed.host_str().unwrap_or("?").to_string()),
            );
        }
        if !parsed.path().starts_with("/repos/") {
            return Some(
                UiText::new("source.policy.notRepositoryQuery")
                    .text("path", parsed.path().to_string()),
            );
        }
        None
    }
}

impl Default for GithubReleasesTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl ReleaseTransport for GithubReleasesTransport {
    fn fetch_page<'a>(&'a self, url: &'a str) -> FetchFuture<'a, Result<Vec<u8>, CatalogError>> {
        Box::pin(async move {
            // Política de destinos: se comprueba ANTES de tocar la red.
            if let Some(reason) = Self::policy_block(url) {
                return Err(CatalogError::SourceRejected(reason));
            }
            let mut response = self
                .client
                .get(url)
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .send()
                .await
                .map_err(map_remote_error)?;

            let status = response.status();
            // Política `none`: un 3xx llega aquí y se rechaza explícitamente.
            if status.is_redirection() {
                return Err(CatalogError::Redirect);
            }
            // Límite de peticiones de la API pública (403 con mensaje de
            // límite o 429): se declara como tal.
            if status.as_u16() == 403 || status.as_u16() == 429 {
                return Err(CatalogError::RateLimited(limit_ends(
                    response.headers(),
                    now_ms(),
                )));
            }
            if !status.is_success() {
                return Err(CatalogError::HttpStatus(status.as_u16()));
            }
            if let Some(length) = response.content_length() {
                check_size(usize::try_from(length).unwrap_or(usize::MAX))?;
            }

            // Lectura por partes para no admitir respuestas mayores del
            // límite, aunque declaren un `Content-Length` pequeño o ausente.
            let mut bytes: Vec<u8> = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(map_remote_error)? {
                check_size(bytes.len() + chunk.len())?;
                bytes.extend_from_slice(&chunk);
            }
            Ok(bytes)
        })
    }
}

/// Cuándo vuelve a contestar GitHub, según sus cabeceras: `retry-after`, en
/// segundos, o la hora a la que renueva las consultas si ya no queda ninguna.
fn limit_ends(headers: &reqwest::header::HeaderMap, now: u64) -> Option<u64> {
    let text = |name: &str| headers.get(name)?.to_str().ok();
    let number = |name: &str| text(name)?.trim().parse::<u64>().ok();
    if text("retry-after").is_some() {
        return now.checked_add(number("retry-after")?.checked_mul(1_000)?);
    }
    if number("x-ratelimit-remaining")? > 0 {
        return None;
    }
    number("x-ratelimit-reset")?.checked_mul(1_000)
}

/// ¿Cabe una respuesta de tantos bytes?
fn check_size(bytes: usize) -> Result<(), CatalogError> {
    if bytes > MAX_RESPONSE_BYTES {
        return Err(CatalogError::TooLarge);
    }
    Ok(())
}

fn map_remote_error(error: reqwest::Error) -> CatalogError {
    if error.is_timeout() {
        CatalogError::Timeout
    } else if error.is_connect() {
        CatalogError::Unreachable
    } else if error.is_redirect() {
        CatalogError::Redirect
    } else {
        CatalogError::Other
    }
}

// ---------------------------------------------------------------------------
// Versiones: análisis y comparación numérica
// ---------------------------------------------------------------------------

/// Versión analizada de un tag de release. Comparación SIEMPRE numérica por
/// segmentos (`0.10.0` > `0.9.0`); jamás lexicográfica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedVersion {
    /// Núcleo numérico (`0.7.1` → `[0, 7, 1]`), corto o largo.
    pub core: Vec<u64>,
    /// Sufijo de prerelease (`0.8.0-rc1` → `Some("rc1")`); `None` = estable.
    pub prerelease: Option<String>,
}

/// Analiza un tag de release como versión. Reglas conservadoras:
/// - Prefijo `v`/`V` opcional (no forma parte de la versión).
/// - Núcleo: uno o más segmentos decimales separados por puntos
///   (`0.7.1`, `1`, `0.10.2`). Cualquier otro carácter → no analizable.
/// - Prerelease opcional tras el primer `-` (se conserva tal cual para la
///   precedencia semver; su contenido NO se interpreta más).
/// - Sin versión: `None` (el tag se conserva como dato, nunca se inventa).
pub fn parse_version(raw: &str) -> Option<ParsedVersion> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_prefix = trimmed.strip_prefix(['v', 'V']).unwrap_or(trimmed);
    let (core_part, prerelease) = match without_prefix.split_once('-') {
        Some((core, pre)) if !core.is_empty() && !pre.is_empty() => (core, Some(pre)),
        _ => (without_prefix, None),
    };
    // Núcleo: segmentos decimales no vacíos separados por puntos.
    let mut core: Vec<u64> = Vec::new();
    for segment in core_part.split('.') {
        if segment.is_empty() || !segment.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        core.push(segment.parse().ok()?);
    }
    if core.is_empty() {
        return None;
    }
    Some(ParsedVersion {
        core,
        prerelease: prerelease.map(str::to_string),
    })
}

/// Compara dos versiones analizadas con precedencia estilo semver:
/// - Núcleos numéricos segmento a segmento (el más corto se rellena con 0:
///   `0.7` = `0.7.0`).
/// - Núcleos iguales: la estable precede a la de prerelease.
/// - Ambas con prerelease: identificadores separados por puntos; los
///   numéricos se comparan numéricamente, el resto léxicamente (ASCII), un
///   numérico precede a un alfanumérico y, si todo coincide, el más corto
///   precede. (Esto NO es una comparación lexicográfica de versiones: solo
///   ordena sufijos de prerelease ya separados del núcleo numérico.)
pub fn compare_versions(a: &ParsedVersion, b: &ParsedVersion) -> std::cmp::Ordering {
    let len = a.core.len().max(b.core.len());
    for index in 0..len {
        let left = a.core.get(index).copied().unwrap_or(0);
        let right = b.core.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            std::cmp::Ordering::Equal => {}
            other => return other,
        }
    }
    match (&a.prerelease, &b.prerelease) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(left), Some(right)) => compare_prerelease(left, right),
    }
}

fn compare_prerelease(left: &str, right: &str) -> std::cmp::Ordering {
    let mut left_parts = left.split('.');
    let mut right_parts = right.split('.');
    loop {
        match (left_parts.next(), right_parts.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(l), Some(r)) => {
                let ordering = compare_prerelease_identifier(l, r);
                if ordering != std::cmp::Ordering::Equal {
                    return ordering;
                }
            }
        }
    }
}

fn compare_prerelease_identifier(left: &str, right: &str) -> std::cmp::Ordering {
    let left_numeric = !left.is_empty() && left.bytes().all(|b| b.is_ascii_digit());
    let right_numeric = !right.is_empty() && right.bytes().all(|b| b.is_ascii_digit());
    match (left_numeric, right_numeric) {
        (true, true) => left.parse::<u128>().ok().cmp(&right.parse::<u128>().ok()),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (false, false) => left.cmp(right),
    }
}

/// Versión normalizada (sin prefijo `v`) a partir de un tag analizable:
/// `v0.7.1` → `0.7.1`; `v0.8.0-rc1` → `0.8.0-rc1`.
fn normalized_version(parsed: &ParsedVersion) -> String {
    let mut text = parsed
        .core
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(".");
    if let Some(prerelease) = &parsed.prerelease {
        text.push('-');
        text.push_str(prerelease);
    }
    text
}

// ---------------------------------------------------------------------------
// Fechas RFC 3339 de la GitHub API → epoch en milisegundos
// ---------------------------------------------------------------------------

/// Convierte una fecha RFC 3339 (`2026-12-06T23:45:26Z`, con fracción
/// opcional y desplazamiento `Z`/`±HH:MM`/`±HHMM` obligatorio) a epoch en
/// milisegundos. Cualquier forma no reconocida → `None` (la fecha se muestra
/// como «no disponible», nunca se inventa).
pub fn parse_rfc3339_ms(value: &str) -> Option<u64> {
    let (date, time_and_offset) = value.split_once(['T', 't'])?;
    let (year, month, day) = parse_date_parts(date)?;
    let (time, offset_minutes) = split_time_offset(time_and_offset)?;
    let (hour, minute, second) = parse_time_parts(&time)?;
    let days = days_from_civil(year as i64, month as i64, day as i64);
    let local_seconds =
        days * 86_400 + (hour as i64) * 3_600 + (minute as i64) * 60 + (second as i64);
    let epoch_seconds = local_seconds - i64::from(offset_minutes) * 60;
    if epoch_seconds < 0 {
        return None;
    }
    Some(epoch_seconds as u64 * 1_000)
}

fn parse_date_parts(date: &str) -> Option<(u64, u64, u64)> {
    let mut parts = date.split('-');
    let year: u64 = parts.next()?.parse().ok()?;
    let month: u64 = parts.next()?.parse().ok()?;
    let day: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || month == 0 || month > 12 || day == 0 {
        return None;
    }
    if day > days_in_month(year, month as u32) {
        return None;
    }
    // Techo deliberado de año: la fecha es un metadato externo NO
    // confiable, y un año enorme haría desbordar la aritmética de días
    // (`days_from_civil` en `i64`). Con ≤ 99.999 el cálculo completo
    // (días → segundos → milisegundos) queda holgadamente dentro del
    // rango; cualquier año mayor se declara no analizable (`None`), no
    // se panifica.
    if year > 99_999 {
        return None;
    }
    Some((year, month, day))
}

fn parse_time_parts(time: &str) -> Option<(u64, u64, u64)> {
    // Fracción opcional: se descarta (la precisión de la API es de segundos).
    let (whole, _fraction) = match time.split_once('.') {
        Some((whole, fraction)) => {
            if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (whole, fraction)
        }
        None => (time, ""),
    };
    let mut parts = whole.split(':');
    let hour: u64 = parts.next()?.parse().ok()?;
    let minute: u64 = parts.next()?.parse().ok()?;
    let second: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some((hour, minute, second))
}

/// Separa la hora del designador de desplazamiento (`Z`/`z` u signo + horas
/// y minutos). Devuelve los minutos con signo (el desplazamiento se resta).
fn split_time_offset(time_and_offset: &str) -> Option<(String, i64)> {
    if let Some((time, tail)) = time_and_offset.split_once(['Z', 'z']) {
        if tail.is_empty() {
            return Some((time.to_string(), 0));
        }
        return None;
    }
    // El signo del desplazamiento aparece tras «HH:MM:SS» (índice ≥ 8).
    let search_from = 8.min(time_and_offset.len());
    let sign_index = time_and_offset[search_from..]
        .find(['+', '-'])
        .map(|index| index + search_from)?;
    let sign = time_and_offset.as_bytes()[sign_index];
    let magnitude = &time_and_offset[sign_index + 1..];
    let minutes = match magnitude.split_once(':') {
        Some((hours, minutes)) if minutes.len() == 2 => hours
            .parse::<i64>()
            .ok()?
            .checked_mul(60)?
            .checked_add(minutes.parse::<i64>().ok()?),
        None if magnitude.len() == 4 => {
            let hours: i64 = magnitude[..2].parse().ok()?;
            let minutes: i64 = magnitude[2..].parse().ok()?;
            hours.checked_mul(60)?.checked_add(minutes)
        }
        _ => return None,
    }?;
    if minutes > 23 * 60 + 59 {
        return None;
    }
    let signed = if sign == b'-' { -minutes } else { minutes };
    Some((time_and_offset[..sign_index].to_string(), signed))
}

fn days_in_month(year: u64, month: u32) -> u64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        _ => 28,
    }
}

fn is_leap_year(year: u64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Días desde 1970-01-01 (algoritmo de días-from-civil; sin dependencias).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

// ---------------------------------------------------------------------------
// Plataformas y arquitecturas candidatas de un asset
// ---------------------------------------------------------------------------

/// Sistema operativo candidato deducido del nombre del paquete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetOs {
    Windows,
    Linux,
}

/// Arquitectura candidata deducida del nombre del paquete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetArch {
    X64,
    Arm64,
}

/// Candidatura de plataforma y arquitectura de un asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetPlatform {
    pub os: AssetOs,
    pub arch: AssetArch,
}

/// Deduce plataforma y arquitectura del nombre de un paquete de forma
/// CONSERVADORA: solo se afirma cuando el nombre contiene un token inequívoco
/// de sistema operativo (`windows`/`linux`) Y de arquitectura (`x64`/`amd64`,
/// `arm64`/`aarch64`). Sin ambos tokens: `None` (desconocido, nunca se
/// infiere por descarte).
pub fn infer_asset_platform(name: &str) -> Option<AssetPlatform> {
    let lower = name.to_ascii_lowercase();
    // «-win-»: así nombra llama.cpp sus paquetes de Windows (con los guiones,
    // para no confundirlo con «darwin»).
    let os = if lower.contains("windows") || lower.contains("-win-") {
        AssetOs::Windows
    } else if lower.contains("linux") {
        AssetOs::Linux
    } else {
        return None;
    };
    let arch = if lower.contains("x64") || lower.contains("amd64") {
        AssetArch::X64
    } else if lower.contains("arm64") || lower.contains("aarch64") {
        AssetArch::Arm64
    } else {
        return None;
    };
    Some(AssetPlatform { os, arch })
}

// ---------------------------------------------------------------------------
// DTOs del catálogo (serializados hacia el frontend en camelCase)
// ---------------------------------------------------------------------------

/// Archivo asociado a una release publicada. Sus metadatos son DATOS NO
/// CONFIABLES de la fuente: se validan, se muestran y se descartan si son
/// inválidos. El catálogo NO descarga nada: la instalación (T1.5A) resuelve el
/// asset desde este registro conservado y la URL de descarga la construye y
/// valida el instalador a partir de la fuente tipada, nunca del dato crudo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogAsset {
    /// Identificador del asset en la fuente (GitHub API). Identidad estable
    /// del paquete publicado: lo consume el instalador (T1.5A) para la
    /// procedencia del recibo. OBLIGATORIO en la extracción: un asset sin
    /// `id` numérico es una forma inválida (se descarta y se contabiliza,
    /// como el resto de campos exigidos).
    pub asset_id: u64,
    pub name: String,
    /// Tamaño publicado en bytes; `None` = no publicado.
    pub size_bytes: Option<u64>,
    /// URL de descarga oficial publicada (dato crudo; el instalador la
    /// contrasta contra la forma esperada a partir de la fuente tipada antes
    /// de usarla).
    pub download_url: String,
    /// Digest publicado por la GitHub API (p. ej. `sha256:<hex>`);
    /// `None` = no publicado. El instalador (T1.5A) verifica el paquete
    /// descargado contra este digest; sin digest publicado no instala.
    pub digest: Option<String>,
    /// Candidatura de plataforma/arquitectura deducida del nombre;
    /// `None` = no deducible (desconocida, nunca inferida por descarte).
    pub platform: Option<AssetPlatform>,
}

/// Canal de una release publicada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReleaseChannel {
    /// Release estable publicada.
    Stable,
    /// Release preliminar (marcada como tal por la fuente).
    Prerelease,
}

/// Release publicada de un motor: lo que la fuente declara, validado en
/// forma. La versión es la analizada del tag; la compatibilidad depende de la
/// evidencia (`verified_versions`), nunca de la existencia de la versión.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRelease {
    /// Identificador de la release en la fuente.
    pub id: u64,
    /// Tag publicado tal cual (dato crudo de la fuente).
    pub tag: String,
    /// Nombre/título de la release cuando la fuente lo publica.
    pub name: Option<String>,
    /// Versión analizada del tag (sin prefijo `v`); `None` = tag no
    /// analizable como versión (se conserva el tag, no se inventa versión).
    pub version: Option<String>,
    /// Fecha de publicación en epoch ms; `None` = no publicada o no
    /// analizable.
    pub published_at_ms: Option<u64>,
    pub channel: ReleaseChannel,
    /// Compatibilidad CON EVIDENCIA: `Supported` solo si la versión está en
    /// `verified_versions` de la definición; todo lo demás es `Unknown`. Una
    /// versión publicada no es una versión compatible por el solo hecho de
    /// existir.
    pub compatibility: CapabilitySupport,
    pub assets: Vec<CatalogAsset>,
}

impl CatalogRelease {
    /// Asset candidato para Windows x64 (plataforma verificada de la app),
    /// deducido del nombre del paquete; `None` = no publicado o no deducible.
    pub fn windows_x64_asset(&self) -> Option<&CatalogAsset> {
        self.assets.iter().find(|asset| {
            asset.platform
                == Some(AssetPlatform {
                    os: AssetOs::Windows,
                    arch: AssetArch::X64,
                })
        })
    }
}

/// Posible actualización de una instalación local detectada (T1.2) frente al
/// catálogo remoto. Honestidad:
/// - La versión instalada es SIEMPRE la candidata inferida por el
///   descubrimiento (nunca verificada).
/// - `newer_stable_available` solo afirma «hay una versión ESTABLE publicada
///   más reciente que la candidata instalada»; una versión nueva publicada no
///   es automáticamente una versión compatible (`latest_compatibility` lo
///   declara con evidencia).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCandidate {
    pub installation_id: String,
    pub engine_id: String,
    pub exe_path: String,
    /// Versión candidata instalada; `None` = sin candidato (desconocida).
    pub installed_version: Option<String>,
    pub installed_version_basis: VersionBasis,
    /// La versión instalada es analizable para comparar (si no, no se afirma
    /// actualización ninguna: comparar versiones irreconocibles sería
    /// inventar).
    pub installed_version_recognized: bool,
    /// Última versión estable publicada con versión analizable; `None` = no
    /// hay ninguna en el catálogo consultado.
    pub latest_stable_version: Option<String>,
    /// Hay una estable publicada más reciente que la candidata instalada.
    pub newer_stable_available: bool,
    /// Compatibilidad con evidencia de la última estable publicada.
    pub latest_compatibility: CapabilitySupport,
    /// Existe paquete candidato para Windows x64 en la última estable.
    pub windows_x64_package_available: bool,
}

/// Error del catálogo tal como viaja al frontend (código estable + mensaje).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogErrorInfo {
    pub code: String,
    pub message: UiText,
}

/// Escaneo local de instalaciones que acompaña a una consulta exitosa
/// (reutiliza [`super::discovery`]; solo lectura). Sirve para relacionar el
/// catálogo con las instalaciones detectadas.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogLocalScan {
    pub scanned_at_ms: u64,
    pub installation_count: usize,
    pub warnings: Vec<DiscoveryWarning>,
}

/// Estado del catálogo de un motor: lo último consultado (o lo conservado de
/// una consulta anterior cuando la última actualización falló).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogReport {
    pub engine_id: String,
    /// Epoch ms de la última consulta EXITOSA; `None` = nunca consultado.
    pub fetched_at_ms: Option<u64>,
    /// Epoch ms del último intento de consulta (éxito o fallo).
    pub last_attempt_ms: Option<u64>,
    /// Los datos mostrados son de una consulta anterior y el último intento
    /// falló: se identifican EXPLÍCITAMENTE como antiguos.
    pub stale: bool,
    /// Toca volver a preguntar: nunca se ha consultado, o hace más de
    /// [`FRESH_FOR_MS`]. Lo hace la interfaz cuando le hace falta.
    pub outdated: bool,
    /// Se alcanzó el límite de páginas: el listado puede estar incompleto.
    pub truncated: bool,
    /// Releases descartadas por forma inválida o incompleta (declarado,
    /// nunca ocultado en silencio).
    pub skipped_releases: usize,
    /// Assets descartados por forma inválida o incompleta.
    pub skipped_assets: usize,
    /// Error del último intento, si lo hubo.
    pub error: Option<CatalogErrorInfo>,
    pub releases: Vec<CatalogRelease>,
    pub local_scan: Option<CatalogLocalScan>,
    pub updates: Vec<UpdateCandidate>,
}

// ---------------------------------------------------------------------------
// Extracción conservadora de releases (datos externos no confiables)
// ---------------------------------------------------------------------------

/// Releases extraídas de una o más páginas de la GitHub API.
#[derive(Debug, Default)]
pub struct FetchedReleases {
    pub releases: Vec<CatalogRelease>,
    pub truncated: bool,
    pub skipped_releases: usize,
    pub skipped_assets: usize,
}

/// Extrae releases de las páginas crudas (una por página), aplicando la
/// validación de forma: el nivel superior debe ser una matriz; una release
/// exige `id` numérico y `tag_name` de cadena (el resto de campos opcionales
/// degradan a `None`, nunca se inventan); los borradores (`draft`) se omiten
/// (no están publicadas); un asset exige `id` numérico, `name` y
/// `browser_download_url` de cadena. Las entradas descartadas se CONTABILIZAN
/// (declaran su ausencia).
pub fn extract_releases(
    pages: &[Value],
    per_page: usize,
    definition: &EngineDefinition,
) -> FetchedReleases {
    let mut fetched = FetchedReleases::default();
    // Límite de páginas: si la última página llena el per_page, el listado
    // puede continuar (se declara truncado).
    let last_page_full = pages
        .last()
        .and_then(Value::as_array)
        .is_some_and(|page| page.len() >= per_page);
    fetched.truncated = last_page_full;

    for page in pages {
        let Some(array) = page.as_array() else {
            continue;
        };
        for release in array {
            match extract_release(release, definition) {
                ReleaseOutcome::Draft => {} // no publicada: omitida.
                ReleaseOutcome::Invalid => fetched.skipped_releases += 1,
                ReleaseOutcome::Extracted {
                    release,
                    skipped_assets,
                } => {
                    fetched.skipped_assets += skipped_assets;
                    fetched.releases.push(release);
                }
            }
        }
    }
    fetched
}

/// Resultado de extraer una entrada de release.
enum ReleaseOutcome {
    /// Borrador: no publicado, omitido (no se cuenta como descarte).
    Draft,
    /// Forma inválida o incompleta: descartada y contabilizada.
    Invalid,
    /// Release extraída; con el conteo de assets inválidos descartados.
    Extracted {
        release: CatalogRelease,
        skipped_assets: usize,
    },
}

fn extract_release(release: &Value, definition: &EngineDefinition) -> ReleaseOutcome {
    let Some(object) = release.as_object() else {
        return ReleaseOutcome::Invalid;
    };
    // Borradores: no publicados → omitidos (no se anuncian).
    if object.get("draft").and_then(Value::as_bool) == Some(true) {
        return ReleaseOutcome::Draft;
    }
    let Some(id) = object.get("id").and_then(Value::as_u64) else {
        return ReleaseOutcome::Invalid;
    };
    let Some(tag) = object.get("tag_name").and_then(Value::as_str) else {
        return ReleaseOutcome::Invalid;
    };
    // Prerelease: booleano o ausente (la API lo publica siempre); un tipo
    // inesperado hace la entrada no confiable → se descarta.
    let prerelease = match object.get("prerelease") {
        None => false,
        Some(value) => match value.as_bool() {
            Some(flag) => flag,
            None => return ReleaseOutcome::Invalid,
        },
    };
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string);
    let published_at_ms = object
        .get("published_at")
        .and_then(Value::as_str)
        .and_then(parse_rfc3339_ms);
    let parsed = parse_version(tag);
    let version = parsed.as_ref().map(normalized_version);
    let compatibility = version_compatibility(version.as_deref(), definition);

    // Assets: matriz opcional; cada entrada inválida se descarta y cuenta
    // (una release válida NO se descarta por assets inválidos).
    let mut assets: Vec<CatalogAsset> = Vec::new();
    let mut skipped_assets = 0usize;
    if let Some(array) = object.get("assets").and_then(Value::as_array) {
        for asset in array {
            match extract_asset(asset) {
                Some(asset) => assets.push(asset),
                None => skipped_assets += 1,
            }
        }
    }

    ReleaseOutcome::Extracted {
        release: CatalogRelease {
            id,
            tag: tag.to_string(),
            name,
            version,
            published_at_ms,
            channel: if prerelease {
                ReleaseChannel::Prerelease
            } else {
                ReleaseChannel::Stable
            },
            compatibility,
            assets,
        },
        skipped_assets,
    }
}

/// Compatibilidad con evidencia: solo la lista verificada de la definición.
fn version_compatibility(
    version: Option<&str>,
    definition: &EngineDefinition,
) -> CapabilitySupport {
    let verified = version.is_some_and(|version| {
        definition
            .verified_versions
            .iter()
            .any(|evidence| evidence.version == version)
    });
    if verified {
        CapabilitySupport::Supported
    } else {
        CapabilitySupport::Unknown
    }
}

/// La compilación que nombra el archivo puntero de una release estable.
///
/// El archivo solo contiene una línea con el tag (`b13368\n`) y la fuente
/// publica su SHA-256: se busca el número cuyo texto da ese mismo resumen. Así
/// el catálogo sabe qué compilación es sin descargar nada ni salir de la API,
/// y con la misma garantía que si lo hubiera leído y verificado.
fn pointed_build(digest: &str) -> Option<String> {
    let expected = super::download::parse_digest(digest)?;
    (1..=MAX_POINTED_BUILD)
        .map(|number| format!("b{number}"))
        .find(|tag| Sha256::digest(format!("{tag}\n")).as_slice() == expected)
}

/// La más reciente o, si no se entiende, la que se probó con esta versión de ForJalAI.
///
/// Sin esto, el día que su autor cambia algo quien empieza se queda sin motor, y sin el botón de
/// instalarlo.
async fn fetch_newest_or_tested(
    transport: &dyn ReleaseTransport,
    source: &EngineSource,
    pointer: &str,
    definition: &EngineDefinition,
) -> Result<FetchedReleases, CatalogError> {
    let newest = fetch_pointed_release(transport, source, None, pointer, definition).await;
    // Sin conexión, o con el tope de consultas, volver a preguntar no arregla nada.
    let is_about_the_release = matches!(
        newest,
        Err(CatalogError::InvalidResponse | CatalogError::TooLarge | CatalogError::HttpStatus(404))
    );
    match definition.verified_versions.last() {
        Some(tested) if is_about_the_release => {
            let tag = format!("v{}", tested.version);
            fetch_pointed_release(transport, source, Some(&tag), pointer, definition).await
        }
        _ => newest,
    }
}

/// La versión estable más reciente (`tag` = `None`), o la de esa etiqueta, de una fuente cuyos
/// paquetes están en otra compilación (ver `build_pointer` en [`EngineSource`]).
///
/// Tres consultas: la estable, la compilación que nombra y si las dos salen del
/// mismo código ([`same_code`]). La entrada resultante lleva la versión, el
/// nombre y la fecha de la ESTABLE, y el tag y los paquetes de la COMPILACIÓN
/// (de ahí se descargan). Cualquier forma inesperada es `invalidResponse`: no
/// se ofrece un paquete que no se sepa de qué versión es.
async fn fetch_pointed_release(
    transport: &dyn ReleaseTransport,
    source: &EngineSource,
    tag: Option<&str>,
    pointer: &str,
    definition: &EngineDefinition,
) -> Result<FetchedReleases, CatalogError> {
    let stable = fetch_release(transport, source, tag).await?;
    let ReleaseOutcome::Extracted {
        release: stable, ..
    } = extract_release(&stable, definition)
    else {
        return Err(CatalogError::InvalidResponse);
    };
    let tag = stable
        .assets
        .iter()
        .find(|asset| asset.name == pointer)
        .and_then(|asset| asset.digest.clone())
        .ok_or(CatalogError::InvalidResponse)?;
    // Hasta cien mil resúmenes: fuera del hilo del runtime.
    let tag = tauri::async_runtime::spawn_blocking(move || pointed_build(&tag))
        .await
        .ok()
        .flatten()
        .ok_or(CatalogError::InvalidResponse)?;
    let build = fetch_release(transport, source, Some(&tag)).await?;
    let ReleaseOutcome::Extracted {
        release: build,
        skipped_assets,
    } = extract_release(&build, definition)
    else {
        return Err(CatalogError::InvalidResponse);
    };
    if build.tag != tag || stable.version.is_none() {
        return Err(CatalogError::InvalidResponse);
    }
    if !same_code(transport, source, &build.tag, &stable.tag).await? {
        return Err(CatalogError::InvalidResponse);
    }
    Ok(FetchedReleases {
        releases: vec![CatalogRelease {
            id: build.id,
            tag: build.tag,
            assets: build.assets,
            ..stable
        }],
        truncated: false,
        skipped_releases: 0,
        skipped_assets,
    })
}

/// Una release suelta de la API (la estable más reciente o la de un tag).
async fn fetch_release(
    transport: &dyn ReleaseTransport,
    source: &EngineSource,
    tag: Option<&str>,
) -> Result<Value, CatalogError> {
    fetch_json(
        transport,
        &GithubReleasesTransport::release_url(source, tag)?,
    )
    .await
}

/// ¿Salen dos etiquetas del mismo código? Lo dice GitHub al compararlas.
///
/// El commit que nombra la ficha de una versión (`target_commitish`) no sirve: GitHub no lo usa
/// si la etiqueta ya existía. El de llama.cpp 1.3.0 es otro que el de su etiqueta, y ForJalAI la
/// rechazaba.
async fn same_code(
    transport: &dyn ReleaseTransport,
    source: &EngineSource,
    one: &str,
    other: &str,
) -> Result<bool, CatalogError> {
    let url = GithubReleasesTransport::compare_url(source, one, other)?;
    Ok(fetch_json(transport, &url).await?["status"] == "identical")
}

async fn fetch_json(transport: &dyn ReleaseTransport, url: &str) -> Result<Value, CatalogError> {
    let bytes = transport.fetch_page(url).await?;
    serde_json::from_slice(&bytes).map_err(|_| CatalogError::InvalidResponse)
}

fn extract_asset(asset: &Value) -> Option<CatalogAsset> {
    let object = asset.as_object()?;
    // `id`: identidad del asset en la fuente. OBLIGATORIA (sin ella el asset
    // no tiene identidad estable y el instalador no puede trazar su
    // procedencia): una forma inválida descarta el asset y se contabiliza.
    let asset_id = object.get("id").and_then(Value::as_u64)?;
    let name = object.get("name").and_then(Value::as_str)?.to_string();
    let download_url = object
        .get("browser_download_url")
        .and_then(Value::as_str)?
        .to_string();
    let size_bytes = object.get("size").and_then(Value::as_u64);
    let digest = object
        .get("digest")
        .and_then(Value::as_str)
        .map(str::to_string);
    let platform = infer_asset_platform(&name);
    Some(CatalogAsset {
        asset_id,
        name,
        size_bytes,
        download_url,
        digest,
        platform,
    })
}

// ---------------------------------------------------------------------------
// Lo consultado: en memoria, y en disco para la próxima vez
// ([`super::catalog_store`]).
// ---------------------------------------------------------------------------

/// Estado conservado de un motor entre consultas.
#[derive(Debug, Clone, Default)]
struct CatalogCacheEntry {
    fetched_at_ms: Option<u64>,
    last_attempt_ms: Option<u64>,
    /// Cuánto hay que esperar desde el último intento.
    wait_ms: u64,
    releases: Vec<CatalogRelease>,
    truncated: bool,
    skipped_releases: usize,
    skipped_assets: usize,
    error: Option<CatalogErrorInfo>,
    local_scan: Option<CatalogLocalScan>,
    updates: Vec<UpdateCandidate>,
}

/// Caché del catálogo por identificador de motor. Solo protege datos
/// serializables; las secciones críticas son cortas y nunca se sostienen
/// durante llamadas de red.
#[derive(Debug, Default)]
pub struct CatalogCache {
    entries: Mutex<HashMap<String, CatalogCacheEntry>>,
    /// Dónde se guarda; `None` = solo en memoria.
    folder: Option<PathBuf>,
}

impl CatalogCacheEntry {
    /// Lo guardado de un motor. La evidencia y la plataforma se deducen otra
    /// vez: las pone ForJalAI, y pudo guardarlas una versión anterior.
    fn from_kept(kept: KeptCatalog, engine_id: &str) -> Self {
        let mut releases = kept.releases;
        let registry = EngineRegistry::builtin();
        let definition = EngineId::parse(engine_id)
            .ok()
            .and_then(|id| registry.get(&id));
        for release in &mut releases {
            release.compatibility = definition.map_or(CapabilitySupport::Unknown, |definition| {
                version_compatibility(release.version.as_deref(), definition)
            });
            for asset in &mut release.assets {
                asset.platform = infer_asset_platform(&asset.name);
            }
        }
        Self {
            fetched_at_ms: Some(kept.fetched_at_ms),
            last_attempt_ms: Some(kept.fetched_at_ms),
            wait_ms: MIN_QUERY_INTERVAL_MS,
            releases,
            truncated: kept.truncated,
            skipped_releases: kept.skipped_releases,
            skipped_assets: kept.skipped_assets,
            ..Self::default()
        }
    }
}

type Entries = HashMap<String, CatalogCacheEntry>;

impl CatalogCache {
    /// Con lo consultado guardado en esa carpeta.
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn kept_in(folder: PathBuf) -> Self {
        Self {
            folder: Some(folder),
            ..Self::default()
        }
    }

    /// El estado de un motor. La primera vez, el que se guardó; `None` = nunca
    /// consultado.
    fn entry<'a>(
        &self,
        entries: &'a mut Entries,
        engine_id: &str,
    ) -> Option<&'a mut CatalogCacheEntry> {
        if !entries.contains_key(engine_id) {
            let kept = catalog_store::read(self.folder.as_deref()?, engine_id)?;
            entries.insert(
                engine_id.to_string(),
                CatalogCacheEntry::from_kept(kept, engine_id),
            );
        }
        entries.get_mut(engine_id)
    }

    /// [`CatalogCache::entry`], o uno vacío si nunca se consultó.
    fn entry_or_new<'a>(
        &self,
        entries: &'a mut Entries,
        engine_id: &str,
    ) -> &'a mut CatalogCacheEntry {
        let _ = self.entry(entries, engine_id);
        entries.entry(engine_id.to_string()).or_default()
    }

    /// Bloqueo de la caché con recuperación CONTROLADA del envenenamiento.
    ///
    /// Un `Mutex` se envenena cuando un hilo panica mientras lo sostiene;
    /// antes, este método hacía `.expect(...)` y convertía el envenenamiento
    /// en un nuevo pánico —justo lo que un módulo de caché no debe hacer—.
    /// Ahora la recuperación es segura y completa: se reconstruye el
    /// guardián con `into_inner` (un Mutex envenenado NO corrompe memoria),
    /// se descarta el estado retenido —tras un pánico no se asume que siga
    /// siendo válido: el catálogo vuelve honestamente a «nunca consultado»—
    /// y se ejecuta `clear_poison()` MIENTRAS se mantiene el guardián, de
    /// modo que el Mutex queda limpio: cada envenenamiento futuro se
    /// recupera de la misma forma, sin marcas auxiliares ni descartes
    /// repetidos.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, CatalogCacheEntry>> {
        match self.entries.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                guard.clear();
                self.entries.clear_poison();
                guard
            }
        }
    }

    /// Copia del estado conservado de un motor; `None` = nunca consultado.
    pub fn snapshot(&self, engine_id: &str) -> Option<CatalogCacheEntry> {
        self.entry(&mut self.lock(), engine_id).cloned()
    }

    /// Copia de las releases conservadas de un motor; `Vec::new()` si nunca
    /// se consultó. Superficie de solo lectura para consumidores del estado
    /// conservado SIN volver a consultar la red (T1.4A: la evaluación de
    /// compatibilidad evalúa lo conservado por el catálogo T1.3).
    pub fn cached_releases(&self, engine_id: &str) -> Vec<CatalogRelease> {
        self.entry(&mut self.lock(), engine_id)
            .map(|entry| entry.releases.clone())
            .unwrap_or_default()
    }

    /// Milisegundos que faltan para poder volver a consultar el motor, sin
    /// registrar intento ni tocar el estado (`None` = puede consultarse ya).
    /// Consulta pura del límite de peticiones para el comando IPC.
    ///
    /// Aritmética segura: `elapsed` se calcula con `saturating_sub` (un
    /// reloj del sistema retrocedido —`now < last`— produce `0`, lo que
    /// conserva el cooldown de forma conservadora en vez de panificar) y la
    /// resta final sólo se ejecuta dentro de la rama en que está garantizado
    /// que no desborda. La condición es EXPLÍCITA: `then_some` evaluaba su
    /// argumento con antelación incluso cuando la ventana ya había expirado,
    /// produciendo un desbordamiento por sustracción de `u64` (defecto
    /// crítico corregido: el pánico envenenaba el `Mutex` de la caché).
    pub fn cooldown_remaining(&self, engine_id: &str, now: u64) -> Option<u64> {
        let mut entries = self.lock();
        let entry = self.entry(&mut entries, engine_id)?;
        let elapsed = now.saturating_sub(entry.last_attempt_ms?);
        if elapsed < entry.wait_ms {
            Some(entry.wait_ms - elapsed)
        } else {
            None
        }
    }

    /// Registra el intento de consulta de AHORA. Devuelve
    /// `Err(ms restantes)` si el intervalo mínimo de peticiones sigue
    /// vigente (en ese caso NO se registra el intento ni se consume red);
    /// `Ok(())` registra el intento y autoriza la consulta.
    fn begin_attempt(&self, engine_id: &str, now: u64) -> Result<(), u64> {
        let mut entries = self.lock();
        let entry = self.entry_or_new(&mut entries, engine_id);
        if let Some(last) = entry.last_attempt_ms {
            let elapsed = now.saturating_sub(last);
            if elapsed < entry.wait_ms {
                return Err(entry.wait_ms - elapsed);
            }
        }
        entry.last_attempt_ms = Some(now);
        entry.wait_ms = MIN_QUERY_INTERVAL_MS;
        Ok(())
    }

    /// Registra el resultado de una consulta exitosa, y lo guarda para la
    /// próxima vez que se abra la aplicación.
    fn record_success(
        &self,
        engine_id: &str,
        fetched: FetchedReleases,
        local_scan: Option<CatalogLocalScan>,
        updates: Vec<UpdateCandidate>,
        now: u64,
    ) {
        if let Some(folder) = &self.folder {
            let kept = KeptCatalog {
                fetched_at_ms: now,
                truncated: fetched.truncated,
                skipped_releases: fetched.skipped_releases,
                skipped_assets: fetched.skipped_assets,
                releases: fetched.releases.clone(),
            };
            let _ = catalog_store::write(folder, engine_id, &kept);
        }
        let mut entries = self.lock();
        let entry = entries.entry(engine_id.to_string()).or_default();
        entry.fetched_at_ms = Some(now);
        entry.last_attempt_ms = Some(now);
        entry.wait_ms = MIN_QUERY_INTERVAL_MS;
        entry.releases = fetched.releases;
        entry.truncated = fetched.truncated;
        entry.skipped_releases = fetched.skipped_releases;
        entry.skipped_assets = fetched.skipped_assets;
        entry.error = None;
        entry.local_scan = local_scan;
        entry.updates = updates;
    }

    /// ¿Hay versiones que aún no se han relacionado con lo instalado?
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    fn lacks_comparison(&self, engine_id: &str) -> bool {
        self.entry(&mut self.lock(), engine_id)
            .is_some_and(|entry| entry.fetched_at_ms.is_some() && entry.local_scan.is_none())
    }

    /// Relaciona las versiones conservadas con lo que hay instalado ahora.
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    fn record_comparison(
        &self,
        definition: &EngineDefinition,
        installations: &[EngineInstallation],
        local_scan: Option<CatalogLocalScan>,
    ) {
        let mut entries = self.lock();
        if let Some(entry) = self.entry(&mut entries, definition.id.as_str()) {
            entry.updates = update_candidates(definition, &entry.releases, installations);
            entry.local_scan = local_scan;
        }
    }

    /// Registra el error del último intento CONSERVANDO los datos y la marca
    /// de intento anteriores (se etiquetarán como antiguos en el informe), y
    /// cuánto hay que esperar para repetirlo.
    /// NO toca `last_attempt_ms`: ya lo fijó [`CatalogCache::begin_attempt`],
    /// y un intento rechazado por cooldown no debe extender la ventana.
    fn record_failure(&self, engine_id: &str, error: &CatalogError, now: u64) {
        let mut entries = self.lock();
        let entry = self.entry_or_new(&mut entries, engine_id);
        entry.wait_ms = error.wait_ms(now);
        entry.error = Some(error.info());
    }
}

// ---------------------------------------------------------------------------
// Núcleo de consulta (independiente de Tauri para poder probarse)
// ---------------------------------------------------------------------------

/// Consulta el catálogo de un motor con límite de peticiones: si el intervalo
/// mínimo sigue vigente, devuelve el estado conservado con el error
/// `cooldown` sin consumir red. En caso de fallo de red conserva los datos
/// anteriores y los etiqueta como antiguos.
///
/// `local_scan` es el escaneo local de solo lectura que el comando IPC
/// aporta (las pruebas lo pasan como `None` o con el contenido que quieran
/// conservar); solo se guarda cuando la consulta remota tiene éxito.
pub async fn refresh_engine(
    cache: &CatalogCache,
    transport: &dyn ReleaseTransport,
    definition: &EngineDefinition,
    installations: &[EngineInstallation],
    local_scan: Option<CatalogLocalScan>,
    now: u64,
) -> Result<CatalogReport, UiText> {
    let engine_id = definition.id.as_str();
    // Límite de peticiones del lado cliente: sin red si aún hay cooldown.
    if let Err(remaining_ms) = cache.begin_attempt(engine_id, now) {
        return Ok(report_while_waiting(cache, engine_id, remaining_ms, now));
    }

    let source = match &definition.source {
        Some(source) => source,
        // Ruta de fallo declarada: el comando IPC valida la fuente antes de
        // llegar aquí; si algún día se llegara sin ella, el fallo se reporta
        // dentro del resultado (nunca como datos inventados).
        None => {
            return Err(UiText::new("catalog.error.noSource")
                .text("engine", definition.display_name.to_string()));
        }
    };

    let EngineSource::GitHubReleases { build_pointer, .. } = source;
    let fetched = match build_pointer {
        Some(pointer) => fetch_newest_or_tested(transport, source, pointer, definition).await,
        None => fetch_releases(transport, source, definition).await,
    };
    match fetched {
        Ok(fetched) => {
            let updates = update_candidates(definition, &fetched.releases, installations);
            cache.record_success(engine_id, fetched, local_scan, updates, now);
        }
        Err(error) => cache.record_failure(engine_id, &error, now),
    }
    Ok(report_from_cache(cache, engine_id, None, now))
}

/// Las versiones publicadas. Si una página no cabe, se piden menos: para
/// instalar y actualizar hacen falta las últimas, no todas.
async fn fetch_releases(
    transport: &dyn ReleaseTransport,
    source: &EngineSource,
    definition: &EngineDefinition,
) -> Result<FetchedReleases, CatalogError> {
    let mut per_page = PER_PAGE;
    loop {
        match fetch_pages(transport, source, per_page).await {
            Err(CatalogError::TooLarge) if per_page > FEWER_PER_PAGE => per_page = FEWER_PER_PAGE,
            pages => {
                return pages.map(|pages| extract_releases(&pages, per_page as usize, definition));
            }
        }
    }
}

/// Descarga las páginas de releases con paginación acotada.
async fn fetch_pages(
    transport: &dyn ReleaseTransport,
    source: &EngineSource,
    per_page: u32,
) -> Result<Vec<Value>, CatalogError> {
    let mut pages: Vec<Value> = Vec::new();
    for page in 1..=MAX_PAGES {
        let url = GithubReleasesTransport::releases_url(source, page as u32, per_page)?;
        let bytes = transport.fetch_page(&url).await?;
        let value: Value =
            serde_json::from_slice(&bytes).map_err(|_| CatalogError::InvalidResponse)?;
        if !value.is_array() {
            return Err(CatalogError::InvalidResponse);
        }
        let entries = value.as_array().map(Vec::len).unwrap_or(0);
        let last = entries < per_page as usize;
        pages.push(value);
        if last {
            break;
        }
    }
    Ok(pages)
}

/// Relaciona el catálogo remoto con las instalaciones locales detectadas
/// (T1.2): por cada instalación del motor, la última versión estable
/// publicada frente a la versión CANDIDATA instalada. Nunca afirma
/// compatibilidad sin evidencia ni compara versiones irreconocibles.
pub fn update_candidates(
    definition: &EngineDefinition,
    releases: &[CatalogRelease],
    installations: &[EngineInstallation],
) -> Vec<UpdateCandidate> {
    // Última release estable con versión analizable.
    let latest_stable: Option<(&CatalogRelease, ParsedVersion)> = releases
        .iter()
        .filter(|release| release.channel == ReleaseChannel::Stable)
        .filter_map(|release| {
            release
                .version
                .as_deref()
                .and_then(parse_version)
                .map(|parsed| (release, parsed))
        })
        .max_by(|left, right| compare_versions(&left.1, &right.1));

    installations
        .iter()
        .filter(|installation| installation.engine_id == definition.id)
        .map(|installation| {
            let installed_parsed = installation.version.as_deref().and_then(parse_version);
            let newer_stable_available = match (&installed_parsed, latest_stable.as_ref()) {
                (Some(installed), Some((_, latest))) => {
                    compare_versions(latest, installed) == std::cmp::Ordering::Greater
                }
                // Sin versión instalada analizable: no se afirma actualización
                // ninguna (comparar lo irreconocible sería inventar).
                _ => false,
            };
            UpdateCandidate {
                installation_id: installation.id.clone(),
                engine_id: definition.id.to_string(),
                exe_path: installation.exe_path.to_string_lossy().into_owned(),
                installed_version: installation.version.clone(),
                installed_version_basis: installation.version_basis,
                installed_version_recognized: installed_parsed.is_some(),
                latest_stable_version: latest_stable
                    .as_ref()
                    .and_then(|(release, _)| release.version.clone()),
                newer_stable_available,
                latest_compatibility: latest_stable
                    .as_ref()
                    .map(|(release, _)| release.compatibility)
                    .unwrap_or(CapabilitySupport::Unknown),
                windows_x64_package_available: latest_stable
                    .as_ref()
                    .is_some_and(|(release, _)| release.windows_x64_asset().is_some()),
            }
        })
        .collect()
}

/// Aún no toca preguntar. Si el último intento falló se repite por qué: decir
/// solo que hay que esperar taparía el motivo.
fn report_while_waiting(
    cache: &CatalogCache,
    engine_id: &str,
    remaining_ms: u64,
    now: u64,
) -> CatalogReport {
    let failed = cache
        .snapshot(engine_id)
        .is_some_and(|entry| entry.error.is_some());
    let wait = (!failed).then(|| CatalogError::Cooldown(remaining_ms).info());
    report_from_cache(cache, engine_id, wait, now)
}

/// Construye el informe a partir del estado conservado de un motor.
fn report_from_cache(
    cache: &CatalogCache,
    engine_id: &str,
    error_override: Option<CatalogErrorInfo>,
    now: u64,
) -> CatalogReport {
    let entry = cache.snapshot(engine_id).unwrap_or_default();
    // Datos antiguos: el último intento falló y hay datos de una consulta
    // anterior que se muestran explícitamente como tales. Repetir lo recién
    // consultado no los hace antiguos.
    let stale = entry.error.is_some() && entry.fetched_at_ms.is_some();
    let error = error_override.or_else(|| entry.error.clone());
    let outdated = !entry
        .fetched_at_ms
        .is_some_and(|at| at <= now && now - at < FRESH_FOR_MS);
    CatalogReport {
        engine_id: engine_id.to_string(),
        fetched_at_ms: entry.fetched_at_ms,
        last_attempt_ms: entry.last_attempt_ms,
        stale,
        outdated,
        truncated: entry.truncated,
        skipped_releases: entry.skipped_releases,
        skipped_assets: entry.skipped_assets,
        error,
        releases: entry.releases,
        local_scan: entry.local_scan,
        updates: entry.updates,
    }
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

/// Resuelve el motor y su fuente oficial desde el registro. Rechazo explícito
/// (nunca selección silenciosa): motor desconocido o sin fuente verificada.
fn resolve_catalog_engine(engine_id: &str) -> Result<EngineDefinition, UiText> {
    let id = EngineId::parse(engine_id).map_err(|_| {
        UiText::new("compat.error.invalidEngineId").text("engine", engine_id.to_string())
    })?;
    let registry = EngineRegistry::builtin();
    let definition = registry
        .get(&id)
        .ok_or_else(|| {
            UiText::new("compat.error.unknownEngine").text("engine", engine_id.to_string())
        })?
        .clone();
    if definition.source.is_none() {
        return Err(UiText::new("catalog.error.noRemoteSource")
            .text("engine", definition.display_name.to_string()));
    }
    Ok(definition)
}

/// Comando IPC: estado conservado del catálogo de un motor (sin red).
///
/// Lectura de lo conservado: si nunca se consultó, el informe llega vacío
/// (`fetchedAtMs: null`) y la interfaz lo declara. Nunca consulta la red. Con
/// `compare`, lo relaciona con lo instalado si aún no se ha hecho: lo que viene
/// del disco no lo trae.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_catalog_get(
    app: tauri::AppHandle,
    store: State<'_, ProfileStore>,
    cache: State<'_, CatalogCache>,
    engine_id: String,
    compare: Option<bool>,
) -> Result<CatalogReport, UiText> {
    let definition = resolve_catalog_engine(&engine_id)?;
    if compare == Some(true) && cache.lacks_comparison(definition.id.as_str()) {
        let (installations, local_scan) = local_installations(&app, &store).await;
        cache.record_comparison(&definition, &installations, local_scan);
    }
    Ok(report_from_cache(
        &cache,
        definition.id.as_str(),
        None,
        now_ms(),
    ))
}

/// Comando IPC: actualización manual del catálogo de un motor (T1.3).
///
/// Consulta la fuente oficial con paginación acotada y límite de peticiones,
/// y relaciona el resultado con un escaneo local de solo lectura de las
/// instalaciones detectadas (reutiliza [`super::discovery`]) para señalar
/// posibles actualizaciones. Nunca descarga paquetes ni ejecuta nada. Los
/// fallos de red viajan dentro del informe con los datos anteriores
/// conservados y etiquetados como antiguos. El trabajo se ejecuta fuera del
/// hilo principal (red asíncrona + escaneo en el bloqueador de tareas): la
/// interfaz no se bloquea.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_catalog_refresh(
    app: tauri::AppHandle,
    store: State<'_, ProfileStore>,
    cache: State<'_, CatalogCache>,
    engine_id: String,
) -> Result<CatalogReport, UiText> {
    let definition = resolve_catalog_engine(&engine_id)?;

    // Límite de peticiones comprobado primero: dentro del intervalo mínimo
    // no se lanza ni el escaneo local ni la red; se devuelve el estado
    // conservado con el motivo declarado.
    let now = now_ms();
    if let Some(remaining_ms) = cache.cooldown_remaining(definition.id.as_str(), now) {
        return Ok(report_while_waiting(
            &cache,
            definition.id.as_str(),
            remaining_ms,
            now,
        ));
    }

    let (installations, local_scan) = local_installations(&app, &store).await;
    let transport = GithubReleasesTransport::new();
    refresh_engine(
        &cache,
        &transport,
        &definition,
        &installations,
        local_scan,
        now,
    )
    .await
}

/// Escaneo local de solo lectura (mismas fuentes acotadas que la tarjeta
/// «Instalaciones locales», sin carpetas del usuario): corre en el bloqueador
/// de tareas para no bloquear la interfaz. Las instalaciones creadas por la app
/// (T1.5A) se reportan también aquí (misma raíz que el descubrimiento).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
async fn local_installations(
    app: &tauri::AppHandle,
    store: &ProfileStore,
) -> (Vec<EngineInstallation>, Option<CatalogLocalScan>) {
    let (mut inputs, assembly_warnings) = super::discovery::default_scan_inputs(store);
    inputs.app_installation_root = super::install::app_installation_root(app);
    let local_report =
        tauri::async_runtime::spawn_blocking(move || super::discovery::scan(&inputs)).await;

    match local_report {
        Ok(report) => {
            let mut warnings = assembly_warnings;
            warnings.extend(report.warnings);
            let installation_count = report.installations.len();
            (
                report.installations,
                Some(CatalogLocalScan {
                    scanned_at_ms: report.scanned_at_ms,
                    installation_count,
                    warnings,
                }),
            )
        }
        // Escaneo local fallido: el catálogo continúa (la red es lo
        // esencial); se declara la ausencia del escaneo.
        Err(_) => (Vec::new(), None),
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("catalog.error.unreachable", &[]),
    UiCode::new("catalog.error.timeout", &[]),
    UiCode::new("catalog.error.httpStatus", &[("code", ParamKind::Int)]),
    UiCode::new("catalog.error.rateLimited", &[]),
    UiCode::new("catalog.error.limitedUntil", &[("untilMs", ParamKind::Int)]),
    UiCode::new("catalog.error.tooLarge", &[]),
    UiCode::new("catalog.error.redirect", &[]),
    UiCode::new("catalog.error.invalidResponse", &[]),
    UiCode::new(
        "catalog.error.sourceRejected",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "catalog.error.cooldown",
        &[("interval", ParamKind::Int), ("remaining", ParamKind::Int)],
    ),
    UiCode::new("catalog.error.other", &[]),
    UiCode::new("source.policy.segments", &[]),
    UiCode::new("source.policy.notHttps", &[("scheme", ParamKind::Text)]),
    UiCode::new("source.policy.notGithubApi", &[("host", ParamKind::Text)]),
    UiCode::new(
        "source.policy.notRepositoryQuery",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new("catalog.error.noSource", &[("engine", ParamKind::Text)]),
    UiCode::new(
        "catalog.error.noRemoteSource",
        &[("engine", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::registry::{DiscoverySource, EngineRegistry};
    use std::sync::atomic::{AtomicUsize, Ordering};

    // -----------------------------------------------------------------------
    // Transporte de prueba: fixtures aislados (NINGUNA prueba depende de la
    // disponibilidad de GitHub ni toca la red real).
    // -----------------------------------------------------------------------

    struct FixtureTransport {
        responses: Mutex<Vec<Result<String, CatalogError>>>,
        calls: AtomicUsize,
        urls: Mutex<Vec<String>>,
    }

    impl FixtureTransport {
        fn new(responses: Vec<Result<String, CatalogError>>) -> Self {
            Self {
                responses: Mutex::new(responses),
                calls: AtomicUsize::new(0),
                urls: Mutex::new(Vec::new()),
            }
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        fn requested_urls(&self) -> Vec<String> {
            self.urls.lock().expect("urls disponibles").clone()
        }
    }

    impl ReleaseTransport for FixtureTransport {
        fn fetch_page<'a>(
            &'a self,
            url: &'a str,
        ) -> FetchFuture<'a, Result<Vec<u8>, CatalogError>> {
            Box::pin(async move {
                self.urls
                    .lock()
                    .expect("urls disponibles")
                    .push(url.to_string());
                let index = self.calls.fetch_add(1, Ordering::SeqCst);
                let response = {
                    let responses = self.responses.lock().expect("respuestas disponibles");
                    if index < responses.len() {
                        responses[index].clone()
                    } else {
                        // Agotadas: se repite la última programada.
                        responses
                            .last()
                            .cloned()
                            .unwrap_or(Err(CatalogError::Other))
                    }
                };
                let body = response?;
                // El mismo tope que el transporte de verdad.
                check_size(body.len())?;
                Ok(body.into_bytes())
            })
        }
    }

    // -----------------------------------------------------------------------
    // Fixtures y helpers
    // -----------------------------------------------------------------------

    /// Definición real de Basalt del registro (fuente oficial verificada).
    fn basalt_definition_fixture() -> EngineDefinition {
        EngineRegistry::builtin()
            .get(&crate::engines::registry::basalt_id())
            .expect("Basalt registrado")
            .clone()
    }

    /// Release con la forma real de la GitHub API (campos que consume el
    /// extractor; el resto de campos de la API se ignoran sin más).
    fn release_fixture(id: u64, tag: &str, prerelease: bool, assets: Vec<Value>) -> Value {
        serde_json::json!({
            "id": id,
            "tag_name": tag,
            "name": format!("Basalt {tag}"),
            "draft": false,
            "prerelease": prerelease,
            "published_at": "2026-12-06T23:45:26Z",
            "assets": assets,
        })
    }

    fn asset_fixture(id: u64, name: &str, size: u64, digest: Option<&str>) -> Value {
        let mut asset = serde_json::json!({
            "id": id,
            "name": name,
            "size": size,
            "browser_download_url": format!("https://github.com/jesdga95/basalt/releases/download/x/{name}"),
        });
        if let Some(digest) = digest {
            asset["digest"] = serde_json::json!(digest);
        }
        asset
    }

    // -----------------------------------------------------------------------
    // llama.cpp: la estable apunta a la compilación que lleva los paquetes
    // -----------------------------------------------------------------------

    /// SHA-256 publicado de `nightly-tag.txt` en las versiones de verdad: el de la 1.2.0
    /// dice «b13368» y el de la 1.3.0, «b13865».
    const POINTER_1_2_0: &str =
        "sha256:751931f6bc040682f10b60f0878e94fb5b0d5d2f410098e70b830c18191aa755";
    const POINTER_1_3_0: &str =
        "sha256:80fcca543e3ee239ceacafa50ce4742bbfc1ebff7f4e164d652ea1dc80d39474";
    const LLAMA_API: &str = "https://api.github.com/repos/ggml-org/llama.cpp";

    fn llama_definition_fixture() -> EngineDefinition {
        EngineRegistry::builtin()
            .get(&crate::engines::registry::llama_id())
            .expect("llama.cpp registrado")
            .clone()
    }

    /// Lo que contesta GitHub de una versión de llama.cpp: su ficha, la de la compilación que
    /// nombra y en qué se diferencia el código de las dos etiquetas.
    fn llama_answers(version: &str, build: &str, pointer: &str, comparison: &str) -> Vec<Value> {
        let tag = format!("v{version}");
        let mut stable = release_fixture(
            1,
            &tag,
            false,
            vec![asset_fixture(10, "nightly-tag.txt", 7, Some(pointer))],
        );
        stable["name"] = tag.into();
        let package = format!("llama-{build}-bin-win-cpu-x64.zip");
        let build = release_fixture(
            2,
            build,
            true,
            vec![asset_fixture(20, &package, 27_446_602, Some(POINTER_1_2_0))],
        );
        vec![stable, build, serde_json::json!({ "status": comparison })]
    }

    fn pointer_to(build: &str) -> String {
        format!("sha256:{:x}", Sha256::digest(format!("{build}\n")))
    }

    /// Una versión que todavía no existe.
    fn llama_from_the_future(comparison: &str) -> Vec<Value> {
        llama_answers("9.0.0", "b99999", &pointer_to("b99999"), comparison)
    }

    /// La última que se probó, y lo que contesta GitHub de ella.
    fn tested_llama() -> (String, Vec<Value>) {
        let definition = llama_definition_fixture();
        let tested = definition.verified_versions.last().expect("una probada");
        let answers = llama_answers(
            &tested.version,
            "b10000",
            &pointer_to("b10000"),
            "identical",
        );
        (tested.version.clone(), answers)
    }

    async fn refresh_llama(responses: Vec<Value>) -> (CatalogReport, Vec<String>) {
        let answers = responses.iter().map(|value| Ok(value.to_string()));
        refresh_llama_with(answers.collect()).await
    }

    async fn refresh_llama_with(
        answers: Vec<Result<String, CatalogError>>,
    ) -> (CatalogReport, Vec<String>) {
        let transport = FixtureTransport::new(answers);
        let report = refresh_engine(
            &CatalogCache::default(),
            &transport,
            &llama_definition_fixture(),
            &[],
            None,
            1_000,
        )
        .await
        .expect("informe");
        (report, transport.requested_urls())
    }

    #[tokio::test]
    async fn la_estable_de_llama_cpp_lleva_los_paquetes_de_su_compilacion() {
        let answers = llama_answers("1.2.0", "b13368", POINTER_1_2_0, "identical");
        let (report, urls) = refresh_llama(answers).await;
        assert_eq!(report.error, None);
        let asked = [
            "releases/latest",
            "releases/tags/b13368",
            "compare/b13368...v1.2.0",
        ];
        assert_eq!(urls, asked.map(|part| format!("{LLAMA_API}/{part}")));
        assert_eq!(report.releases.len(), 1);
        let release = &report.releases[0];
        // La versión que ve el usuario es la estable; el tag, el de descarga.
        assert_eq!(release.version.as_deref(), Some("1.2.0"));
        assert_eq!(release.name.as_deref(), Some("v1.2.0"));
        assert_eq!(release.channel, ReleaseChannel::Stable);
        assert_eq!(release.tag, "b13368");
        assert_eq!(
            release.windows_x64_asset().map(|asset| asset.asset_id),
            Some(20)
        );
    }

    /// Las fichas de la 1.3.0 de verdad (2026-12-31) nombran dos commits distintos, y sus
    /// etiquetas salen del mismo: GitHub no usa ese campo si la etiqueta ya existe.
    #[tokio::test]
    async fn cuenta_el_codigo_de_las_etiquetas_y_no_el_que_dice_la_ficha() {
        let mut answers = llama_answers("1.3.0", "b13865", POINTER_1_3_0, "identical");
        answers[0]["target_commitish"] = "e805ea6e42950253a1e01e3eb66f7fb147d5648b".into();
        answers[1]["target_commitish"] = "f1abd29bce8675f9c57a8d970e8a520b37f87b2a".into();
        let (report, urls) = refresh_llama(answers).await;
        assert_eq!(report.error, None);
        assert_eq!(report.releases.len(), 1);
        assert_eq!(report.releases[0].version.as_deref(), Some("1.3.0"));
        assert_eq!(report.releases[0].tag, "b13865");
        let asked = [
            "releases/latest",
            "releases/tags/b13865",
            "compare/b13865...v1.3.0",
        ];
        assert_eq!(urls, asked.map(|part| format!("{LLAMA_API}/{part}")));
    }

    #[tokio::test]
    async fn si_la_mas_nueva_no_se_entiende_se_ofrece_la_probada() {
        for comparison in ["ahead", "behind", "diverged"] {
            let mut answers = llama_from_the_future(comparison);
            // Que las fichas digan lo mismo no lo arregla.
            answers[0]["target_commitish"] = "f1abd29bce8675f9c57a8d970e8a520b37f87b2a".into();
            answers[1]["target_commitish"] = "f1abd29bce8675f9c57a8d970e8a520b37f87b2a".into();
            let (version, tested) = tested_llama();
            answers.extend(tested);
            let (report, urls) = refresh_llama(answers).await;
            assert_eq!(report.error, None, "{comparison}");
            assert_eq!(report.releases.len(), 1);
            assert_eq!(report.releases[0].version.as_deref(), Some(&*version));
            assert_eq!(report.releases[0].tag, "b10000");
            let asked = [
                "releases/latest".to_string(),
                "releases/tags/b99999".to_string(),
                "compare/b99999...v9.0.0".to_string(),
                format!("releases/tags/v{version}"),
                "releases/tags/b10000".to_string(),
                format!("compare/b10000...v{version}"),
            ];
            assert_eq!(urls, asked.map(|part| format!("{LLAMA_API}/{part}")));
        }
    }

    /// La compilación que nombra, o su etiqueta, puede haberse borrado.
    #[tokio::test]
    async fn si_ya_no_esta_su_compilacion_tambien_se_ofrece_la_probada() {
        for found in [1, 2] {
            let newest = llama_from_the_future("identical");
            let mut answers: Vec<Result<String, CatalogError>> = newest[..found]
                .iter()
                .map(|value| Ok(value.to_string()))
                .collect();
            answers.push(Err(CatalogError::HttpStatus(404)));
            let (version, tested) = tested_llama();
            answers.extend(tested.iter().map(|value| Ok(value.to_string())));
            let (report, urls) = refresh_llama_with(answers).await;
            assert_eq!(report.error, None);
            assert_eq!(report.releases[0].version.as_deref(), Some(&*version));
            assert_eq!(urls.len(), found + 4);
        }
    }

    /// Sin conexión o con el tope de consultas de GitHub no se insiste, se corte donde se corte.
    #[tokio::test]
    async fn si_no_contesta_nadie_no_se_pregunta_otra_vez() {
        for error in [CatalogError::Timeout, CatalogError::HttpStatus(500)] {
            let code = error.code();
            for answered in 0..3 {
                let mut answers: Vec<Result<String, CatalogError>> =
                    llama_from_the_future("identical")[..answered]
                        .iter()
                        .map(|value| Ok(value.to_string()))
                        .collect();
                answers.push(Err(error.clone()));
                let (report, urls) = refresh_llama_with(answers).await;
                assert_eq!(report.error.expect("error").code, code);
                assert!(report.releases.is_empty());
                assert_eq!(urls.len(), answered + 1, "{code}");
            }
        }
    }

    #[tokio::test]
    async fn una_compilacion_que_no_se_reconoce_no_se_ofrece() {
        let answers = |pointer: &str| llama_answers("1.2.0", "b13368", pointer, "identical");
        let unknown = answers(&format!("sha256:{}", "0".repeat(64)));
        let mut without_pointer = answers(POINTER_1_2_0);
        without_pointer[0]["assets"] = serde_json::json!([]);
        let mut other_tag = answers(POINTER_1_2_0);
        other_tag[1]["tag_name"] = "b13369".into();
        let mut other_code = answers(POINTER_1_2_0);
        other_code[2]["status"] = "behind".into();
        let mut without_comparison = answers(POINTER_1_2_0);
        without_comparison[2] = serde_json::json!({ "message": "otra cosa" });
        // Cada caso, y hasta qué consulta llega.
        for (answers, asked) in [
            (unknown, 1),
            (without_pointer, 1),
            (other_tag, 2),
            (other_code, 3),
            (without_comparison, 3),
        ] {
            // Ni la más nueva ni la probada.
            let answers = [&answers[..asked], &answers[..asked]].concat();
            let (report, urls) = refresh_llama(answers).await;
            assert_eq!(report.error.expect("error").code, "invalidResponse");
            assert!(report.releases.is_empty());
            assert_eq!(urls.len(), asked * 2);
        }
    }

    fn windows_x64_asset(tag: &str) -> Value {
        // Identificador determinista a partir del tag (los tests no dependen
        // de identificadores reales de la fuente).
        let id = 853_000_000 + tag.bytes().map(u64::from).sum::<u64>();
        asset_fixture(
            id,
            &format!("basalt-{tag}-windows-x64.zip"),
            113_947_537,
            Some("sha256:bc39b60e2929ca274f693b7c7a76e988698a052a37c36f90765d9bac1aebe65c"),
        )
    }

    fn installation_fixture(
        id: &str,
        version: Option<&str>,
        basis: VersionBasis,
    ) -> EngineInstallation {
        let mut installation = EngineInstallation::new(
            id,
            crate::engines::registry::basalt_id(),
            format!("C:\\IA-Local\\Engines\\{id}\\bin\\basalt.exe").into(),
            DiscoverySource::KnownDirectory,
        )
        .expect("identificador de prueba válido");
        installation.version = version.map(str::to_string);
        installation.version_basis = basis;
        installation
    }

    fn ok(body: String) -> Result<String, CatalogError> {
        Ok(body)
    }

    // -----------------------------------------------------------------------
    // Procesamiento de releases y assets; estables y preliminares
    // -----------------------------------------------------------------------

    #[test]
    fn extrae_reales_con_canales_digest_y_candidatura_de_plataforma() {
        // Fixture con la forma real de la API: estable con digest y tamaño,
        // preliminar, y un borrador que NO se anuncia.
        let definition = basalt_definition_fixture();
        let mut draft = release_fixture(471_621_047, "v0.9.0", false, vec![]);
        draft["draft"] = serde_json::json!(true);
        let pages = vec![serde_json::json!([
            release_fixture(
                471_621_045,
                "v0.7.1",
                false,
                vec![
                    windows_x64_asset("v0.7.1"),
                    asset_fixture(
                        853_518_957,
                        "basalt-v0.7.1-linux-x64.tar.gz",
                        116_262_205,
                        None
                    ),
                    asset_fixture(
                        853_518_956,
                        "basalt-v0.7.1-linux-arm64.tar.gz",
                        114_541_740,
                        None
                    ),
                ],
            ),
            release_fixture(
                471_621_046,
                "v0.8.0-rc1",
                true,
                vec![windows_x64_asset("v0.8.0-rc1")],
            ),
            draft,
        ])];
        let fetched = extract_releases(&pages, PER_PAGE as usize, &definition);
        assert_eq!(fetched.releases.len(), 2, "el borrador no se anuncia");
        assert_eq!(fetched.skipped_releases, 0);
        assert_eq!(fetched.skipped_assets, 0);

        let stable = &fetched.releases[0];
        assert_eq!(stable.id, 471_621_045);
        assert_eq!(stable.tag, "v0.7.1");
        assert_eq!(stable.version.as_deref(), Some("0.7.1"));
        assert_eq!(stable.channel, ReleaseChannel::Stable);
        // Versión publicada NO verificada: la compatibilidad es desconocida.
        assert_eq!(stable.compatibility, CapabilitySupport::Unknown);
        // Candidatura Windows x64 deducida del nombre del paquete.
        let windows_asset = stable
            .windows_x64_asset()
            .expect("debe existir el paquete Windows x64");
        // Identidad del asset en la fuente (T1.5A: la consume el instalador).
        assert_eq!(
            windows_asset.asset_id,
            853_000_000 + "v0.7.1".bytes().map(u64::from).sum::<u64>()
        );
        assert_eq!(windows_asset.name, "basalt-v0.7.1-windows-x64.zip");
        assert_eq!(windows_asset.size_bytes, Some(113_947_537));
        assert_eq!(
            windows_asset.digest.as_deref(),
            Some("sha256:bc39b60e2929ca274f693b7c7a76e988698a052a37c36f90765d9bac1aebe65c")
        );
        assert_eq!(
            windows_asset.platform,
            Some(AssetPlatform {
                os: AssetOs::Windows,
                arch: AssetArch::X64,
            })
        );
        // Linux sin candidatura Windows: la búsqueda Windows x64 no los ve.
        assert_eq!(
            stable.assets[1].platform,
            Some(AssetPlatform {
                os: AssetOs::Linux,
                arch: AssetArch::X64,
            })
        );

        // La preliminar se distingue por su canal y su versión analizada.
        let prerelease = &fetched.releases[1];
        assert_eq!(prerelease.channel, ReleaseChannel::Prerelease);
        assert_eq!(prerelease.version.as_deref(), Some("0.8.0-rc1"));
    }

    #[test]
    fn una_version_verificada_se_marca_compatible_con_evidencia() {
        // 0.7.0 está en `verified_versions` de la definición: su release
        // publicada se marca con evidencia; el resto, desconocida.
        let definition = basalt_definition_fixture();
        let pages = vec![serde_json::json!([release_fixture(
            470_727_187,
            "v0.7.0",
            false,
            vec![windows_x64_asset("v0.7.0")],
        ),])];
        let fetched = extract_releases(&pages, PER_PAGE as usize, &definition);
        assert_eq!(
            fetched.releases[0].compatibility,
            CapabilitySupport::Supported
        );
    }

    #[test]
    fn un_asset_sin_identificador_se_descarta_y_se_contabiliza() {
        // T1.5A: el instalador consume la identidad del asset (`assetId`) para
        // la procedencia del recibo. Un asset sin `id` numérico es una forma
        // inválida: se descarta y se CONTABILIZA (la release sobrevive).
        let definition = basalt_definition_fixture();
        let sin_id = serde_json::json!({
            "name": "basalt-v0.7.1-windows-x64.zip",
            "size": 113_947_537,
            "browser_download_url": "https://github.com/jesdga95/basalt/releases/download/v0.7.1/basalt-v0.7.1-windows-x64.zip",
            "digest": "sha256:bc39b60e2929ca274f693b7c7a76e988698a052a37c36f90765d9bac1aebe65c",
        });
        let id_invalido = serde_json::json!({
            "id": "no-numerico",
            "name": "basalt-v0.7.1-linux-x64.tar.gz",
            "browser_download_url": "https://github.com/jesdga95/basalt/releases/download/v0.7.1/basalt-v0.7.1-linux-x64.tar.gz",
        });
        let pages = vec![serde_json::json!([release_fixture(
            471_621_045,
            "v0.7.1",
            false,
            vec![sin_id, id_invalido, windows_x64_asset("v0.7.1")],
        ),])];
        let fetched = extract_releases(&pages, PER_PAGE as usize, &definition);
        assert_eq!(
            fetched.skipped_assets, 2,
            "los dos assets sin id se descartan"
        );
        assert_eq!(fetched.releases.len(), 1, "la release sobrevive");
        assert_eq!(fetched.releases[0].assets.len(), 1);
        assert!(fetched.releases[0].assets[0].asset_id > 0);
    }

    #[test]
    fn el_contrato_ipc_del_asset_incluye_assetid_y_deja_un_golden() {
        // El JSON REAL que consume el frontend: la misma serialización que
        // produce el catálogo hacia la interfaz. Fija el contrato público del
        // asset (T1.5A añade `assetId`, cambio aditivo) y lo COMPARA contra
        // el golden file que la regresión TypeScript
        // (`src/lib/__tests__/engineCatalog.test.ts`) lee (regeneración
        // deliberada solo con LAWA_UPDATE_GOLDEN=1).
        let definition = basalt_definition_fixture();
        let pages = vec![serde_json::json!([release_fixture(
            471_621_045,
            "v0.7.1",
            false,
            vec![windows_x64_asset("v0.7.1")],
        ),])];
        let fetched = extract_releases(&pages, PER_PAGE as usize, &definition);
        let asset = &fetched.releases[0].assets[0];
        let json = serde_json::to_value(asset).expect("el asset debe serializar");
        // El campo público es `assetId` (camelCase): la forma cruda `id` de la
        // fuente NO es parte del contrato IPC.
        assert_eq!(
            json["assetId"],
            serde_json::json!(853_000_000 + "v0.7.1".bytes().map(u64::from).sum::<u64>())
        );
        assert!(
            json.get("id").is_none(),
            "el campo público no debe ser `id`"
        );
        assert_eq!(
            json["name"],
            serde_json::json!("basalt-v0.7.1-windows-x64.zip")
        );

        // Golden file consumido por la regresión TypeScript del contrato IPC:
        // comparación con regeneración deliberada (LAWA_UPDATE_GOLDEN=1).
        crate::engines::golden::assert_golden("engine_catalog_asset", &json);
    }

    // -----------------------------------------------------------------------
    // Comparación de versiones (numérica, nunca lexicográfica)
    // -----------------------------------------------------------------------

    #[test]
    fn las_versiones_se_comparan_numericamente_no_lexicograficamente() {
        let parse = |raw: &str| parse_version(raw).expect("versión analizable");
        // La trampa lexicográfica: «0.10.0» > «0.9.0» (como cadenas sería al revés).
        assert_eq!(
            compare_versions(&parse("0.10.0"), &parse("0.9.0")),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            compare_versions(&parse("0.7.10"), &parse("0.7.9")),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            compare_versions(&parse("1.0.0"), &parse("0.99.99")),
            std::cmp::Ordering::Greater
        );
        // Núcleos de distinta longitud: el más corto se rellena con 0.
        assert_eq!(
            compare_versions(&parse("0.7"), &parse("0.7.0")),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            compare_versions(&parse("v0.7.1"), &parse("0.7.1")),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            compare_versions(&parse("0.6.2"), &parse("0.7.0")),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn las_prereleases_no_son_estables_y_ordenan_con_precedencia_semver() {
        let parse = |raw: &str| parse_version(raw).expect("versión analizable");
        // Misma versión: la estable precede a la de prerelease.
        assert_eq!(
            compare_versions(&parse("0.8.0"), &parse("0.8.0-rc1")),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            compare_versions(&parse("0.8.0-rc1"), &parse("0.8.0")),
            std::cmp::Ordering::Less
        );
        // Identificadores de prerelease puros (solo dígitos): comparados
        // NUMÉRICAMENTE («10» > «9», no lexicográficamente).
        assert_eq!(
            compare_versions(&parse("0.8.0-10"), &parse("0.8.0-9")),
            std::cmp::Ordering::Greater
        );
        // Identificadores alfanuméricos: la precedencia semver los ordena
        // léxicamente en ASCII (por eso «rc10» < «rc9»: «1» < «9» en la
        // primera posición distinta). Es la regla del estándar, no una
        // comparación lexicográfica de VERSIONES: el núcleo numérico manda
        // siempre y estos sufijos solo ordenan prereleases del mismo núcleo.
        assert_eq!(
            compare_versions(&parse("0.8.0-rc10"), &parse("0.8.0-rc9")),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            compare_versions(&parse("0.8.0-rc1"), &parse("0.8.0-rc2")),
            std::cmp::Ordering::Less
        );
        // Un numérico precede a un alfanumérico; el prefijo «rc» es menor.
        assert_eq!(
            compare_versions(&parse("0.8.0-1"), &parse("0.8.0-rc1")),
            std::cmp::Ordering::Less
        );
        // Núcleos distintos mandan siempre: 0.8.0-rc1 > 0.7.9.
        assert_eq!(
            compare_versions(&parse("0.8.0-rc1"), &parse("0.7.9")),
            std::cmp::Ordering::Greater
        );
    }

    #[test]
    fn un_tag_irreconocible_no_produce_version() {
        assert!(parse_version("latest").is_none());
        assert!(parse_version("").is_none());
        assert!(parse_version("v").is_none());
        assert!(parse_version("0.7").is_some());
        assert!(parse_version("0.7.1x").is_none());
        assert!(parse_version("1..2").is_none());
        assert!(parse_version("-rc1").is_none());
        // La versión normalizada conserva el sufijo de prerelease.
        let parsed = parse_version("v0.8.0-rc1").expect("analizable");
        assert_eq!(normalized_version(&parsed), "0.8.0-rc1");
    }

    // -----------------------------------------------------------------------
    // Fechas RFC 3339 y candidaturas de plataforma
    // -----------------------------------------------------------------------

    #[test]
    fn las_fechas_rfc3339_se_convierten_a_epoch_con_desplazamientos() {
        // Referencia: el epoch.
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        // Fecha real de la GitHub API verificada (release v0.7.1).
        let base = parse_rfc3339_ms("2026-12-06T00:00:00Z").expect("fecha válida");
        let full = parse_rfc3339_ms("2026-12-06T23:45:26Z").expect("fecha válida");
        assert_eq!(full - base, (23 * 3600 + 45 * 60 + 26) * 1000);
        // Fracción opcional: misma marca que sin fracción.
        assert_eq!(
            parse_rfc3339_ms("2026-12-06T23:45:26.500Z"),
            parse_rfc3339_ms("2026-12-06T23:45:26Z")
        );
        // Desplazamientos: 01:00+02:00 == 23:00 del día anterior en Z.
        assert_eq!(
            parse_rfc3339_ms("2026-12-06T01:00:00+02:00"),
            parse_rfc3339_ms("2026-12-05T23:00:00Z")
        );
        assert_eq!(
            parse_rfc3339_ms("2026-12-05T20:00:00-0300"),
            parse_rfc3339_ms("2026-12-05T23:00:00Z")
        );
        // Formas no reconocidas: `None` (la fecha se muestra como no
        // disponible, nunca se inventa).
        assert_eq!(parse_rfc3339_ms("no-es-fecha"), None);
        assert_eq!(parse_rfc3339_ms("2026-13-06T00:00:00Z"), None);
        assert_eq!(parse_rfc3339_ms("2026-02-30T00:00:00Z"), None);
        assert_eq!(parse_rfc3339_ms("2026-12-06T25:00:00Z"), None);
        assert_eq!(parse_rfc3339_ms("2026-12-06T23:45:26"), None);
    }

    #[test]
    fn la_plataforma_del_paquete_se_deduce_de_forma_conservadora() {
        assert_eq!(
            infer_asset_platform("basalt-v0.7.1-windows-x64.zip"),
            Some(AssetPlatform {
                os: AssetOs::Windows,
                arch: AssetArch::X64,
            })
        );
        assert_eq!(
            infer_asset_platform("basalt-v0.7.1-linux-arm64.tar.gz"),
            Some(AssetPlatform {
                os: AssetOs::Linux,
                arch: AssetArch::Arm64,
            })
        );
        // Mayúsculas y alias: sin distinguir mayúsculas; `amd64` ≡ x64.
        assert!(infer_asset_platform("BASALT-WINDOWS-AMD64.ZIP").is_some());
        // Sin tokens inequívocos: desconocido, nunca inferido por descarte.
        assert_eq!(infer_asset_platform("checksums.txt"), None);
        assert_eq!(infer_asset_platform("basalt-source-code.tar.gz"), None);
        assert_eq!(infer_asset_platform("basalt-v0.7.1-windows.zip"), None);
    }

    // -----------------------------------------------------------------------
    // Respuestas incompletas o inválidas
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn una_respuesta_invalida_o_incompleta_se_declara() {
        let definition = basalt_definition_fixture();

        // JSON no válido: error declarado, sin datos. (Caché y tiempo propios
        // por escenario: el límite de peticiones es por motor y por caché.)
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![ok("{no json!!".to_string())]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("el fallo viaja dentro del informe");
        assert_eq!(
            report.error.as_ref().map(|e| e.code.as_str()),
            Some("invalidResponse")
        );
        assert!(report.releases.is_empty());

        // Nivel superior que no es matriz: también `invalidResponse`.
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![ok(r#"{"objects": true}"#.to_string())]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("el fallo viaja dentro del informe");
        assert_eq!(
            report.error.as_ref().map(|e| e.code.as_str()),
            Some("invalidResponse")
        );

        // Matriz vacía: consulta exitosa sin releases (no es un error).
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![ok("[]".to_string())]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("consulta exitosa");
        assert_eq!(report.error, None);
        assert!(report.releases.is_empty());
        assert!(report.fetched_at_ms.is_some());
    }

    #[test]
    fn las_entradas_invalidas_se_descartan_y_contabilizan() {
        let definition = basalt_definition_fixture();
        let pages = vec![serde_json::json!([
            // Sin `id`: inválida.
            { "tag_name": "v1.0.0", "assets": [] },
            // Sin `tag_name`: inválida.
            { "id": 2, "assets": [] },
            // Prerelease con tipo inesperado: entrada no confiable.
            { "id": 3, "tag_name": "v1.1.0", "prerelease": "yes", "assets": [] },
            // Válida con un asset inválido (sin URL de descarga NI
            // identificador —ambos obligatorios desde T1.5A—): el asset se
            // descarta y cuenta, la release se conserva.
            {
                "id": 4,
                "tag_name": "v1.2.0",
                "prerelease": false,
                "assets": [
                    { "name": "roto.zip" },
                    {
                        "id": 5,
                        "name": "bueno.zip",
                        "browser_download_url": "https://x/bueno.zip",
                    },
                ],
            },
        ])];
        let fetched = extract_releases(&pages, PER_PAGE as usize, &definition);
        assert_eq!(fetched.releases.len(), 1);
        assert_eq!(fetched.skipped_releases, 3);
        assert_eq!(fetched.skipped_assets, 1);
        assert_eq!(fetched.releases[0].assets.len(), 1);
        assert_eq!(fetched.releases[0].assets[0].name, "bueno.zip");
    }

    // -----------------------------------------------------------------------
    // Paginación acotada y límites de peticiones
    // -----------------------------------------------------------------------

    fn full_page(count: usize) -> String {
        let releases: Vec<Value> = (0..count)
            .map(|index| {
                release_fixture(
                    index as u64,
                    &format!("v0.0.{index}"),
                    false,
                    vec![windows_x64_asset(&format!("v0.0.{index}"))],
                )
            })
            .collect();
        serde_json::to_string(&releases).expect("fixture serializable")
    }

    #[tokio::test]
    async fn la_paginacion_se_acota_al_maximo_de_paginas() {
        let definition = basalt_definition_fixture();
        // Tres páginas llenas: se agota MAX_PAGES y el truncado se declara.
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![
            ok(full_page(PER_PAGE as usize)),
            ok(full_page(PER_PAGE as usize)),
            ok(full_page(PER_PAGE as usize)),
        ]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("consulta exitosa");
        assert_eq!(
            transport.call_count(),
            MAX_PAGES,
            "no se pide más allá del límite"
        );
        assert!(report.truncated, "el truncado se declara, nunca se oculta");
        assert_eq!(report.releases.len(), MAX_PAGES * PER_PAGE as usize);
        // Las URLs solicitadas son las construidas desde la fuente tipada.
        let urls = transport.requested_urls();
        assert_eq!(urls.len(), MAX_PAGES);
        assert!(urls[0].starts_with("https://api.github.com/repos/jesdga95/basalt/releases?"));

        // Página final corta: la paginación termina antes del límite.
        let cache = CatalogCache::default();
        let transport =
            FixtureTransport::new(vec![ok(full_page(PER_PAGE as usize)), ok(full_page(3))]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("consulta exitosa");
        assert_eq!(transport.call_count(), 2);
        assert!(!report.truncated);
        assert_eq!(report.releases.len(), PER_PAGE as usize + 3);
    }

    /// La página de Strata del 2026-12-30: veinte versiones, y la mayor ocupa
    /// 211.791 bytes. Con el tope de 2 MiB no cabía, y nadie podía instalarla.
    #[tokio::test]
    async fn una_pagina_de_versiones_como_la_mayor_de_strata_cabe() {
        let definition = basalt_definition_fixture();
        let releases: Vec<Value> = (0..PER_PAGE as u64)
            .map(|index| {
                let tag = format!("v0.1.{index}");
                let mut release =
                    release_fixture(index, &tag, false, vec![windows_x64_asset(&tag)]);
                release["body"] = Value::from("n".repeat(211_791));
                release
            })
            .collect();
        let page = serde_json::to_string(&releases).expect("fixture serializable");
        assert!(page.len() > 4_000_000, "la página pesa como las de verdad");
        let transport = FixtureTransport::new(vec![ok(page), ok("[]".to_string())]);
        let report = refresh_engine(
            &CatalogCache::default(),
            &transport,
            &definition,
            &[],
            None,
            1_000,
        )
        .await
        .expect("consulta exitosa");
        assert_eq!(report.error.map(|error| error.code), None);
        assert_eq!(report.releases.len(), PER_PAGE as usize);
    }

    #[tokio::test]
    async fn si_las_versiones_no_caben_se_piden_menos_en_vez_de_rendirse() {
        let definition = basalt_definition_fixture();
        let fewer = FEWER_PER_PAGE as usize;
        // Da igual en qué página pase: se empieza de nuevo con páginas cortas.
        for fitting in [vec![], vec![ok(full_page(PER_PAGE as usize))]] {
            let before = fitting.len();
            let mut responses = fitting;
            responses.push(Err(CatalogError::TooLarge));
            responses.push(ok(full_page(fewer)));
            responses.push(ok(full_page(2)));
            let transport = FixtureTransport::new(responses);
            let report = refresh_engine(
                &CatalogCache::default(),
                &transport,
                &definition,
                &[],
                None,
                1_000,
            )
            .await
            .expect("consulta exitosa");
            assert_eq!(report.error.map(|error| error.code), None);
            assert_eq!(report.releases.len(), fewer + 2);
            assert!(!report.truncated, "la última página no estaba llena");
            let urls = transport.requested_urls();
            assert!(urls[before].ends_with(&format!("?per_page={PER_PAGE}&page={}", before + 1)));
            assert_eq!(
                urls[before + 1..]
                    .iter()
                    .map(|url| url.split_once('?').expect("con consulta").1)
                    .collect::<Vec<_>>(),
                [
                    format!("per_page={fewer}&page=1"),
                    format!("per_page={fewer}&page=2")
                ]
            );
        }
    }

    #[tokio::test]
    async fn si_ni_asi_caben_lo_dice_y_no_insiste() {
        let transport = FixtureTransport::new(vec![Err(CatalogError::TooLarge)]);
        let report = refresh_engine(
            &CatalogCache::default(),
            &transport,
            &basalt_definition_fixture(),
            &[],
            None,
            1_000,
        )
        .await
        .expect("el motivo viaja dentro del informe");
        assert_eq!(
            report.error.map(|error| error.code).as_deref(),
            Some("tooLarge")
        );
        assert_eq!(transport.call_count(), 2, "una vez con cada tamaño");
    }

    /// Con páginas cortas, el truncado se mide con SU tamaño.
    #[tokio::test]
    async fn con_paginas_cortas_tambien_se_dice_si_hay_mas_versiones() {
        let short = || ok(full_page(FEWER_PER_PAGE as usize));
        let transport =
            FixtureTransport::new(vec![Err(CatalogError::TooLarge), short(), short(), short()]);
        let report = refresh_engine(
            &CatalogCache::default(),
            &transport,
            &basalt_definition_fixture(),
            &[],
            None,
            1_000,
        )
        .await
        .expect("consulta exitosa");
        assert!(report.truncated);
        assert_eq!(report.releases.len(), MAX_PAGES * FEWER_PER_PAGE as usize);
    }

    /// Prueba MANUAL, con Internet: las listas de verdad caben, con margen.
    /// Hay que pasarla antes de publicar una versión de ForJalAI:
    /// `cargo test --lib las_listas_de_verdad -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "pregunta a GitHub de verdad: unas 9 de las 60 consultas que deja por hora"]
    async fn las_listas_de_verdad_caben_con_margen() {
        /// El transporte de verdad, que apunta lo que pesa cada respuesta.
        struct Weighed(GithubReleasesTransport, Mutex<Vec<usize>>);
        impl ReleaseTransport for Weighed {
            fn fetch_page<'a>(
                &'a self,
                url: &'a str,
            ) -> FetchFuture<'a, Result<Vec<u8>, CatalogError>> {
                Box::pin(async move {
                    let bytes = self.0.fetch_page(url).await?;
                    self.1.lock().expect("pesos").push(bytes.len());
                    Ok(bytes)
                })
            }
        }
        for definition in EngineRegistry::builtin().list() {
            let transport = Weighed(GithubReleasesTransport::new(), Mutex::default());
            let report = refresh_engine(
                &CatalogCache::default(),
                &transport,
                definition,
                &[],
                None,
                1_000,
            )
            .await
            .expect("cada motor tiene su fuente");
            let name = &definition.display_name;
            let weights = transport.1.into_inner().expect("pesos");
            println!(
                "{name}: {} versiones; {weights:?} bytes",
                report.releases.len()
            );
            assert_eq!(report.error.map(|error| error.code), None, "{name}");
            assert!(!report.releases.is_empty(), "{name}");
            // A la mitad del tope ya hay que mirarlo.
            assert!(
                weights
                    .iter()
                    .all(|weight| *weight < MAX_RESPONSE_BYTES / 2),
                "{name}: {weights:?}"
            );
        }
    }

    #[tokio::test]
    async fn el_limite_de_peticiones_frena_las_consultas_repetidas() {
        let definition = basalt_definition_fixture();
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![ok("[]".to_string())]);

        // Primera consulta: consume red.
        refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("consulta exitosa");
        assert_eq!(transport.call_count(), 1);

        // Dentro del intervalo mínimo: NO consume red y declara `cooldown`.
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 2_000)
            .await
            .expect("el motivo viaja dentro del informe");
        assert_eq!(transport.call_count(), 1, "el cooldown no consume red");
        assert_eq!(
            report.error.as_ref().map(|e| e.code.as_str()),
            Some("cooldown")
        );

        // El rechazo por cooldown NO extiende la ventana: a los 60 s del
        // primer intento ya se puede consultar de nuevo.
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 61_000)
            .await
            .expect("consulta autorizada");
        assert_eq!(transport.call_count(), 2);
        assert_eq!(report.error, None);
    }

    // -----------------------------------------------------------------------
    // Regresiones del cooldown y del Mutex de la caché (corrección crítica:
    // `then_some` evaluaba la resta con antelación → desbordamiento `u64` →
    // pánico → envenenamiento del Mutex).
    // -----------------------------------------------------------------------

    /// Envenena el Mutex de la caché simulando un pánico con el lock
    /// sostenido (acceso directo al campo interno: misma módulo). No se
    /// asume que el pánico se propague: `catch_unwind` lo contiene.
    fn poison_cache_mutex(cache: &CatalogCache) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = cache
                .entries
                .lock()
                .expect("lock disponible para envenenar");
            panic!("pánico simulado con el lock de la caché sostenido");
        }));
    }

    #[test]
    fn el_cooldown_responde_correcto_en_cada_frontera_temporal() {
        let cache = CatalogCache::default();

        // Sin consultas anteriores: no hay ventana que aplicar.
        assert_eq!(cache.cooldown_remaining("basalt", 1_000), None);

        // Registro real del intento a t=1_000.
        assert!(cache.begin_attempt("basalt", 1_000).is_ok());

        // 0 ms transcurridos: cooldown completo (60 s).
        assert_eq!(cache.cooldown_remaining("basalt", 1_000), Some(60_000));
        // 59.999 ms transcurridos: queda exactamente 1 ms.
        assert_eq!(cache.cooldown_remaining("basalt", 60_999), Some(1));
        // Exactamente 60.000 ms: la ventana está cumplida (frontera exacta).
        assert_eq!(cache.cooldown_remaining("basalt", 61_000), None);
        // 60.001 ms: sin cooldown (aquí la versión defectuosa desbordaba).
        assert_eq!(cache.cooldown_remaining("basalt", 61_001), None);
        // 300.000 ms (varios minutos después): sin cooldown, sin pánico.
        assert_eq!(cache.cooldown_remaining("basalt", 301_000), None);
    }

    #[test]
    fn un_reloj_retrocedido_conserva_el_cooldown_sin_panic() {
        let cache = CatalogCache::default();
        assert!(cache.begin_attempt("basalt", 100_000).is_ok());

        // `now < last`: el tiempo transcurrido es desconocible; la política
        // es conservadora —`saturating_sub` produce 0 y el cooldown se
        // mantiene completo— en vez de panificar o asumir la ventana.
        assert_eq!(cache.cooldown_remaining("basalt", 1_000), Some(60_000));
        assert_eq!(cache.begin_attempt("basalt", 1_000), Err(60_000));
        // Cuando el reloj alcance de nuevo la ventana, se autoriza.
        assert!(cache.begin_attempt("basalt", 160_000).is_ok());
    }

    #[test]
    fn los_intentos_rechazados_no_prolongan_la_ventana() {
        let cache = CatalogCache::default();
        assert!(cache.begin_attempt("basalt", 1_000).is_ok());

        // Rechazo a t=30.000: no registra intento nuevo.
        assert_eq!(cache.begin_attempt("basalt", 30_000), Err(31_000));
        // La ventana sigue contando desde t=1.000 (el rechazo NO la alarga).
        assert_eq!(cache.cooldown_remaining("basalt", 59_000), Some(2_000));
        // Otro rechazo más tarde tampoco la alarga.
        assert_eq!(cache.begin_attempt("basalt", 59_500), Err(1_500));
        // A los 60.000 ms del PRIMER intento ya se autoriza.
        assert!(cache.begin_attempt("basalt", 61_000).is_ok());
    }

    #[tokio::test]
    async fn tras_varios_rechazos_la_segunda_consulta_valida_llega_al_transporte() {
        // Flujo completo del comando IPC: consulta válida → rechazos →
        // segunda consulta válida que SÍ llega al transporte, sin pánicos.
        let definition = basalt_definition_fixture();
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![ok("[]".to_string())]);

        refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("primera consulta exitosa");
        assert_eq!(transport.call_count(), 1);

        // Tres consultas repetidas dentro de la ventana (t=30.000, 59.000,
        // 59.999): todas rechazadas sin consumir red.
        for now in [30_000u64, 59_000, 59_999] {
            let report = refresh_engine(&cache, &transport, &definition, &[], None, now)
                .await
                .expect("el rechazo viaja dentro del informe");
            assert_eq!(
                report.error.as_ref().map(|e| e.code.as_str()),
                Some("cooldown")
            );
        }
        assert_eq!(transport.call_count(), 1, "los rechazos no consumen red");

        // A t=61.000 (60.000 ms tras el primer intento): la segunda consulta
        // válida llega al transporte.
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 61_000)
            .await
            .expect("segunda consulta autorizada");
        assert_eq!(
            transport.call_count(),
            2,
            "la segunda consulta llega al transporte"
        );
        assert_eq!(report.error, None);
    }

    #[test]
    fn un_mutex_envenenado_no_panifica_y_descarta_el_estado_afectado() {
        let cache = CatalogCache::default();
        assert!(cache.begin_attempt("basalt", 1_000).is_ok());
        assert!(cache.snapshot("basalt").is_some());

        poison_cache_mutex(&cache);

        // Las operaciones de la caché NO panican tras el envenenamiento.
        // El estado afectado NO se asume válido: se descarta una única vez
        // (la caché vuelve honestamente a «nunca consultado»).
        assert!(cache.snapshot("basalt").is_none());
        assert_eq!(cache.cooldown_remaining("basalt", 2_000), None);

        // La caché sigue disponible: escrituras y lecturas posteriores
        // funcionan y persisten (el descarte es único, no por bloqueo).
        assert!(cache.begin_attempt("basalt", 2_000).is_ok());
        assert!(cache.snapshot("basalt").is_some());
        assert_eq!(cache.cooldown_remaining("basalt", 30_000), Some(32_000));
        assert_eq!(
            cache.snapshot("basalt").map(|e| e.last_attempt_ms),
            Some(Some(2_000))
        );
    }

    #[test]
    fn dos_envenenamientos_consecutivos_se_recuperan_ambos() {
        // `clear_poison()` deja el Mutex limpio tras cada recuperación: un
        // segundo envenenamiento se recupera de la misma forma, sin marcas
        // auxiliares ni descartes repetidos.
        let cache = CatalogCache::default();

        // ── Primer envenenamiento ──
        assert!(cache.begin_attempt("basalt", 1_000).is_ok());
        poison_cache_mutex(&cache);
        assert!(
            cache.snapshot("basalt").is_none(),
            "estado afectado descartado"
        );
        assert!(cache.begin_attempt("basalt", 2_000).is_ok());
        assert!(cache.snapshot("basalt").is_some());

        // ── Segundo envenenamiento consecutivo ──
        poison_cache_mutex(&cache);
        assert!(
            cache.snapshot("basalt").is_none(),
            "estado afectado descartado otra vez"
        );
        assert_eq!(cache.cooldown_remaining("basalt", 3_500), None);
        assert!(cache.begin_attempt("basalt", 3_500).is_ok());
        assert!(cache.snapshot("basalt").is_some());
        assert_eq!(
            cache.snapshot("basalt").map(|e| e.last_attempt_ms),
            Some(Some(3_500))
        );
        // La caché queda plenamente operativa tras ambos envenenamientos.
        assert_eq!(cache.cooldown_remaining("basalt", 30_000), Some(33_500));
    }

    #[tokio::test]
    async fn tras_un_mutex_envenenado_el_flujo_completo_sigue_disponible() {
        // El flujo que utiliza el comando IPC (cooldown → consulta →
        // informe) sigue operativo tras un envenenamiento: sin pánicos, con
        // resultado controlado (consulta fresh, sin datos antiguos fantasma).
        let definition = basalt_definition_fixture();
        let cache = CatalogCache::default();
        // Estado previo con datos que el envenenamiento debe descartar.
        let transport_prev =
            FixtureTransport::new(vec![ok(serde_json::to_string(&vec![release_fixture(
                471_621_045,
                "v0.7.1",
                false,
                vec![windows_x64_asset("v0.7.1")],
            )])
            .expect("fixture"))]);
        refresh_engine(&cache, &transport_prev, &definition, &[], None, 1_000)
            .await
            .expect("consulta inicial exitosa");
        assert_eq!(cache.snapshot("basalt").map(|e| e.releases.len()), Some(1));

        poison_cache_mutex(&cache);

        // Consulta posterior: el transporte recibe la petición y el informe
        // se construye sin pánico (el estado previo se descartó).
        let transport = FixtureTransport::new(vec![ok("[]".to_string())]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 90_000)
            .await
            .expect("el flujo completo sigue disponible");
        assert_eq!(transport.call_count(), 1);
        assert_eq!(report.error, None);
        assert!(report.fetched_at_ms.is_some());
        assert!(report.releases.is_empty());
    }

    // -----------------------------------------------------------------------
    // Lo consultado se guarda en disco, y la espera no tapa el motivo
    // (decisión 193)
    // -----------------------------------------------------------------------

    /// Un día cualquiera, en milisegundos.
    const DAY: u64 = 1_700_000_000_000;

    fn with_folder(name: &str, test: impl FnOnce(PathBuf)) {
        let folder =
            std::env::temp_dir().join(format!("forjal-catalogo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        test(folder.clone());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Pregunta por Basalt con lo que conteste ese transporte.
    fn ask(cache: &CatalogCache, transport: &FixtureTransport, now: u64) -> CatalogReport {
        tauri::async_runtime::block_on(refresh_engine(
            cache,
            transport,
            &basalt_definition_fixture(),
            &[],
            None,
            now,
        ))
        .expect("los fallos viajan dentro del informe")
    }

    fn code_of(report: &CatalogReport) -> Option<&str> {
        report.error.as_ref().map(|error| error.code.as_str())
    }

    #[test]
    fn lo_consultado_sigue_ahi_al_volver_a_abrir() {
        with_folder("volver", |folder| {
            let online = FixtureTransport::new(vec![ok(full_page(3))]);
            let asked = ask(&CatalogCache::kept_in(folder.clone()), &online, DAY);

            let again = CatalogCache::kept_in(folder);
            let kept = report_from_cache(&again, "basalt", None, DAY + 1_000);
            assert_eq!(kept.releases.len(), 3);
            assert_eq!(kept.releases, asked.releases);
            assert_eq!(kept.fetched_at_ms, Some(DAY));
            assert!(!kept.outdated && !kept.stale && kept.error.is_none());
            // Es lo que leen instalar y la compatibilidad.
            assert_eq!(again.cached_releases("basalt"), asked.releases);
            // Cada motor, el suyo.
            assert_eq!(
                report_from_cache(&again, "strata", None, DAY).fetched_at_ms,
                None
            );
        });
    }

    #[test]
    fn a_las_seis_horas_toca_volver_a_preguntar() {
        let cache = CatalogCache::default();
        let outdated = |now| report_from_cache(&cache, "basalt", None, now).outdated;
        assert!(outdated(DAY), "nunca se ha preguntado");
        ask(
            &cache,
            &FixtureTransport::new(vec![ok("[]".to_string())]),
            DAY,
        );
        let hours = 60 * 60 * 1_000;
        assert!(!outdated(DAY));
        assert!(!outdated(DAY + 6 * hours - 1));
        assert!(outdated(DAY + 6 * hours));
        // Con el reloj atrasado, la fecha queda en el futuro: tampoco vale.
        assert!(outdated(DAY - 1));
    }

    #[test]
    fn si_la_fuente_no_contesta_se_ensena_lo_guardado_y_se_conserva() {
        with_folder("sin-respuesta", |folder| {
            ask(
                &CatalogCache::kept_in(folder.clone()),
                &FixtureTransport::new(vec![ok(full_page(2))]),
                DAY,
            );
            let tomorrow = DAY + 24 * 60 * 60 * 1_000;
            let offline = FixtureTransport::new(vec![Err(CatalogError::Unreachable)]);
            let report = ask(&CatalogCache::kept_in(folder.clone()), &offline, tomorrow);
            assert_eq!(offline.call_count(), 1);
            assert_eq!(code_of(&report), Some("unreachable"));
            assert_eq!(
                (report.releases.len(), report.fetched_at_ms),
                (2, Some(DAY))
            );
            assert!(report.stale && report.outdated);
            // El fallo no borra lo que había.
            let later = CatalogCache::kept_in(folder);
            assert_eq!(later.cached_releases("basalt").len(), 2);
        });
    }

    #[test]
    fn un_archivo_danado_no_cuenta_y_el_siguiente_lo_sustituye() {
        with_folder("danado", |folder| {
            let online = || FixtureTransport::new(vec![ok(full_page(1))]);
            ask(&CatalogCache::kept_in(folder.clone()), &online(), DAY);
            let file = folder.join("basalt.json");
            let good = std::fs::read_to_string(&file).expect("se ha guardado");
            let newer = good.replacen("\"schemaVersion\":1", "\"schemaVersion\":2", 1);
            assert_ne!(newer, good);
            for bad in ["", "{", "[]", newer.as_str()] {
                std::fs::write(&file, bad).expect("se escribe");
                let cache = CatalogCache::kept_in(folder.clone());
                let report = report_from_cache(&cache, "basalt", None, DAY);
                assert!(report.releases.is_empty() && report.outdated, "{bad:.20}");
                assert_eq!(ask(&cache, &online(), DAY + 1).releases.len(), 1);
                let after = CatalogCache::kept_in(folder.clone());
                assert_eq!(after.cached_releases("basalt").len(), 1, "{bad:.20}");
            }
        });
    }

    /// La evidencia y la plataforma las pone ForJalAI, no la fuente: con otra
    /// versión de ForJalAI, o con el archivo tocado, valen las de ahora.
    #[test]
    fn lo_que_deduce_forjal_se_vuelve_a_deducir_al_leerlo() {
        with_folder("deducido", |folder| {
            let online = FixtureTransport::new(vec![ok(full_page(1))]);
            let asked = ask(&CatalogCache::kept_in(folder.clone()), &online, DAY);
            assert_eq!(asked.releases[0].compatibility, CapabilitySupport::Unknown);
            let file = folder.join("basalt.json");
            let text = std::fs::read_to_string(&file).expect("se ha guardado");
            let touched = text
                .replace(
                    "\"compatibility\":\"unknown\"",
                    "\"compatibility\":\"supported\"",
                )
                .replace("\"os\":\"windows\"", "\"os\":\"linux\"");
            assert_ne!(touched, text);
            std::fs::write(&file, touched).expect("se escribe");
            assert_eq!(
                CatalogCache::kept_in(folder).cached_releases("basalt"),
                asked.releases
            );
        });
    }

    #[test]
    fn la_espera_no_tapa_por_que_no_se_pudo_consultar() {
        for (failure, code) in [
            (CatalogError::RateLimited(None), "rateLimited"),
            (CatalogError::HttpStatus(500), "httpStatus"),
            (CatalogError::InvalidResponse, "invalidResponse"),
        ] {
            let cache = CatalogCache::default();
            let transport = FixtureTransport::new(vec![Err(failure)]);
            for now in [1_000, 2_000, 60_999] {
                assert_eq!(code_of(&ask(&cache, &transport, now)), Some(code));
            }
            assert_eq!(transport.call_count(), 1, "esperar no consume red");
            // Leerlo sin preguntar dice lo mismo.
            let read = report_from_cache(&cache, "basalt", None, 3_000);
            assert_eq!(code_of(&read), Some(code));
        }
    }

    /// Quien vuelve a tener conexión quiere probar ya, y no ha gastado consultas.
    #[test]
    fn sin_conexion_se_puede_reintentar_en_el_acto() {
        for failure in [CatalogError::Unreachable, CatalogError::Timeout] {
            let cache = CatalogCache::default();
            let transport = FixtureTransport::new(vec![Err(failure), ok(full_page(1))]);
            assert!(ask(&cache, &transport, 1_000).error.is_some());
            let report = ask(&cache, &transport, 1_500);
            assert_eq!((code_of(&report), report.releases.len()), (None, 1));
        }
    }

    #[test]
    fn con_las_consultas_gastadas_no_se_pregunta_hasta_la_hora_que_dice_github() {
        const MINUTE: u64 = 60_000;
        let until = DAY + 13 * MINUTE;
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![
            Err(CatalogError::RateLimited(Some(until))),
            ok(full_page(1)),
        ]);
        for now in [DAY, DAY + 2 * MINUTE, until - 1] {
            let report = ask(&cache, &transport, now);
            assert_eq!(code_of(&report), Some("rateLimited"));
            assert_eq!(
                report.error.expect("dice por qué").message,
                UiText::new("catalog.error.limitedUntil").int("untilMs", until)
            );
        }
        assert_eq!(transport.call_count(), 1);
        assert_eq!(ask(&cache, &transport, until).releases.len(), 1);

        // GitHub renueva el cupo cada hora: con el reloj de este equipo mal
        // puesto no se espera más que eso, ni menos de lo normal.
        for (until, next) in [(DAY + 10_000 * MINUTE, 60 * MINUTE), (DAY - MINUTE, MINUTE)] {
            let cache = CatalogCache::default();
            let limited =
                || FixtureTransport::new(vec![Err(CatalogError::RateLimited(Some(until)))]);
            ask(&cache, &limited(), DAY);
            let early = limited();
            ask(&cache, &early, DAY + next - 1);
            assert_eq!(early.call_count(), 0);
            let due = limited();
            ask(&cache, &due, DAY + next);
            assert_eq!(due.call_count(), 1);
        }
    }

    #[test]
    fn repetir_lo_recien_consultado_no_lo_llama_antiguo() {
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![ok(full_page(1))]);
        ask(&cache, &transport, 1_000);
        let report = ask(&cache, &transport, 5_000);
        assert_eq!(code_of(&report), Some("cooldown"));
        assert!(!report.stale && !report.outdated);
        assert_eq!(report.releases.len(), 1);
        // Y no es un fallo que recordar.
        assert_eq!(report_from_cache(&cache, "basalt", None, 5_000).error, None);
    }

    #[test]
    fn la_hora_en_que_github_vuelve_a_contestar_sale_de_sus_cabeceras() {
        let headers = |pairs: &[(&'static str, &'static str)]| {
            pairs
                .iter()
                .map(|(name, value)| {
                    (
                        reqwest::header::HeaderName::from_static(name),
                        reqwest::header::HeaderValue::from_static(value),
                    )
                })
                .collect::<reqwest::header::HeaderMap>()
        };
        let spent = [
            ("x-ratelimit-remaining", "0"),
            ("x-ratelimit-reset", "1700000780"),
        ];
        assert_eq!(limit_ends(&headers(&spent), DAY), Some(1_700_000_780_000));
        // Quedan consultas: lo que falla es otra cosa, y no se sabe cuándo.
        let left = [
            ("x-ratelimit-remaining", "12"),
            ("x-ratelimit-reset", "1700000780"),
        ];
        assert_eq!(limit_ends(&headers(&left), DAY), None);
        assert_eq!(limit_ends(&headers(&[]), DAY), None);
        assert_eq!(
            limit_ends(&headers(&[("retry-after", "30")]), DAY),
            Some(DAY + 30_000)
        );
        for odd in ["", "luego", "-5", "99999999999999999999999"] {
            let map = headers(&[("retry-after", odd), spent[0]]);
            assert_eq!(limit_ends(&map, DAY), None, "{odd}");
        }
    }

    #[test]
    fn una_fecha_con_anio_absurdo_no_desborda_la_aritmetica_temporal() {
        // Metadato externo no confiable: un año enorme no debe panificar la
        // conversión a epoch (se declara no analizable).
        assert_eq!(
            parse_rfc3339_ms("99999999999999999999-01-01T00:00:00Z"),
            None
        );
        assert_eq!(parse_rfc3339_ms("100000-01-01T00:00:00Z"), None);
        // Dentro del techo: se analiza correctamente.
        assert!(parse_rfc3339_ms("99999-01-01T00:00:00Z").is_some());
        assert_eq!(parse_rfc3339_ms("2026-12-06T23:45:26Z").is_some(), true);
    }

    // -----------------------------------------------------------------------
    // Errores de conexión, caché y datos obsoletos
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn un_fallo_de_conexion_conserva_los_datos_anteriores_como_antiguos() {
        let definition = basalt_definition_fixture();
        let cache = CatalogCache::default();

        // Consulta inicial exitosa.
        let transport =
            FixtureTransport::new(vec![ok(serde_json::to_string(&vec![release_fixture(
                471_621_045,
                "v0.7.1",
                false,
                vec![windows_x64_asset("v0.7.1")],
            )])
            .expect("fixture"))]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("consulta exitosa");
        assert_eq!(report.releases.len(), 1);
        assert!(!report.stale);
        let fetched_at = report.fetched_at_ms.expect("consulta exitosa");

        // Actualización fallida (sin conexión) fuera del intervalo: los datos
        // se conservan, se etiquetan como antiguos y el error se declara.
        let transport = FixtureTransport::new(vec![Err(CatalogError::Unreachable)]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 90_000)
            .await
            .expect("el fallo viaja dentro del informe");
        assert!(
            report.stale,
            "los datos antiguos se identifican explícitamente"
        );
        assert_eq!(
            report.fetched_at_ms,
            Some(fetched_at),
            "la fecha de consulta no se toca"
        );
        assert_eq!(
            report.releases.len(),
            1,
            "los resultados anteriores se conservan"
        );
        assert_eq!(report.releases[0].tag, "v0.7.1");
        assert_eq!(
            report.error.as_ref().map(|e| e.code.as_str()),
            Some("unreachable")
        );

        // Sin datos previos, un fallo no es «antiguo»: simplemente no hay nada.
        let empty_cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![Err(CatalogError::Timeout)]);
        let report = refresh_engine(&empty_cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("el fallo viaja dentro del informe");
        assert!(!report.stale);
        assert!(report.releases.is_empty());
        assert_eq!(
            report.error.as_ref().map(|e| e.code.as_str()),
            Some("timeout")
        );
    }

    // -----------------------------------------------------------------------
    // Rechazo de fuentes no autorizadas
    // -----------------------------------------------------------------------

    #[test]
    fn la_politica_de_destinos_rechaza_todo_lo_que_no_sea_la_github_api() {
        // Política del transporte: solo HTTPS contra api.github.com bajo /repos/.
        assert!(
            GithubReleasesTransport::policy_block(
                "https://api.github.com/repos/jesdga95/basalt/releases?per_page=20&page=1"
            )
            .is_none()
        );
        // Esquema no HTTPS.
        assert!(GithubReleasesTransport::policy_block("http://api.github.com/repos/x/y").is_some());
        // Host ajeno a la API autorizada.
        assert!(GithubReleasesTransport::policy_block("https://evil.example/repos/x/y").is_some());
        assert!(
            GithubReleasesTransport::policy_block("https://api.github.com.evil.example/repos/x/y")
                .is_some()
        );
        // Ruta fuera de consultas de repositorio.
        assert!(GithubReleasesTransport::policy_block("https://api.github.com/user").is_some());
        // URLs arbitrarias proporcionadas por cualquier otra parte: rechazadas.
        assert!(GithubReleasesTransport::policy_block("file:///C:/windows").is_some());
    }

    #[test]
    fn una_fuente_con_segmentos_invalidos_no_construye_url() {
        let good = EngineSource::GitHubReleases {
            owner: "jesdga95".to_string(),
            repo: "basalt".to_string(),
            build_pointer: None,
        };
        // Segmentos que permitirían inyectar rutas o credenciales: rechazados.
        for bad in ["a/b", "a\\b", "", "a b", "a#b", "a?b", "a:b", "árbol"] {
            let source = EngineSource::GitHubReleases {
                owner: bad.to_string(),
                repo: "basalt".to_string(),
                build_pointer: None,
            };
            assert!(
                GithubReleasesTransport::releases_url(&source, 1, 20).is_err(),
                "el segmento «{bad}» debe rechazarse"
            );
            for (one, other) in [(bad, "v1.0.0"), ("b1", bad)] {
                assert!(
                    GithubReleasesTransport::compare_url(&good, one, other).is_err(),
                    "la etiqueta «{bad}» debe rechazarse"
                );
            }
        }
        let url = GithubReleasesTransport::releases_url(&good, 2, 20).expect("fuente válida");
        assert_eq!(
            url,
            "https://api.github.com/repos/jesdga95/basalt/releases?per_page=20&page=2"
        );
    }

    #[tokio::test]
    async fn una_fuente_no_autorizada_se_declara_sin_tocar_red() {
        // Una fuente con segmentos inválidos produce `sourceRejected` dentro
        // del informe (las URLs solo las construye Rust desde la fuente
        // tipada; el frontend nunca aporta URLs).
        let definition = EngineDefinition {
            source: Some(EngineSource::GitHubReleases {
                owner: "mal/formado".to_string(),
                repo: "basalt".to_string(),
                build_pointer: None,
            }),
            ..basalt_definition_fixture()
        };
        let cache = CatalogCache::default();
        let transport = FixtureTransport::new(vec![ok("[]".to_string())]);
        let report = refresh_engine(&cache, &transport, &definition, &[], None, 1_000)
            .await
            .expect("el rechazo viaja dentro del informe");
        assert_eq!(
            report.error.as_ref().map(|e| e.code.as_str()),
            Some("sourceRejected")
        );
        assert_eq!(
            transport.call_count(),
            0,
            "ninguna petición con fuente inválida"
        );
    }

    // -----------------------------------------------------------------------
    // Comparación con instalaciones locales (posibles actualizaciones)
    // -----------------------------------------------------------------------

    fn releases_fixture() -> Vec<CatalogRelease> {
        let definition = basalt_definition_fixture();
        let pages = vec![serde_json::json!([
            release_fixture(
                470_727_187,
                "v0.7.0",
                false,
                vec![windows_x64_asset("v0.7.0")]
            ),
            release_fixture(
                471_621_045,
                "v0.7.1",
                false,
                vec![windows_x64_asset("v0.7.1")]
            ),
            // Preliminar más nueva: NUNCA cuenta como actualización.
            release_fixture(471_621_999, "v0.8.0-rc1", true, vec![]),
        ])];
        extract_releases(&pages, PER_PAGE as usize, &definition).releases
    }

    #[test]
    fn los_candidatos_de_actualizacion_solo_afirman_lo_comparable() {
        let definition = basalt_definition_fixture();
        let releases = releases_fixture();
        let installations = vec![
            // Candidata 0.6.2: hay estables más recientes (0.7.1).
            installation_fixture("inst-vieja", Some("0.6.2"), VersionBasis::Inferred),
            // Candidata a la última estable: sin actualización pendiente.
            installation_fixture("inst-al-dia", Some("0.7.1"), VersionBasis::Inferred),
            // Candidata más nueva que todo lo publicado: nada que ofrecer.
            installation_fixture("inst-nueva", Some("0.9.0"), VersionBasis::Inferred),
            // Sin versión candidata: no se afirma actualización ninguna.
            installation_fixture("inst-sin-version", None, VersionBasis::Unknown),
            // Versión instalada irreconocible: no se puede comparar.
            installation_fixture("inst-rara", Some("basalt-dev"), VersionBasis::Inferred),
        ];
        let candidates = update_candidates(&definition, &releases, &installations);
        assert_eq!(candidates.len(), 5);

        let vieja = &candidates[0];
        assert!(vieja.newer_stable_available);
        assert_eq!(vieja.latest_stable_version.as_deref(), Some("0.7.1"));
        assert!(vieja.windows_x64_package_available);
        // Versión publicada no verificada: compatibilidad desconocida.
        assert_eq!(vieja.latest_compatibility, CapabilitySupport::Unknown);
        // La versión instalada se declara SIEMPRE como lo que es.
        assert_eq!(vieja.installed_version_basis, VersionBasis::Inferred);
        assert!(vieja.installed_version_recognized);

        assert!(
            !candidates[1].newer_stable_available,
            "al día según el catálogo"
        );
        assert!(
            !candidates[2].newer_stable_available,
            "más nueva que lo publicado"
        );
        assert!(
            !candidates[3].newer_stable_available,
            "sin versión: nada que afirmar"
        );
        assert!(!candidates[3].installed_version_recognized);
        assert!(
            !candidates[4].newer_stable_available,
            "irreconocible: no se compara"
        );
        assert!(!candidates[4].installed_version_recognized);
    }

    #[test]
    fn la_compatibilidad_de_la_ultima_estable_exige_evidencia() {
        let definition = basalt_definition_fixture();
        // Catálogo solo con 0.7.0 (versión verificada de la definición).
        let pages = vec![serde_json::json!([release_fixture(
            470_727_187,
            "v0.7.0",
            false,
            vec![windows_x64_asset("v0.7.0")]
        ),])];
        let releases = extract_releases(&pages, PER_PAGE as usize, &definition).releases;
        let installations = vec![installation_fixture(
            "inst",
            Some("0.6.2"),
            VersionBasis::Inferred,
        )];
        let candidates = update_candidates(&definition, &releases, &installations);
        assert_eq!(
            candidates[0].latest_compatibility,
            CapabilitySupport::Supported,
            "0.7.0 tiene evidencia verificada en la definición"
        );
        // Sin releases estables: nada que afirmar.
        let candidates = update_candidates(&definition, &[], &installations);
        assert_eq!(candidates[0].latest_stable_version, None);
        assert!(!candidates[0].newer_stable_available);
        assert_eq!(
            candidates[0].latest_compatibility,
            CapabilitySupport::Unknown
        );
    }

    // -----------------------------------------------------------------------
    // Integración IPC: resolución de motor y contrato de serialización
    // -----------------------------------------------------------------------

    #[test]
    fn solo_los_motores_con_fuente_verificada_se_consultan() {
        // Basalt: fuente oficial verificada.
        let definition = resolve_catalog_engine("basalt").expect("Basalt tiene fuente");
        assert!(definition.source.is_some());
        // Strata (T1.7A): segundo motor funcional CON fuente oficial
        // verificada (Niko1221/Strata, comprobada de solo lectura contra la
        // GitHub API y la documentación del propio motor el 2026-12-12).
        let strata = resolve_catalog_engine("strata").expect("Strata tiene fuente (T1.7A)");
        assert_eq!(
            strata.source,
            Some(EngineSource::GitHubReleases {
                owner: "Niko1221".to_string(),
                repo: "Strata".to_string(),
                build_pointer: None,
            })
        );
        // llama.cpp (T7, 2b): fuente oficial comprobada el 2026-12-22.
        assert!(resolve_catalog_engine("llama-cpp").is_ok());
        // Motor desconocido e identificador inválido: rechazo explícito.
        assert!(resolve_catalog_engine("no-existe").is_err());
        assert!(resolve_catalog_engine("id/invalido").is_err());
    }

    #[tokio::test]
    async fn el_informe_serializa_en_camelcase_estable() {
        // Fija la forma que consume el frontend (`src/lib/engineCatalog.ts`).
        let definition = basalt_definition_fixture();
        let cache = CatalogCache::default();
        let installations = vec![installation_fixture(
            "inst",
            Some("0.6.2"),
            VersionBasis::Inferred,
        )];
        let transport =
            FixtureTransport::new(vec![ok(serde_json::to_string(&vec![release_fixture(
                471_621_045,
                "v0.7.1",
                false,
                vec![windows_x64_asset("v0.7.1")],
            )])
            .expect("fixture"))]);
        let report = refresh_engine(
            &cache,
            &transport,
            &definition,
            &installations,
            Some(CatalogLocalScan {
                scanned_at_ms: 1_700_000_000_000,
                installation_count: 1,
                warnings: vec![],
            }),
            1_000,
        )
        .await
        .expect("consulta exitosa");
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["engineId"], serde_json::json!("basalt"));
        assert!(json["fetchedAtMs"].is_number());
        assert_eq!(json["stale"], serde_json::json!(false));
        assert_eq!(json["error"], serde_json::json!(null));
        let release = &json["releases"][0];
        assert_eq!(release["tag"], serde_json::json!("v0.7.1"));
        assert_eq!(release["version"], serde_json::json!("0.7.1"));
        assert_eq!(release["channel"], serde_json::json!("stable"));
        assert_eq!(release["compatibility"], serde_json::json!("unknown"));
        let asset = &release["assets"][0];
        assert_eq!(asset["sizeBytes"], serde_json::json!(113_947_537));
        assert_eq!(
            asset["platform"],
            serde_json::json!({ "os": "windows", "arch": "x64" })
        );
        let update = &json["updates"][0];
        assert_eq!(update["newerStableAvailable"], serde_json::json!(true));
        assert_eq!(update["latestStableVersion"], serde_json::json!("0.7.1"));
        assert_eq!(
            update["installedVersionBasis"],
            serde_json::json!("inferred")
        );
        assert_eq!(json["localScan"]["installationCount"], serde_json::json!(1));
    }

    // ── Golden del contrato IPC (T3b, 4b-3/4b-4) ──────────────────────

    /// Los informes REALES de `engine_catalog_get`/`engine_catalog_refresh`:
    /// nunca consultado, consulta con éxito, fallo de red que conserva lo
    /// anterior como antiguo e intento rechazado por el intervalo mínimo.
    #[tokio::test]
    async fn engine_catalog_get_deja_un_golden_para_el_contrato_ipc() {
        let definition = basalt_definition_fixture();
        let cache = CatalogCache::default();
        let never = report_from_cache(&cache, definition.id.as_str(), None, 1_700_000_000_000);

        let installations = [
            installation_fixture("con-version", Some("0.6.2"), VersionBasis::Inferred),
            installation_fixture("sin-version", None, VersionBasis::Unknown),
        ];
        let local_scan = CatalogLocalScan {
            scanned_at_ms: 1_700_000_000_000,
            installation_count: installations.len(),
            warnings: vec![DiscoveryWarning {
                source: DiscoverySource::Profile,
                path: Some("C:\\ficticio\\programa.exe".to_string()),
                code: "exeNameNotRecognized".to_string(),
                message: UiText::new("discovery.warning.profileNotAnEngine")
                    .text("path", "C:\\ficticio\\programa.exe"),
            }],
        };
        let page = vec![
            release_fixture(471_621_999, "v0.8.0-rc1", true, vec![]),
            release_fixture(
                471_621_045,
                "v0.7.1",
                false,
                vec![
                    windows_x64_asset("v0.7.1"),
                    asset_fixture(853_100_001, "notas.txt", 2_048, None),
                    serde_json::json!({ "name": "sin-identificador.zip" }),
                ],
            ),
            serde_json::json!({ "tag_name": "v0.0.0" }),
        ];
        let online =
            FixtureTransport::new(vec![ok(serde_json::to_string(&page).expect("fixture"))]);
        let fetched = refresh_engine(
            &cache,
            &online,
            &definition,
            &installations,
            Some(local_scan),
            1_700_000_000_000,
        )
        .await
        .expect("consulta exitosa");
        assert_eq!((fetched.skipped_releases, fetched.skipped_assets), (1, 1));

        let offline = FixtureTransport::new(vec![Err(CatalogError::Unreachable)]);
        let later = 1_700_000_000_000 + MIN_QUERY_INTERVAL_MS;
        let repeated = refresh_engine(
            &cache,
            &offline,
            &definition,
            &installations,
            None,
            1_700_000_001_000,
        )
        .await
        .expect("la espera viaja dentro del informe");
        let failed = refresh_engine(&cache, &offline, &definition, &installations, None, later)
            .await
            .expect("el fallo viaja dentro del informe");
        assert!(failed.stale && !repeated.stale);
        let reports = [never, fetched, failed, repeated];
        crate::engines::golden::assert_golden("engine_catalog_get", &reports);
    }

    /// Cada fallo del catálogo tal como viaja en `error`.
    #[test]
    fn los_errores_del_catalogo_dejan_un_golden_para_el_contrato_ipc() {
        let rejected = GithubReleasesTransport::policy_block("http://ejemplo.test/repos/a/b")
            .expect("un destino sin HTTPS se rechaza");
        let errors: Vec<CatalogErrorInfo> = [
            CatalogError::Unreachable,
            CatalogError::Timeout,
            CatalogError::HttpStatus(503),
            CatalogError::RateLimited(None),
            CatalogError::RateLimited(Some(1_700_000_000_000)),
            CatalogError::TooLarge,
            CatalogError::Redirect,
            CatalogError::InvalidResponse,
            CatalogError::SourceRejected(rejected),
            CatalogError::Cooldown(12_300),
            CatalogError::Other,
        ]
        .iter()
        .map(CatalogError::info)
        .collect();
        crate::engines::golden::assert_golden("engine_catalog_errors", &errors);
    }
}
