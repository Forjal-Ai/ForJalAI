//! Transporte de descarga de paquetes de motor (T1.5A).
//!
//! # Qué es
//!
//! El transporte por el que el instalador ([`super::install`]) descarga el
//! paquete oficial recomendado para este equipo. Es un transporte de DESCARGA
//! separado de los otros dos clientes HTTP del backend (mismo patrón que
//! T1.3):
//!
//! - [`super::http`]: cliente restringido a `http://127.0.0.1` (loopback, sin
//!   TLS: la API local del motor).
//! - [`super::catalog::GithubReleasesTransport`]: HTTPS contra `api.github.com`
//!   (catálogo: páginas JSON de releases, ≤ 2 MiB por respuesta).
//! - este módulo: HTTPS contra `github.com` (descarga del paquete binario,
//!   acotada por el tamaño publicado o por un tope fijo), con verificación
//!   SHA-256 en streaming contra el digest del catálogo. Y contra el servidor de
//!   AMD, solo para las bibliotecas que el manifiesto fija una a una (T11,
//!   [`library_block`]).
//!
//! Ninguno comparte estado con los otros: políticas, tiempos y límites
//! propios. El cliente de inferencia no gana TLS ni acceso a Internet.
//!
//! # Frontera inyectable (mismo patrón que T1.3)
//!
//! [`AssetDownloadTransport`] es el límite de red: la implementación de
//! producción es [`GithubAssetDownloadTransport`] (HTTPS contra GitHub); las
//! pruebas usan dobles con fixtures. El doble reutiliza el MISMO sumidero de
//! chunks ([`ChunkSink`: escritura + hash + tope + comparación] que el
//! transporte real), de modo que la tubería de verificación se prueba de
//! verdad. NINGUNA prueba automatizada depende de la disponibilidad de
//! GitHub.
//!
//! # URL de partida: `browser_download_url` validada (decisión T1.5A)
//!
//! La URL la construye Rust desde la fuente tipada
//! (`https://github.com/<owner>/<repo>/releases/download/<tag>/<nombre>`,
//! [`GithubAssetDownloadTransport::download_url`]) y el instalador la
//! contrasta EXACTAMENTE contra la `browser_download_url` publicada en el
//! catálogo conservado: si no coincide, no se descarga nada
//! (`sourceRejected`). Se elige esta vía frente al endpoint de la API del
//! asset (`api.github.com/.../releases/assets/<id>` con
//! `Accept: application/octet-stream`) por:
//!
//! 1. **Es la URL de descarga publicada** por la propia fuente para el asset
//!    (la que usa la web de GitHub); el endpoint de la API puede responder
//!    200 (stream directo) O 302 (documentación oficial de GitHub: «API
//!    clients should handle both a 200 or 302 response»), un comportamiento
//!    menos predecible.
//! 2. **No consume el límite de peticiones de la API** (60/h sin
//!    autenticación): las descargas pasan por el endpoint de releases de
//!    `github.com`, no por la API.
//! 3. La superficie de redirescción es IDÉNTICA en ambas vías (el asset
//!    redirige al mismo CDN firmado), así que no se gana nada eligiendo la
//!    API y se pierde el punto 2.
//!
//! La integridad no depende de la URL: depende del SHA-256 contrastado contra
//! el digest del catálogo (misma fuente HTTPS de confianza). La URL validada
//! contra la forma esperada es defensa en profundidad: un catálogo
//! manipulado no puede dirigir la descarga a otro destino.
//!
//! # Seguridad (reglas de esta capa)
//!
//! - **HTTPS y destinos autorizados**: esquema `https`, host exactamente
//!   [`DOWNLOAD_HOST`] en la URL de partida; el transporte rechaza cualquier
//!   otra forma (`sourceRejected`) sin tocar la red.
//! - **Redirecciones acotadas y validadas**: política `none` + manejo
//!   explícito de 3xx. Cada `Location` se valida (https + host exactamente
//!   en [`REDIRECT_HOSTS`]) antes de seguirse; más de [`MAX_REDIRECTS`]
//!   saltos o un destino fuera de la lista se rechazan (`redirect`,
//!   `redirectRejected`).
//! - **Sin credenciales** (repositorios públicos), sin proxy del sistema,
//!   única cabecera propia un User-Agent genérico: no viajan perfiles,
//!   hardware ni rutas locales.
//! - **Tope de tamaño doble**: `Content-Length` declarado + lectura en
//!   chunks; el total nunca supera [`AssetDownloadRequest::max_bytes`] (el
//!   instalador fija `min(tamaño publicado por la fuente, tope absoluto
//!   [`MAX_ABSOLUTE_DOWNLOAD_BYTES`])). Superarlo es `sizeExceeded`: lo
//!   recibido NUNCA puede superar el tamaño publicado.
//! - **Verificación SHA-256 en streaming**: cada chunk se alimenta al hash
//!   mientras se escribe; el paquete NUNCA se carga en memoria. Al terminar,
//!   el digest calculado se contrasta con el esperado: si no coincide,
//!   `digestMismatch` (el instalador borra todo lo descargado).
//! - **Cancelación colaborativa** (T1.5A, corrección): el bucle de chunks
//!   consulta el token [`AssetDownloadRequest::cancel`] ENTRE chunk y chunk;
//!   activarlo aborta con `cancelled` (el instalador borra la preparación).
//!   Límite declarado: la cancelación no interrumpe una lectura en espera
//!   (el stall ya lo acota [`READ_TIMEOUT`]).
//! - **Progreso opcional** (T1.5A, corrección): [`AssetDownloadRequest::progress`]
//!   recibe los bytes recibidos después de escribir cada chunk (el instalador
//!   los limita a ≤4 actualizaciones/s antes de mostrarlos). Sin observador
//!   (`None`) la descarga no reporta nada.
//! - **Nunca se ejecuta nada**: este módulo descarga y verifica bytes; la
//!   extracción segura y el registro son del instalador.
//!
//! # Límites (acotamiento deliberado)
//!
//! - Conexión [`CONNECT_TIMEOUT`]; silencio por lectura [`READ_TIMEOUT`]
//!   (un chunk que no llega en ese plazo corta la descarga). NO hay tope de
//!   tiempo total: la duración legítima depende del tamaño del paquete y de
//!   la conexión del usuario; el volumen queda acotado por `max_bytes` y el
//!   stall por [`READ_TIMEOUT`].
//! - [`MAX_ABSOLUTE_DOWNLOAD_BYTES`]: tope ABSOLUTO (2 GiB) como red de
//!   seguridad. La regla real es «lo recibido nunca supera el tamaño
//!   PUBLICADO» (el instalador usa `min(publicado, tope absoluto)`); la fuente
//!   debe publicar tamaño (sin él, no se instala). Cotas provisionales
//!   declaradas (el paquete Windows x64 de referencia ocupa ~76 MiB
//!   comprimidos, verificado 2026-12-10): revisables con datos reales.
//! - Un solo salto de redirección por descarga.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::adapter::BoxFuture;
use super::registry::{EngineSource, is_github_segment};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Límites del transporte (constantes documentadas y aplicadas)
// ---------------------------------------------------------------------------

/// Host oficial de descarga de releases: único destino HTTPS autorizado en la
/// URL de partida.
pub const DOWNLOAD_HOST: &str = "github.com";
/// Servidor oficial de AMD con las bibliotecas de ROCm (T11). Contesta él mismo, sin
/// redirigir (comprobado el 2026-12-26).
pub const LIBRARY_HOST: &str = "stable.repo.amd.com";
/// Hosts autorizados como destino de redirección: el CDN firmado de GitHub al
/// que apunta HOY la descarga de un asset de release (`browser_download_url`).
///
/// **VERIFICADO contra la fuente real, no supuesto** (2026-12-10, máquina de
/// referencia): una petición SOLO de cabeceras
/// (`curl.exe -sI https://github.com/jesdga95/basalt/releases/download/v0.7.2/basalt-v0.7.2-windows-x64.zip`)
/// responde `302` con `Location: https://release-assets.githubusercontent.com/…`
/// (URL firmada de Azure Blob), y ese destino responde `200 OK` con el asset
/// (`Content-Type: application/octet-stream`) SIN más saltos. La cadena real es
/// por tanto `github.com` → `release-assets.githubusercontent.com` (UN salto,
/// final). Lista deliberadamente mínima y ajustada a lo observado: cualquier
/// otro destino se rechaza (`redirectRejected`). Si la fuente cambiara de CDN,
/// la descarga falla con error declarado (nunca se sigue un destino no
/// autorizado). Ver decisión 67 de `docs/ARCHITECTURE.md`.
pub const REDIRECT_HOSTS: [&str; 1] = ["release-assets.githubusercontent.com"];
/// Saltos de redirección admitidos por descarga: la cadena observada tiene UN
/// salto (github.com → CDN firmado, que responde el asset). Se admite
/// exactamente esa cadena y nada más.
pub const MAX_REDIRECTS: usize = 1;
/// Tiempo máximo para establecer la conexión HTTPS.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Silencio máximo por lectura (un chunk): más allá, la descarga se corta.
pub const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// Tope ABSOLUTO de descarga (2 GiB): red de seguridad contra un paquete
/// anómalo. La regla real es «lo recibido nunca puede superar el tamaño
/// PUBLICADO por la fuente» (el instalador usa `min(tamaño publicado, este
/// tope)`); superar el límite aborta con `sizeExceeded`. La fuente DEBE
/// publicar tamaño: sin tamaño publicado no se instala (igual que sin
/// digest) —ya no existe la vía «tope fijo sin tamaño publicado»—.
pub const MAX_ABSOLUTE_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Longitud máxima admitida de los segmentos de URL (tag y nombre de asset).
pub const MAX_URL_SEGMENT_LEN: usize = 255;
/// User-Agent genérico de la aplicación (única cabecera propia; no revela
/// perfiles, hardware ni rutas).
pub const USER_AGENT: &str = "ForJalAI";

// ---------------------------------------------------------------------------
// Errores de la descarga
// ---------------------------------------------------------------------------

/// Error de la descarga del paquete, con código estable y mensaje legible en
/// español. Lo traduce el instalador a su propio error IPC (`InstallCommandError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// Sin conexión alcanzable con la fuente oficial (DNS, red caída…).
    Unreachable,
    /// La conexión o una lectura superó el tiempo máximo.
    Timeout,
    /// La fuente respondió con un código HTTP de error.
    HttpStatus(u16),
    /// Límite de peticiones alcanzado (403/429).
    RateLimited,
    /// Redirección inesperada o fuera del límite de saltos.
    Redirect,
    /// El destino de una redirección no está autorizado (política de hosts).
    RedirectRejected(UiText),
    /// Lo recibido supera el tamaño máximo permitido (el tamaño publicado por
    /// la fuente, o el tope absoluto [`MAX_ABSOLUTE_DOWNLOAD_BYTES`]).
    TooLarge,
    /// La descarga fue cancelada por el usuario: el token de cancelación
    /// ([`AssetDownloadRequest::cancel`]) se activó entre chunks. El
    /// instalador borra la preparación completa.
    Cancelled,
    /// La URL no es un destino autorizado (política de URLs): rechazo
    /// interno; en producción es inalcanzable (las URLs las construye Rust).
    SourceRejected(UiText),
    /// El SHA-256 del paquete descargado NO coincide con el digest publicado
    /// por la fuente oficial. El paquete se descarta por completo.
    DigestMismatch { expected: String, computed: String },
    /// Fallo de E/S local al escribir el paquete descargado.
    Io(UiText),
    /// Cualquier otro fallo no clasificable.
    Other,
}

impl DownloadError {
    /// Código estable (camelCase) para que la interfaz diferencie el fallo.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Timeout => "timeout",
            Self::HttpStatus(_) => "httpStatus",
            Self::RateLimited => "rateLimited",
            Self::Redirect => "redirect",
            Self::RedirectRejected(_) => "redirectRejected",
            Self::TooLarge => "sizeExceeded",
            Self::Cancelled => "cancelled",
            Self::SourceRejected(_) => "sourceRejected",
            Self::DigestMismatch { .. } => "digestMismatch",
            Self::Io(_) => "io",
            Self::Other => "other",
        }
    }
}

impl DownloadError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::Unreachable => UiText::new("download.error.unreachable"),
            Self::Timeout => UiText::new("download.error.timeout"),
            Self::HttpStatus(code) => UiText::new("download.error.httpStatus").int("code", *code),
            Self::RateLimited => UiText::new("download.error.rateLimited"),
            Self::Redirect => UiText::new("download.error.redirect"),
            Self::RedirectRejected(reason) => {
                UiText::new("download.error.redirectRejected").ui("reason", reason.clone())
            }
            Self::TooLarge => UiText::new("download.error.tooLarge"),
            Self::Cancelled => UiText::new("download.error.cancelled"),
            Self::SourceRejected(reason) => {
                UiText::new("download.error.sourceRejected").ui("reason", reason.clone())
            }
            Self::DigestMismatch { expected, computed } => {
                UiText::new("download.error.digestMismatch")
                    .text("expected", expected.to_string())
                    .text("computed", computed.to_string())
            }
            Self::Io(reason) => UiText::new("download.error.io").ui("reason", reason.clone()),
            Self::Other => UiText::new("download.error.other"),
        }
    }
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for DownloadError {}

/// Traduce un error de `reqwest` a un [`DownloadError`] clasificable.
pub(crate) fn map_remote_error(error: reqwest::Error) -> DownloadError {
    if error.is_timeout() {
        DownloadError::Timeout
    } else if error.is_connect() {
        DownloadError::Unreachable
    } else if error.is_redirect() {
        DownloadError::Redirect
    } else {
        DownloadError::Other
    }
}

fn io_error(error: std::io::Error) -> DownloadError {
    DownloadError::Io(UiText::literal(error.to_string()))
}

// ---------------------------------------------------------------------------
// Digest: formato y representación
// ---------------------------------------------------------------------------

/// Formatea bytes como hexadecimal en minúsculas (sin dependencias extra).
pub(crate) fn to_hex(bytes: &[u8]) -> String {
    const HEX: [u8; 16] = *b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Parsea un digest publicado por la fuente en su forma canónica
/// `sha256:<64 hex>` → bytes. Formato ESTRICTO: cualquier otra forma
/// (otro algoritmo, hex incompleto o sobrante, caracteres no hex) es
/// `None`: el instalador no instala sin digest verificable (no existe
/// «instalar sin verificar»). El hex es case-insensitive (se normaliza).
pub fn parse_digest(raw: &str) -> Option<[u8; 32]> {
    let hex = raw.strip_prefix("sha256:")?;
    if hex.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (index, pair) in hex.as_bytes().chunks(2).enumerate() {
        let high = hex_digit(pair[0])?;
        let low = hex_digit(pair[1])?;
        bytes[index] = (high << 4) | low;
    }
    Some(bytes)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Sumidero de chunks: escritura + hash + tope (compartido por ambos transportes)
// ---------------------------------------------------------------------------

/// Sumidero de la descarga en streaming: escribe cada chunk en el archivo
/// destino, lo alimenta al hash SHA-256 y aplica el tope de tamaño. Lo
/// usan el transporte real (loop asíncrono sobre `reqwest`) y el doble de
/// pruebas (loop síncrono sobre fixtures), de modo que la tubería de
/// verificación es UNA sola implementación.
///
/// T1.5A (corrección): opcionalmente consulta un token de cancelación antes
/// de cada chunk (`cancelled`) y notifica un [`ProgressObserver`] después de
/// cada chunk escrito (bytes recibidos). Sin observador/token el
/// comportamiento es el de siempre.
pub(crate) struct ChunkSink<'o> {
    file: File,
    hasher: Sha256,
    written: u64,
    max_bytes: u64,
    progress: Option<&'o dyn ProgressObserver>,
    cancel: Option<&'o std::sync::atomic::AtomicBool>,
}

impl<'o> ChunkSink<'o> {
    /// Sumidero con progreso y cancelación opcionales (T1.5A, corrección):
    /// `write_chunk` consulta el token ANTES de cada chunk y notifica el
    /// observador DESPUÉS de escribirlo. Sin observador/token (`None`) el
    /// comportamiento es el de siempre (escritura + hash + tope).
    pub(crate) fn with_progress(
        dest: &Path,
        max_bytes: u64,
        progress: Option<&'o dyn ProgressObserver>,
        cancel: Option<&'o std::sync::atomic::AtomicBool>,
    ) -> Result<Self, DownloadError> {
        let file = File::create(dest).map_err(io_error)?;
        Ok(Self {
            file,
            hasher: Sha256::new(),
            written: 0,
            max_bytes,
            progress,
            cancel,
        })
    }

    /// Sumidero que CONTINÚA una descarga (T2, descarga reanudable de
    /// modelos): `file` ya está abierto al final de lo descargado, `hasher`
    /// ya fue alimentado con esos `written` bytes (releídos del disco) y el
    /// tope cuenta desde el inicio del archivo. Misma tubería que
    /// [`Self::with_progress`] (cancelación, tope, escritura + hash,
    /// progreso).
    pub(crate) fn resuming(
        file: File,
        hasher: Sha256,
        written: u64,
        max_bytes: u64,
        progress: Option<&'o dyn ProgressObserver>,
        cancel: Option<&'o std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            file,
            hasher,
            written,
            max_bytes,
            progress,
            cancel,
        }
    }

    /// Bytes escritos hasta ahora (incluidos los de una descarga continuada).
    pub(crate) fn written(&self) -> u64 {
        self.written
    }

    /// Escribe un chunk: cancelación primero (nunca se escribe lo que viene
    /// después de una cancelación), después el tope (nunca se escribe lo que
    /// excede el límite), después escritura + hash, y por último el aviso de
    /// progreso (bytes recibidos hasta ahora).
    pub(crate) fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), DownloadError> {
        use std::sync::atomic::Ordering;
        if self
            .cancel
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
        {
            return Err(DownloadError::Cancelled);
        }
        if self.written.saturating_add(chunk.len() as u64) > self.max_bytes {
            return Err(DownloadError::TooLarge);
        }
        std::io::Write::write_all(&mut self.file, chunk).map_err(io_error)?;
        self.hasher.update(chunk);
        self.written += chunk.len() as u64;
        if let Some(progress) = self.progress {
            progress.bytes_received(self.written, self.max_bytes);
        }
        Ok(())
    }

    /// Cierra la descarga: compara el digest calculado contra el esperado y
    /// devuelve el resultado. La comparación es EXACTA: cualquier diferencia
    /// (aunque sea de un bit) es `digestMismatch` —el paquete se descarta por
    /// completo desde el instalador—.
    pub(crate) fn finish(self, expected: [u8; 32]) -> Result<DownloadOutcome, DownloadError> {
        let computed = self.hasher.finalize();
        if computed.as_slice() != expected {
            return Err(DownloadError::DigestMismatch {
                expected: format!("sha256:{}", to_hex(&expected)),
                computed: format!("sha256:{}", to_hex(&computed)),
            });
        }
        Ok(DownloadOutcome {
            bytes_written: self.written,
            sha256: expected,
        })
    }
}

/// Resultado de una descarga verificada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOutcome {
    /// Bytes escritos en el archivo destino.
    pub bytes_written: u64,
    /// SHA-256 calculado en streaming (coincide con el esperado por
    /// construcción: [`ChunkSink::finish`] solo devuelve `Ok` con el
    /// digest verificado).
    pub sha256: [u8; 32],
}

// ---------------------------------------------------------------------------
// Transporte de descarga (frontera inyectable para pruebas)
// ---------------------------------------------------------------------------

/// Futuro enboxado para el transporte (mismo patrón que [`super::catalog`]).
type DownloadFuture<'a, T> = BoxFuture<'a, T>;

/// Observador opcional de progreso de la descarga (T1.5A, corrección): el
/// bucle de chunks lo notifica DESPUÉS de escribir cada chunk con los bytes
/// recibidos hasta ahora y el tope efectivo. Lo implementa el instalador
/// (puente hacia el canal IPC de la invocación + instantánea del manager,
/// con ritmo limitado a ≤4 actualizaciones/s antes de mostrarlas). Las
/// pruebas sin progreso aportan `None`: la descarga no reporta nada.
pub trait ProgressObserver: Send + Sync {
    /// Bytes recibidos en la descarga en curso (`total` = tope efectivo).
    fn bytes_received(&self, received: u64, total: u64);
}

/// Petición de descarga de un paquete: la URL la construyó el instalador
/// desde la fuente tipada (este transporte la valida de nuevo antes de tocar
/// la red), el destino es una ruta de PREPARACIÓN única (el instalador es el
/// dueño de la limpieza) y el tope/procedencia vienen del catálogo
/// conservado.
pub struct AssetDownloadRequest<'a> {
    /// URL de partida ya construida (el transporte valida su política).
    pub url: &'a str,
    /// SHA-256 esperado (parseado del digest del catálogo; formato estricto).
    pub expected_sha256: [u8; 32],
    /// Tope de tamaño de la descarga (`min(tamaño publicado, tope absoluto)`).
    pub max_bytes: u64,
    /// Archivo destino del paquete descargado (ruta de preparación).
    pub dest_path: &'a Path,
    /// Token de cancelación colaborativa (T1.5A, corrección): el bucle de
    /// chunks lo consulta ENTRE chunk y chunk; activarlo aborta con
    /// `cancelled`. `None` = descarga no cancelable.
    pub cancel: Option<&'a std::sync::atomic::AtomicBool>,
    /// Observador opcional de progreso (bytes recibidos por chunk).
    pub progress: Option<&'a dyn ProgressObserver>,
}

impl std::fmt::Debug for AssetDownloadRequest<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssetDownloadRequest")
            .field("url", &self.url)
            .field("expected_sha256", &to_hex(&self.expected_sha256))
            .field("max_bytes", &self.max_bytes)
            .field("dest_path", &self.dest_path)
            .field("cancel", &self.cancel.is_some())
            .field("progress", &self.progress.is_some())
            .finish()
    }
}

impl Clone for AssetDownloadRequest<'_> {
    fn clone(&self) -> Self {
        Self {
            url: self.url,
            expected_sha256: self.expected_sha256,
            max_bytes: self.max_bytes,
            dest_path: self.dest_path,
            cancel: self.cancel,
            progress: self.progress,
        }
    }
}

/// Transporte de descarga de un paquete. La implementación de producción es
/// [`GithubAssetDownloadTransport`] (HTTPS contra GitHub con verificación
/// SHA-256 en streaming); las pruebas usan dobles con fixtures que reutilizan
/// [`ChunkSink`]. El contrato existe para aislar el límite de red, no como
/// proveedor alternativo: futuras fuentes distintas de GitHub llegarán como
/// variantes de [`EngineSource`] con su transporte real.
pub trait AssetDownloadTransport: Send + Sync {
    /// Descarga `request.url` a `request.dest_path`, aplicando la política de
    /// destinos ANTES de cualquier petición, acotando el tamaño y
    /// verificando el SHA-256 en streaming contra `expected_sha256`.
    /// Implementaciones de producción deben rechazar toda URL fuera de la
    /// política (`sourceRejected`) sin tocar la red.
    fn fetch_asset<'a>(
        &'a self,
        request: AssetDownloadRequest<'a>,
    ) -> DownloadFuture<'a, Result<DownloadOutcome, DownloadError>>;
}

/// Transporte de producción: descarga HTTPS desde `github.com` con
/// verificación SHA-256 en streaming.
///
/// Política aplicada antes de cada petición: esquema `https`, host
/// exactamente [`DOWNLOAD_HOST`] y ruta de descarga de releases. Cualquier
/// otra URL se rechaza (`sourceRejected`) sin tocar la red. Las
/// redirecciones se manejan explícitamente (política `none`): cada destino se
/// valida contra [`REDIRECT_HOSTS`] y solo se admite UN salto.
pub struct GithubAssetDownloadTransport {
    client: reqwest::Client,
}

impl GithubAssetDownloadTransport {
    /// Transporte con los tiempos de producción.
    pub fn new() -> Self {
        // HTTPS con el stack TLS del sistema (Windows: Schannel; la misma
        // justificación de la dependencia `native-tls` de T1.3). Sin
        // redirecciones automáticas (se manejan explícitamente), sin proxy
        // del sistema, sin timeout total (la duración legítima depende del
        // tamaño del paquete; el volumen y el stall sí están acotados).
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent(USER_AGENT)
            .build()
            .expect("el cliente HTTP remoto de descarga debe poder crearse");
        Self { client }
    }

    /// Construye la URL de descarga de un asset a partir de la fuente tipada
    /// (propietario y repositorio verificados) + el tag y el nombre del
    /// paquete publicados. Única vía de construcción: el frontend nunca
    /// aporta URLs. Los segmentos se validan (política conservadora:
    /// `[A-Za-z0-9._-]`, no vacíos, acotados, y nunca `.`/`..`: un tag o un
    /// nombre con esos caracteres produciría una URL con segmentos de ruta
    /// inesperados).
    pub fn download_url(
        source: &EngineSource,
        tag: &str,
        name: &str,
    ) -> Result<String, DownloadError> {
        let EngineSource::GitHubReleases { owner, repo, .. } = source;
        if !is_github_segment(owner) || !is_github_segment(repo) {
            return Err(DownloadError::SourceRejected(UiText::new(
                "source.policy.segments",
            )));
        }
        if !is_url_segment(tag) {
            return Err(DownloadError::SourceRejected(
                UiText::new("source.policy.tagSegment").text("tag", tag.to_string()),
            ));
        }
        if !is_url_segment(name) {
            return Err(DownloadError::SourceRejected(
                UiText::new("source.policy.packageSegment").text("name", name.to_string()),
            ));
        }
        Ok(format!(
            "https://{DOWNLOAD_HOST}/{owner}/{repo}/releases/download/{tag}/{name}"
        ))
    }

    /// Valida una URL de partida contra la política de destinos autorizados
    /// antes de cualquier petición de red. Devuelve un mensaje de rechazo o
    /// `None`. Una URL no analizable es RECHAZO (fail-closed: nunca se
    /// interpreta un fallo de análisis como «pasa la política»).
    fn policy_block(url: &str) -> Option<UiText> {
        let parsed = match reqwest::Url::parse(url) {
            Ok(parsed) => parsed,
            Err(_) => return Some(UiText::new("source.policy.urlNotParsable")),
        };
        if parsed.scheme() != "https" {
            return Some(
                UiText::new("source.policy.notHttps").text("scheme", parsed.scheme().to_string()),
            );
        }
        if parsed.host_str() != Some(DOWNLOAD_HOST) {
            return Some(
                UiText::new("source.policy.notDownloadHost")
                    .text("host", parsed.host_str().unwrap_or("?").to_string()),
            );
        }
        // La ruta debe ser una descarga de releases:
        // /<owner>/<repo>/releases/download/<tag>/<nombre> (6 segmentos).
        let segments: Vec<&str> = parsed.path().split('/').filter(|s| !s.is_empty()).collect();
        if segments.len() != 6 || segments[2] != "releases" || segments[3] != "download" {
            return Some(
                UiText::new("source.policy.notReleaseDownload")
                    .text("path", parsed.path().to_string()),
            );
        }
        None
    }

    /// Valida el destino de una redirección contra la lista autorizada de CDN
    /// firmados. Devuelve el destino normalizado o un mensaje de rechazo.
    fn redirect_block(location: &str) -> Result<String, UiText> {
        let parsed = reqwest::Url::parse(location).map_err(|_| {
            UiText::new("source.policy.invalidDestination").text("location", location.to_string())
        })?;
        if parsed.scheme() != "https" {
            return Err(
                UiText::new("source.policy.notHttps").text("scheme", parsed.scheme().to_string())
            );
        }
        let host = parsed.host_str().unwrap_or("?");
        if !REDIRECT_HOSTS.contains(&host) {
            return Err(UiText::new("source.policy.notCdn").text("host", host.to_string()));
        }
        Ok(parsed.to_string())
    }
}

/// ¿Por qué no vale esa dirección para una biblioteca de AMD? `None` = vale. El manifiesto se
/// valida con esto, y la descarga lo vuelve a mirar.
pub(crate) fn library_block(url: &str) -> Option<UiText> {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return Some(UiText::new("source.policy.urlNotParsable"));
    };
    let host = parsed.host_str().unwrap_or("?");
    let path = parsed.path();
    let plain = parsed.query().is_none() && parsed.fragment().is_none() && parsed.port().is_none();
    let file = path.starts_with("/rocm/") && path.ends_with(".whl");
    if parsed.scheme() != "https" || host != LIBRARY_HOST {
        return Some(UiText::new("source.policy.notDownloadHost").text("host", host.to_string()));
    }
    (!plain || !file || !path[1..].split('/').all(is_url_segment))
        .then(|| UiText::new("source.policy.notReleaseDownload").text("path", path.to_string()))
}

/// Política conservadora de segmentos de URL (tag y nombre de paquete):
/// `[A-Za-z0-9._-]`, no vacío, acotado y nunca `.`/`..` (segmentos de ruta
/// inesperados). Más estricta que la de identificadores de GitHub: los
/// nombres de asset publicados por la fuente cumplen ambos.
fn is_url_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= MAX_URL_SEGMENT_LEN
        && segment != "."
        && segment != ".."
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_')
}

impl Default for GithubAssetDownloadTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetDownloadTransport for GithubAssetDownloadTransport {
    fn fetch_asset<'a>(
        &'a self,
        request: AssetDownloadRequest<'a>,
    ) -> DownloadFuture<'a, Result<DownloadOutcome, DownloadError>> {
        Box::pin(async move {
            // Política de destinos: se comprueba ANTES de tocar la red.
            let from_amd = library_block(request.url).is_none();
            if !from_amd && let Some(reason) = Self::policy_block(request.url) {
                return Err(DownloadError::SourceRejected(reason));
            }
            // T1.5A (corrección): el sumidero recibe el token de cancelación
            // y el observador de progreso opcionales (se consultan entre
            // chunks; sin ellos el comportamiento es el de siempre).
            let mut sink = ChunkSink::with_progress(
                request.dest_path,
                request.max_bytes,
                request.progress,
                request.cancel,
            )?;
            let mut url = request.url.to_string();
            let mut redirects = 0usize;
            loop {
                let mut response = self
                    .client
                    .get(&url)
                    .send()
                    .await
                    .map_err(map_remote_error)?;

                let status = response.status();
                // Política `none`: los 3xx llegan aquí y se manejan
                // explícitamente (destino validado contra la lista de CDN).
                if status.is_redirection() {
                    // El servidor de AMD no redirige: si lo hace, no es él.
                    if from_amd || redirects >= MAX_REDIRECTS {
                        return Err(DownloadError::Redirect);
                    }
                    let location = response
                        .headers()
                        .get(reqwest::header::LOCATION)
                        .and_then(|value| value.to_str().ok())
                        .ok_or(DownloadError::Redirect)?;
                    url =
                        Self::redirect_block(location).map_err(DownloadError::RedirectRejected)?;
                    redirects += 1;
                    continue;
                }
                // Límite de peticiones de la fuente (403 con mensaje de
                // límite o 429): se declara como tal.
                if status.as_u16() == 403 || status.as_u16() == 429 {
                    return Err(DownloadError::RateLimited);
                }
                if !status.is_success() {
                    return Err(DownloadError::HttpStatus(status.as_u16()));
                }
                if response
                    .content_length()
                    .is_some_and(|len| len > request.max_bytes)
                {
                    return Err(DownloadError::TooLarge);
                }

                // Lectura por partes: cada chunk alimenta el sumidero
                // (tope + escritura + hash). Nunca se carga el paquete en
                // memoria.
                while let Some(chunk) = response.chunk().await.map_err(map_remote_error)? {
                    sink.write_chunk(&chunk)?;
                }
                return sink.finish(request.expected_sha256);
            }
        })
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("download.error.unreachable", &[]),
    UiCode::new("download.error.timeout", &[]),
    UiCode::new("download.error.httpStatus", &[("code", ParamKind::Int)]),
    UiCode::new("download.error.rateLimited", &[]),
    UiCode::new("download.error.redirect", &[]),
    UiCode::new(
        "download.error.redirectRejected",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("download.error.tooLarge", &[]),
    UiCode::new("download.error.cancelled", &[]),
    UiCode::new(
        "download.error.sourceRejected",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "download.error.digestMismatch",
        &[("expected", ParamKind::Text), ("computed", ParamKind::Text)],
    ),
    UiCode::new("download.error.io", &[("reason", ParamKind::UiText)]),
    UiCode::new("download.error.other", &[]),
    UiCode::new("source.policy.tagSegment", &[("tag", ParamKind::Text)]),
    UiCode::new("source.policy.packageSegment", &[("name", ParamKind::Text)]),
    UiCode::new("source.policy.urlNotParsable", &[]),
    UiCode::new(
        "source.policy.notDownloadHost",
        &[("host", ParamKind::Text)],
    ),
    UiCode::new(
        "source.policy.notReleaseDownload",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "source.policy.invalidDestination",
        &[("location", ParamKind::Text)],
    ),
    UiCode::new("source.policy.notCdn", &[("host", ParamKind::Text)]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba (mismo patrón que el store).
    struct TempDir {
        path: std::path::PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-download-{tag}-{:x}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn sha256_of(bytes: &[u8]) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        hasher.finalize().into()
    }

    // -----------------------------------------------------------------------
    // Digest: formato estricto y representación
    // -----------------------------------------------------------------------

    #[test]
    fn el_digest_se_parsea_solo_en_su_formato_estricto() {
        let hex = "bc39b60e2929ca274f693b7c7a76e988698a052a37c36f90765d9bac1aebe65c";
        // Formato publicado por la fuente: `sha256:` + 64 hex.
        let parsed = parse_digest(&format!("sha256:{hex}")).expect("digest válido");
        assert_eq!(to_hex(&parsed), hex);
        // El hex es case-insensitive (se normaliza al mismo valor).
        let upper = parse_digest(&format!("sha256:{}", hex.to_uppercase()))
            .expect("hex en mayúsculas es válido");
        assert_eq!(upper, parsed);
        // Cualquier otra forma es inválida (no se instala sin digest
        // verificable: no existe «instalar sin verificar»).
        assert_eq!(parse_digest(hex), None, "sin prefijo de algoritmo");
        assert_eq!(
            parse_digest(&format!("sha512:{hex}")),
            None,
            "otro algoritmo"
        );
        assert_eq!(
            parse_digest(&format!("sha256:{}x", &hex[..63])),
            None,
            "carácter no hex"
        );
        assert_eq!(
            parse_digest(&format!("sha256:{}", &hex[..63])),
            None,
            "hex incompleto"
        );
        assert_eq!(
            parse_digest(&format!("sha256:{}00", hex)),
            None,
            "hex sobrante"
        );
        assert_eq!(parse_digest(""), None);
    }

    #[test]
    fn el_hex_se_formatea_en_minusculas() {
        assert_eq!(to_hex(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
        assert_eq!(to_hex(&[]), "");
    }

    // -----------------------------------------------------------------------
    // Sumidero de chunks (la tubería de verificación que comparten ambos
    // transportes)
    // -----------------------------------------------------------------------

    #[test]
    fn el_sumidero_escribe_acota_y_verifica_el_digest() {
        let dir = TempDir::new("sink-ok");
        let dest = dir.path().join("paquete.bin");
        let payload: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
        let expected = sha256_of(&payload);

        // Chunks partidos: el hash acumulado debe coincidir con el del total.
        let mut sink = ChunkSink::with_progress(&dest, 4096, None, None).expect("sumidero");
        for chunk in payload.chunks(137) {
            sink.write_chunk(chunk).expect("chunk dentro del tope");
        }
        let outcome = sink.finish(expected).expect("digest verificado");
        assert_eq!(outcome.bytes_written, payload.len() as u64);
        assert_eq!(outcome.sha256, expected);
        // El archivo escrito contiene el paquete íntegro.
        assert_eq!(std::fs::read(&dest).expect("leer el destino"), payload);
    }

    #[test]
    fn el_sumidero_rechaza_un_digest_que_no_coincide() {
        let dir = TempDir::new("sink-mismatch");
        let dest = dir.path().join("paquete.bin");
        let payload = b"paquete oficial".to_vec();
        let wrong = sha256_of(b"otro paquete");

        let mut sink = ChunkSink::with_progress(&dest, 4096, None, None).expect("sumidero");
        sink.write_chunk(&payload).expect("chunk");
        let error = sink.finish(wrong).expect_err("el digest debe rechazarse");
        match error {
            DownloadError::DigestMismatch { expected, computed } => {
                assert_eq!(expected, format!("sha256:{}", to_hex(&wrong)));
                assert_eq!(computed, format!("sha256:{}", to_hex(&sha256_of(&payload))));
            }
            other => panic!("se esperaba digestMismatch, recibió {other:?}"),
        }
    }

    #[test]
    fn el_sumidero_aplica_el_tope_de_tamaño() {
        let dir = TempDir::new("sink-tope");
        let dest = dir.path().join("paquete.bin");
        let payload = vec![0u8; 100];

        let mut sink = ChunkSink::with_progress(&dest, 150, None, None).expect("sumidero");
        sink.write_chunk(&payload[..100]).expect("primer chunk");
        // El segundo chunk excede el tope: se rechaza SIN escribirlo.
        let error = sink.write_chunk(&payload).expect_err("tope");
        assert_eq!(error, DownloadError::TooLarge);
    }

    // -----------------------------------------------------------------------
    // Política de URLs y redirecciones (el transporte real las aplica antes
    // de tocar la red; se prueban como funciones puras)
    // -----------------------------------------------------------------------

    #[test]
    fn la_url_de_descarga_se_construye_desde_la_fuente_tipada() {
        let source = EngineSource::GitHubReleases {
            owner: "jesdga95".to_string(),
            repo: "basalt".to_string(),
            build_pointer: None,
        };
        let url = GithubAssetDownloadTransport::download_url(
            &source,
            "v0.7.2",
            "basalt-v0.7.2-windows-x64.zip",
        )
        .expect("URL válida");
        assert_eq!(
            url,
            "https://github.com/jesdga95/basalt/releases/download/v0.7.2/basalt-v0.7.2-windows-x64.zip"
        );
    }

    #[test]
    fn la_url_de_descarga_rechaza_segmentos_invalidos() {
        let source = EngineSource::GitHubReleases {
            owner: "jesdga95".to_string(),
            repo: "basalt".to_string(),
            build_pointer: None,
        };
        // Tag o nombre con caracteres fuera de la política, o segmentos de
        // ruta inesperados (`.`/`..`): se rechazan (una URL con esos
        // caracteres permitiría segmentos de ruta inesperados).
        for invalid_tag in [
            "",
            "v0.7 .1",
            "v0.7/1",
            "..",
            ".",
            "v0.7\n1",
            "tag con espacios",
        ] {
            assert!(
                GithubAssetDownloadTransport::download_url(&source, invalid_tag, "paquete.zip")
                    .is_err(),
                "el tag «{invalid_tag}» debe rechazarse"
            );
        }
        for invalid_name in ["", "paquete.zip ", "a/b.zip", "..", "../otro.zip"] {
            assert!(
                GithubAssetDownloadTransport::download_url(&source, "v0.7.2", invalid_name)
                    .is_err(),
                "el nombre «{invalid_name}» debe rechazarse"
            );
        }
        // Fuente con segmentos inválidos: tampoco se construye.
        let bad_source = EngineSource::GitHubReleases {
            owner: "no válido".to_string(),
            repo: "basalt".to_string(),
            build_pointer: None,
        };
        assert!(
            GithubAssetDownloadTransport::download_url(&bad_source, "v0.7.2", "p.zip").is_err()
        );
    }

    #[test]
    fn la_política_de_destinos_solo_admite_la_fuente_oficial() {
        // La URL de partida legítima pasa.
        assert_eq!(
            GithubAssetDownloadTransport::policy_block(
                "https://github.com/jesdga95/basalt/releases/download/v0.7.2/paquete.zip"
            ),
            None
        );
        // Esquema no HTTPS, host ajeno o ruta que no es descarga de releases:
        // se rechazan (el transporte lo hace ANTES de tocar la red).
        assert!(
            GithubAssetDownloadTransport::policy_block(
                "http://github.com/jesdga95/basalt/releases/download/v0.7.2/p.zip"
            )
            .is_some()
        );
        assert!(
            GithubAssetDownloadTransport::policy_block(
                "https://api.github.com/jesdga95/basalt/releases/download/v0.7.2/p.zip"
            )
            .is_some()
        );
        assert!(
            GithubAssetDownloadTransport::policy_block(
                "https://github.com/jesdga95/basalt/releases/v0.7.2/p.zip"
            )
            .is_some()
        );
        assert!(GithubAssetDownloadTransport::policy_block("no-es-una-url").is_some());
    }

    #[test]
    fn una_biblioteca_solo_sale_del_servidor_de_amd() {
        let good = "https://stable.repo.amd.com/rocm/core/whl-next/rocm-sdk-libraries/rocm_sdk_libraries-10.0.0-py3-none-win_amd64.whl";
        assert_eq!(library_block(good), None);
        for bad in [
            good.replace("https:", "http:"),
            good.replace("stable.repo.amd.com", "stable.repo.amd.com.ejemplo.com"),
            good.replace("stable.repo.amd.com", "stable.repo.amd.com:8443"),
            good.replace("/rocm/core", "/otra"),
            good.replace(".whl", ".exe"),
            good.replace("whl-next", "whl%2e%2e"),
            format!("{good}?x=1"),
            "no-es-una-url".to_string(),
        ] {
            assert!(library_block(&bad).is_some(), "{bad}");
        }
        // Y lo de AMD no pasa por un paquete de GitHub, ni al revés.
        assert!(GithubAssetDownloadTransport::policy_block(good).is_some());
        assert!(
            library_block("https://github.com/jesdga95/basalt/releases/download/v0.7.2/p.whl")
                .is_some()
        );
    }

    #[test]
    fn la_redirección_solo_se_sigue_hacia_el_cdn_observado() {
        // El CDN firmado OBSERVADO contra la fuente real (2026-12-10): el
        // destino de la única redirección de una descarga de release. Admitido.
        assert!(
            GithubAssetDownloadTransport::redirect_block(
                "https://release-assets.githubusercontent.com/github-production-release-asset/1407972121/x?sig=abc"
            )
            .is_ok()
        );
        // El host que se SUPUSO en la primera versión de esta tarea
        // (`objects.githubusercontent.com`) NO es el observado: se rechaza.
        // La lista es lo observado y nada más.
        assert!(
            GithubAssetDownloadTransport::redirect_block(
                "https://objects.githubusercontent.com/github-production-release-asset-123?sig=abc"
            )
            .is_err()
        );
        // Cualquier otro destino (host ajeno, esquema no HTTPS, URL inválida):
        // rechazado. Un catálogo manipulado o una fuente que redirija a otro
        // sitio no puede dirigir la descarga.
        assert!(
            GithubAssetDownloadTransport::redirect_block(
                "https://ejemplo-invalido.com/paquete.zip"
            )
            .is_err()
        );
        assert!(
            GithubAssetDownloadTransport::redirect_block(
                "http://release-assets.githubusercontent.com/paquete.zip"
            )
            .is_err()
        );
        assert!(GithubAssetDownloadTransport::redirect_block("no-es-una-url").is_err());
    }

    // -----------------------------------------------------------------------
    // Doble de prueba: fixtures aislados por el MISMO sumidero que el
    // transporte real (NINGUNA prueba depende de GitHub ni toca la red).
    // -----------------------------------------------------------------------

    struct FixtureDownloadTransport {
        payload: Vec<u8>,
        calls: AtomicUsize,
    }

    impl FixtureDownloadTransport {
        fn new(payload: Vec<u8>) -> Self {
            Self {
                payload,
                calls: AtomicUsize::new(0),
            }
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl AssetDownloadTransport for FixtureDownloadTransport {
        fn fetch_asset<'a>(
            &'a self,
            request: AssetDownloadRequest<'a>,
        ) -> DownloadFuture<'a, Result<DownloadOutcome, DownloadError>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                // El doble reutiliza el sumidero real: la escritura, el tope,
                // la verificación del digest, la cancelación y el progreso
                // son la MISMA implementación que la del transporte de
                // producción (solo cambia el origen de los bytes: fixture en
                // memoria en lugar de la red).
                let mut sink = ChunkSink::with_progress(
                    request.dest_path,
                    request.max_bytes,
                    request.progress,
                    request.cancel,
                )?;
                for chunk in self.payload.chunks(256) {
                    sink.write_chunk(chunk)?;
                }
                sink.finish(request.expected_sha256)
            })
        }
    }

    #[tokio::test]
    async fn el_doble_de_prueba_verifica_el_digest_con_el_sumidero_real() {
        let dir = TempDir::new("fixture");
        let dest = dir.path().join("paquete.bin");
        let payload: Vec<u8> = (0..5000u32).map(|i| (i % 199) as u8).collect();
        let expected = sha256_of(&payload);
        let transport = FixtureDownloadTransport::new(payload.clone());

        let outcome = transport
            .fetch_asset(AssetDownloadRequest {
                url: "https://github.com/jesdga95/basalt/releases/download/v0.7.2/p.zip",
                expected_sha256: expected,
                max_bytes: 8192,
                dest_path: &dest,
                cancel: None,
                progress: None,
            })
            .await
            .expect("descarga verificada");
        assert_eq!(outcome.bytes_written, payload.len() as u64);
        assert_eq!(std::fs::read(&dest).expect("leer"), payload);
        assert_eq!(transport.call_count(), 1);

        // Digest esperado incorrecto: el doble rechaza (misma tubería).
        let error = transport
            .fetch_asset(AssetDownloadRequest {
                url: "https://github.com/jesdga95/basalt/releases/download/v0.7.2/p.zip",
                expected_sha256: sha256_of(b"otro"),
                max_bytes: 8192,
                dest_path: &dest,
                cancel: None,
                progress: None,
            })
            .await
            .expect_err("el digest debe rechazarse");
        assert!(matches!(error, DownloadError::DigestMismatch { .. }));
    }

    /// Observador de progreso de prueba: acumula las notificaciones.
    #[derive(Default)]
    struct RecordingObserver {
        updates: std::sync::Mutex<Vec<(u64, u64)>>,
    }

    impl ProgressObserver for RecordingObserver {
        fn bytes_received(&self, received: u64, total: u64) {
            self.updates
                .lock()
                .expect("observing")
                .push((received, total));
        }
    }

    #[tokio::test]
    async fn la_cancelación_activada_aborta_la_descarga_con_codigo_estable() {
        // T1.5A (corrección): token activado ANTES de la descarga → el bucle
        // de chunks lo recoge entre chunk y chunk: `cancelled` y nada escrito
        // de más. La preparación la borra el instalador (no este módulo).
        use std::sync::atomic::AtomicBool;
        let dir = TempDir::new("cancel");
        let dest = dir.path().join("paquete.bin");
        let payload: Vec<u8> = (0..5000u32).map(|i| (i % 199) as u8).collect();
        let expected = sha256_of(&payload);
        let transport = FixtureDownloadTransport::new(payload);
        let cancel = AtomicBool::new(true);

        let error = transport
            .fetch_asset(AssetDownloadRequest {
                url: "https://github.com/jesdga95/basalt/releases/download/v0.7.2/p.zip",
                expected_sha256: expected,
                max_bytes: 8192,
                dest_path: &dest,
                cancel: Some(&cancel),
                progress: None,
            })
            .await
            .expect_err("la cancelación debe abortar");
        assert_eq!(error, DownloadError::Cancelled);
        assert_eq!(error.code(), "cancelled");
    }

    #[tokio::test]
    async fn el_observador_de_progreso_recibe_los_bytes_de_cada_chunk() {
        // T1.5A (corrección): con observador, cada chunk notifica los bytes
        // recibidos hasta ahora y el tope efectivo. Sin token de cancelación
        // la descarga completa es la de siempre.
        let dir = TempDir::new("progress");
        let dest = dir.path().join("paquete.bin");
        let payload: Vec<u8> = (0..5000u32).map(|i| (i % 199) as u8).collect();
        let expected = sha256_of(&payload);
        let transport = FixtureDownloadTransport::new(payload.clone());
        let observer = RecordingObserver::default();

        let outcome = transport
            .fetch_asset(AssetDownloadRequest {
                url: "https://github.com/jesdga95/basalt/releases/download/v0.7.2/p.zip",
                expected_sha256: expected,
                max_bytes: 8192,
                dest_path: &dest,
                cancel: None,
                progress: Some(&observer),
            })
            .await
            .expect("descarga verificada");

        let updates = observer.updates.lock().expect("observing").clone();
        // Chunks de 256 bytes: 5000 bytes → 20 notificaciones (19 parciales
        // + la final). La última notifica el total exacto y el tope.
        assert!(!updates.is_empty());
        let (last_received, last_total) = *updates.last().expect("hay actualización");
        assert_eq!(last_received, outcome.bytes_written);
        assert_eq!(last_total, 8192);
        // Los bytes recibidos son monótonamente crecientes.
        for window in updates.windows(2) {
            assert!(window[0].0 < window[1].0, "progreso monótono");
        }
        assert_eq!(std::fs::read(&dest).expect("leer"), payload);
    }
}
