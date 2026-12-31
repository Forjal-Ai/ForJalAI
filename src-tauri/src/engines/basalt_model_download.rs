//! T2 (fase 2) — Descarga de paquetes `.basalt` desde su fuente oficial.
//!
//! T7 (fase 2b): los GGUF de llama.cpp van por el mismo camino, con las mismas
//! garantías. Cambia la carpeta (`models/gguf`) y la comprobación de la
//! cabecera; el resto de lo que sigue vale para los dos, diga o no «Basalt».
//!
//! Basalt publica cada modelo como UN solo archivo `.basalt` en un
//! repositorio público de Hugging Face (`docs/models/models.json`, campo
//! `pack`). La tabla de conocimiento ([`super::model_knowledge`]) fija por
//! paquete el commit, el tamaño y el SHA-256 publicados: la interfaz solo
//! envía el nombre del paquete y Rust construye la URL desde la tabla.
//!
//! Política de red (decisión de T2, distinta de la de motores de T1.5A):
//! - Partida: HTTPS, host EXACTAMENTE [`MODEL_HOST`], ruta
//!   `/{owner}/{repo}/resolve/{commit de 40 hex}/{archivo}.basalt` y solo
//!   repositorios de la tabla (lista blanca por repositorio, no por host).
//!   Sin credenciales, sin proxy del sistema, User-Agent genérico.
//! - Redirecciones manejadas a mano (`Policy::none()`): solo hacia
//!   cualquier host bajo [`MODEL_REDIRECT_SUFFIX`] (la red de distribución
//!   de Hugging Face, cuyo host depende de la región: en la fase 1 se
//!   observó `us.aws.cdn.hf.co`), HTTPS, sin puerto ni credenciales, con el
//!   certificado validado por el TLS del sistema (nunca se desactiva) y como
//!   mucho [`MAX_MODEL_REDIRECTS`]. La integridad no depende del host: la da
//!   el SHA-256 fijado en la tabla.
//! - Repositorio con acceso restringido (`gated`) o respuesta 401/403:
//!   `licenseRequired` con el enlace a la ficha. La app no pide ni guarda
//!   credenciales: no se elude.
//!
//! Descarga (UNA sola conexión, límite declarado):
//! - Reanudable: `models/basalt/.partial/<paquete>/<archivo>.part` + un
//!   recibo JSON (commit, tamaño y SHA-256 esperados). Al reanudar se relee
//!   lo ya descargado para rehacer el SHA-256 (fase `verifyingPartial`) y se
//!   pide `Range: bytes=N-`; si la fuente no responde 206 con el tramo
//!   pedido, se empieza de cero sin mezclar bytes.
//! - Espacio comprobado ANTES (lo que falta + [`SPACE_MARGIN_BYTES`]); un
//!   espacio desconocido no bloquea (misma política que T1.5B/T1.7B).
//! - Verificación: SHA-256 en streaming contra el publicado + cabecera
//!   `BASALTMF` v2 (lector de T1.6B) ANTES del paso atómico a
//!   `models/basalt/<paquete>/<archivo>`. Nunca sobrescribe: si el destino ya
//!   existe con el tamaño publicado es `alreadyPresent`; si existe distinto,
//!   `existingFileDiffers` y no se toca.
//! - Solo borra dentro de su propia carpeta `.partial/<paquete>/`; jamás
//!   toca modelos del usuario.
//! - Cancelación colaborativa entre trozos: conserva el `.part` (se
//!   continúa después). Un SHA-256 o una cabecera que no coinciden descartan
//!   el `.part` (no sirve para continuar).
//! - Progreso (≤4/s): fases, bytes exactos, velocidad media de ~5 s y tiempo
//!   restante como ESTIMACIÓN (estilo de la decisión 75).
//!
//! Un GGUF puede llevar archivos que lo acompañan (T12, `companions` en la tabla): se
//! bajan ANTES que él, a su misma carpeta y con las mismas garantías, cada uno con su
//! propia descarga a medias. Así, lo que queda a medias a la vista es siempre el
//! modelo, y nunca se descarta por ellos.
//!
//! Límites declarados: una sola conexión; el SHA-256 de lo ya descargado se
//! rehace leyendo del disco al reanudar (en un SSD, segundos por decena de
//! GB); la lectura/escritura de disco es síncrona dentro de la tarea
//! asíncrona (igual que la descarga de motores de T1.5A).

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::adapter::BoxFuture;
use super::download::{ChunkSink, DownloadError, ProgressObserver, parse_digest, to_hex};
use super::model_knowledge::{
    BasaltPackDownload, Download, GgufDownload, GgufVision, VARIANTS, basalt_pack, gguf_pack,
    gguf_vision,
};
use super::operation::{OperationGate, OperationKind};
use super::system_facts::ModelHeaderCheck;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Política de red y límites (constantes documentadas y aplicadas)
// ---------------------------------------------------------------------------

/// Host oficial de partida de los paquetes de Basalt.
pub const MODEL_HOST: &str = "huggingface.co";
/// Sufijo EXACTO de los hosts autorizados como destino de la redirección:
/// la red de distribución de Hugging Face (`<región>.cdn.hf.co`). En la fase
/// 1 (2026-12-13) los 24 archivos `.basalt` publicados redirigían a
/// `us.aws.cdn.hf.co`; otros equipos u otros días pueden recibir otro host de
/// la misma red. El host debe tener al menos una etiqueta delante del sufijo
/// (`cdn.hf.co` a secas no es un destino observado).
pub const MODEL_REDIRECT_SUFFIX: &str = ".cdn.hf.co";
/// Saltos de redirección admitidos (observado: uno).
pub const MAX_MODEL_REDIRECTS: usize = 1;
/// Plazo de conexión.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Silencio máximo entre trozos (sin plazo total: depende del tamaño).
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// User-Agent genérico (nada del usuario ni del equipo).
const USER_AGENT: &str = "ForJalAI";
/// Margen de espacio libre exigido además de lo que falta por descargar
/// (cota provisional declarada: deja sitio al sistema y al recibo).
pub const SPACE_MARGIN_BYTES: u64 = 1024 * 1024 * 1024;
/// Intervalo mínimo entre avisos de progreso (≤4/s, decisión 75).
const PROGRESS_MIN_INTERVAL_MS: u64 = 250;
/// Ventana de la media móvil de velocidad.
const SPEED_WINDOW_MS: u64 = 5_000;
/// Tramo mínimo de muestras para dar una velocidad (antes: 0 = sin dato).
const MIN_SPEED_SPAN_MS: u64 = 1_000;
/// Bloque de relectura al reanudar.
const REHASH_BLOCK_BYTES: usize = 8 * 1024 * 1024;
/// Carpeta (dentro de `models/basalt/`) de las descargas a medias.
pub const PARTIAL_DIR: &str = ".partial";
/// Recibo de una descarga a medias.
const RECEIPT_FILE: &str = "receipt.json";
/// Versión del formato del recibo.
const RECEIPT_SCHEMA: u32 = 1;

// ---------------------------------------------------------------------------
// Qué se descarga (desacoplado de la tabla para las pruebas)
// ---------------------------------------------------------------------------

/// Paquete a descargar, resuelto desde la tabla de conocimiento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackSpec {
    /// Nombre del paquete (sin extensión): lo único que envía la interfaz.
    pub pack_id: String,
    /// URL de partida (construida desde la tabla).
    pub url: String,
    /// Nombre del archivo publicado.
    pub file: String,
    /// Commit fijado en la tabla.
    pub revision: String,
    /// Tamaño publicado (bytes).
    pub size_bytes: u64,
    /// SHA-256 publicado.
    pub sha256: [u8; 32],
    /// Acceso restringido (aceptación/registro en la fuente).
    pub gated: bool,
    /// Ficha oficial del modelo (para `licenseRequired`).
    pub card_url: String,
    /// No es el modelo, sino algo que lo acompaña (T12).
    pub complement: bool,
    /// Lo que se baja con él, antes que él.
    pub companions: Vec<PackSpec>,
}

impl PackSpec {
    /// Especificación de un paquete de la tabla (`None` si el SHA-256 de la
    /// tabla no tuviera forma estricta: imposible por las pruebas de la
    /// tabla, pero nunca se descarga sin digest verificable).
    pub fn from_table(pack: &BasaltPackDownload) -> Option<Self> {
        Some(Self {
            pack_id: pack.file_stem.to_string(),
            url: pack.download_url(),
            file: pack.file.to_string(),
            revision: pack.revision.to_string(),
            size_bytes: pack.size_bytes,
            sha256: parse_digest(&format!("sha256:{}", pack.sha256))?,
            gated: pack.gated,
            card_url: pack.card_url(),
            complement: false,
            companions: Vec::new(),
        })
    }

    /// Un GGUF de llama.cpp (T7, fase 2b). `None`, como arriba.
    pub fn from_gguf(pack: &GgufDownload) -> Option<Self> {
        let model = Self {
            pack_id: pack.file_stem.to_string(),
            url: pack.download_url(),
            file: pack.file.to_string(),
            revision: pack.revision.to_string(),
            size_bytes: pack.size_bytes,
            sha256: parse_digest(&format!("sha256:{}", pack.sha256))?,
            gated: false,
            card_url: pack.card_url(),
            complement: false,
            companions: Vec::new(),
        };
        let companions = pack
            .companions
            .iter()
            .map(|companion| {
                Some(Self {
                    url: pack.companion_url(companion),
                    file: companion.file.to_string(),
                    size_bytes: companion.size_bytes,
                    sha256: parse_digest(&format!("sha256:{}", companion.sha256))?,
                    complement: true,
                    ..model.clone()
                })
            })
            .collect::<Option<_>>()?;
        Some(Self {
            companions,
            ..model
        })
    }

    /// Lo que le hace ver imágenes a un modelo (T13). Se baja aparte, y va a la carpeta del modelo
    /// ([`ModelPaths::final_dir`]).
    fn from_vision(pack: &GgufDownload, vision: &GgufVision) -> Option<Self> {
        Some(Self {
            pack_id: pack.vision_id(),
            url: pack.vision_url(vision),
            file: vision.file.to_string(),
            size_bytes: vision.size_bytes,
            sha256: parse_digest(&format!("sha256:{}", vision.sha256))?,
            complement: true,
            companions: Vec::new(),
            ..Self::from_gguf(pack)?
        })
    }

    /// ¿Lo que hay en `path` empieza como un archivo de su formato?
    fn check_header(&self, path: &Path) -> ModelHeaderCheck {
        if !self.complement {
            return check_model_header(&self.file, path);
        }
        // Un complemento es un GGUF que, por sí solo, no conversa.
        match super::gguf::read(path) {
            Err(super::gguf::GgufProblem::NotAModel) => ModelHeaderCheck::Verified,
            Err(super::gguf::GgufProblem::Unreadable) => ModelHeaderCheck::NotChecked,
            _ => ModelHeaderCheck::Unrecognized,
        }
    }

    /// Todo lo que se baja, con lo que lo acompaña.
    fn total_bytes(&self) -> u64 {
        let extra: u64 = self.companions.iter().map(|it| it.size_bytes).sum();
        self.size_bytes + extra
    }

    /// Cómo se llama su carpeta de lo que quede a medias.
    fn partial_id(&self) -> String {
        if self.complement && gguf_vision(&self.pack_id).is_none() {
            format!("{}+{}", self.pack_id, self.file)
        } else {
            self.pack_id.clone()
        }
    }
}

/// Comprueba la cabecera de `path` según el formato que dice `file` (el
/// archivo a medias se llama `….part`, así que su nombre no sirve).
pub(crate) fn check_model_header(file: &str, path: &Path) -> ModelHeaderCheck {
    if !file.ends_with(".gguf") {
        return super::guided::read_model_header(path).check;
    }
    match super::gguf::read(path) {
        Ok(_) => ModelHeaderCheck::Verified,
        Err(super::gguf::GgufProblem::Unreadable) => ModelHeaderCheck::NotChecked,
        Err(_) => ModelHeaderCheck::Unrecognized,
    }
}

/// Carpetas de la descarga: `basalt_dir` = `<datos de la app>/models/basalt`.
#[derive(Debug, Clone)]
pub struct ModelPaths {
    pub basalt_dir: PathBuf,
}

impl ModelPaths {
    /// `<datos de la app>/models/gguf`: los modelos de llama.cpp.
    pub fn gguf_dir(&self) -> PathBuf {
        self.basalt_dir.with_file_name("gguf")
    }
    /// Carpeta de un paquete según su motor (el nombre es de uno solo: lo
    /// prueba la tabla).
    fn folder(&self, pack_id: &str) -> PathBuf {
        if gguf_pack(pack_id).is_some() || gguf_vision(pack_id).is_some() {
            self.gguf_dir()
        } else {
            self.basalt_dir.clone()
        }
    }
    /// Carpeta definitiva del paquete. La de lo que hace ver a un modelo es la del modelo.
    pub fn final_dir(&self, spec: &PackSpec) -> PathBuf {
        let model = gguf_vision(&spec.pack_id).map(|(pack, _)| pack.file_stem);
        self.folder(&spec.pack_id)
            .join(model.unwrap_or(&spec.pack_id))
    }
    /// Archivo definitivo del paquete.
    pub fn final_file(&self, spec: &PackSpec) -> PathBuf {
        self.final_dir(spec).join(&spec.file)
    }
    /// Carpeta propia de la descarga a medias (con las de lo que acompaña al modelo,
    /// las ÚNICAS que se borran).
    pub fn partial_dir(&self, pack_id: &str) -> PathBuf {
        self.folder(pack_id).join(PARTIAL_DIR).join(pack_id)
    }
    /// La de un archivo: el modelo y cada cosa que lo acompaña tienen la suya.
    fn partial_of(&self, spec: &PackSpec) -> PathBuf {
        self.partial_dir(&spec.pack_id)
            .with_file_name(spec.partial_id())
    }
    fn part_file(&self, spec: &PackSpec) -> PathBuf {
        self.partial_of(spec).join(format!("{}.part", spec.file))
    }
    fn receipt_file(&self, spec: &PackSpec) -> PathBuf {
        self.partial_of(spec).join(RECEIPT_FILE)
    }
    /// Papelera propia de los modelos (T5): `<datos>/models/.trash`. Un
    /// archivo pasa por aquí ANTES de borrarse; nunca con extensión
    /// `.basalt`, para que ninguna búsqueda lo tome por un modelo.
    pub fn trash_dir(&self) -> PathBuf {
        self.basalt_dir
            .parent()
            .map(|models| models.join(TRASH_DIR))
            .unwrap_or_else(|| self.basalt_dir.join(TRASH_DIR))
    }
}

/// Carpeta de la papelera propia de los modelos (T5), dentro de `models/`.
pub const TRASH_DIR: &str = ".trash";

/// Recibo de una descarga a medias: lo que se esperaba al empezarla. Si no
/// coincide con la tabla actual (otro commit, tamaño o digest), lo
/// descargado no sirve y se descarta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PartialReceipt {
    schema: u32,
    pack_id: String,
    file: String,
    revision: String,
    size_bytes: u64,
    sha256: String,
}

impl PartialReceipt {
    fn of(spec: &PackSpec) -> Self {
        Self {
            schema: RECEIPT_SCHEMA,
            pack_id: spec.pack_id.clone(),
            file: spec.file.clone(),
            revision: spec.revision.clone(),
            size_bytes: spec.size_bytes,
            sha256: to_hex(&spec.sha256),
        }
    }
}

// ---------------------------------------------------------------------------
// Política de URLs
// ---------------------------------------------------------------------------

/// ¿El repositorio está en la tabla de conocimiento?
fn repo_in_table(owner: &str, repo: &str, file: &str) -> bool {
    VARIANTS.iter().any(|variant| match &variant.download {
        Download::BasaltPack(pack) => {
            pack.owner == owner && pack.repo == repo && file.ends_with(".basalt")
        }
        Download::Gguf(pack) => pack.owner == owner && pack.repo == repo && file.ends_with(".gguf"),
        Download::StrataInstaller { .. } => false,
    })
}

fn is_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment != "."
        && segment != ".."
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_')
}

/// Valida la URL de partida ANTES de cualquier petición. Fail-closed: una URL
/// no analizable es rechazo.
pub(crate) fn policy_block(url: &str) -> Option<UiText> {
    let parsed = match reqwest::Url::parse(url) {
        Ok(parsed) => parsed,
        Err(_) => return Some(UiText::new("source.policy.urlNotParsable")),
    };
    if parsed.scheme() != "https" {
        return Some(
            UiText::new("source.policy.notHttps").text("scheme", parsed.scheme().to_string()),
        );
    }
    if parsed.host_str() != Some(MODEL_HOST) || parsed.port().is_some() {
        return Some(
            UiText::new("source.policy.notModelHost")
                .text("host", parsed.host_str().unwrap_or("?").to_string()),
        );
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Some(UiText::new("source.policy.urlExtras"));
    }
    let segments: Vec<&str> = parsed.path().split('/').skip(1).collect();
    let [owner, repo, resolve, revision, file] = segments.as_slice() else {
        return Some(
            UiText::new("source.policy.notPinnedFile").text("path", parsed.path().to_string()),
        );
    };
    if *resolve != "resolve"
        || revision.len() != 40
        || !revision
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return Some(
            UiText::new("source.policy.notPinnedFile").text("path", parsed.path().to_string()),
        );
    }
    if !is_segment(owner) || !is_segment(repo) || !is_segment(file) {
        return Some(
            UiText::new("source.policy.pathSegments").text("path", parsed.path().to_string()),
        );
    }
    if !repo_in_table(owner, repo, file) {
        return Some(
            UiText::new("source.policy.repositoryNotListed")
                .text("owner", owner.to_string())
                .text("repo", repo.to_string()),
        );
    }
    None
}

/// ¿El host es de la red de distribución autorizada? Sufijo exacto
/// [`MODEL_REDIRECT_SUFFIX`] con etiquetas DNS válidas delante (nunca una IP,
/// nunca `cdn.hf.co.evil.test` ni `evilcdn.hf.co`).
fn redirect_host_allowed(host: &str) -> bool {
    let Some(prefix) = host.strip_suffix(MODEL_REDIRECT_SUFFIX) else {
        return false;
    };
    !prefix.is_empty()
        && prefix.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

/// Valida el destino de una redirección (relativo a la URL actual).
fn redirect_block(current: &str, location: &str) -> Result<String, UiText> {
    let base = reqwest::Url::parse(current)
        .map_err(|_| UiText::new("source.policy.currentUrlNotParsable"))?;
    let target = base.join(location).map_err(|_| {
        UiText::new("source.policy.invalidDestination").text("location", location.to_string())
    })?;
    if target.scheme() != "https" {
        return Err(
            UiText::new("source.policy.notHttps").text("scheme", target.scheme().to_string())
        );
    }
    let host = target.host_str().unwrap_or("?");
    if !redirect_host_allowed(host)
        || target.port().is_some()
        || !target.username().is_empty()
        || target.password().is_some()
    {
        return Err(UiText::new("source.policy.notModelCdn").text("host", host.to_string()));
    }
    Ok(target.to_string())
}

/// `Content-Range: bytes A-B/T` → `(A, B, T)`.
fn parse_content_range(raw: &str) -> Option<(u64, u64, u64)> {
    let rest = raw.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    Some((
        start.trim().parse().ok()?,
        end.trim().parse().ok()?,
        total.trim().parse().ok()?,
    ))
}

// ---------------------------------------------------------------------------
// Transporte HTTP (frontera inyectable para pruebas)
// ---------------------------------------------------------------------------

/// Respuesta de UNA petición (sin seguir redirecciones).
pub struct ModelResponse {
    pub status: u16,
    pub location: Option<String>,
    pub content_range: Option<String>,
    pub content_length: Option<u64>,
    pub body: Box<dyn ModelBody>,
}

/// Cuerpo leído por trozos (nunca entero en memoria).
pub trait ModelBody: Send {
    fn next_chunk(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, DownloadError>>;
}

/// Petición GET sin seguir redirecciones, con `Range: bytes=N-` opcional. La
/// política (partida y redirecciones) la aplica [`download_pack`] ANTES de
/// llamar: el transporte solo ejecuta.
pub trait ModelHttp: Send + Sync {
    fn get<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> BoxFuture<'a, Result<ModelResponse, DownloadError>>;
}

/// Transporte de producción (reqwest + TLS del sistema, la dependencia de
/// T1.3; sin redirecciones automáticas, sin proxy, sin cookies ni
/// credenciales).
pub struct HfModelHttp {
    client: reqwest::Client,
}

impl HfModelHttp {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent(USER_AGENT)
            .build()
            .expect("el cliente HTTP de descarga de modelos debe poder crearse");
        Self { client }
    }
}

impl Default for HfModelHttp {
    fn default() -> Self {
        Self::new()
    }
}

fn map_reqwest_error(error: reqwest::Error) -> DownloadError {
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

struct ReqwestBody(reqwest::Response);

impl ModelBody for ReqwestBody {
    fn next_chunk(&mut self) -> BoxFuture<'_, Result<Option<Vec<u8>>, DownloadError>> {
        Box::pin(async move {
            self.0
                .chunk()
                .await
                .map(|chunk| chunk.map(|bytes| bytes.to_vec()))
                .map_err(map_reqwest_error)
        })
    }
}

impl ModelHttp for HfModelHttp {
    fn get<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> BoxFuture<'a, Result<ModelResponse, DownloadError>> {
        Box::pin(async move {
            let mut request = self.client.get(url);
            if let Some(from) = range_from {
                request = request.header(reqwest::header::RANGE, format!("bytes={from}-"));
            }
            let response = request.send().await.map_err(map_reqwest_error)?;
            let header = |name: reqwest::header::HeaderName| {
                response
                    .headers()
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string)
            };
            Ok(ModelResponse {
                status: response.status().as_u16(),
                location: header(reqwest::header::LOCATION),
                content_range: header(reqwest::header::CONTENT_RANGE),
                content_length: response.content_length(),
                body: Box::new(ReqwestBody(response)),
            })
        })
    }
}

// ---------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------

/// Error de la descarga de un paquete de Basalt: código estable, frase llana
/// (`Display`, sin jerga: la muestra Sencillo) y detalle técnico
/// ([`Self::detail`], para Avanzado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BasaltModelDownloadError {
    /// El paquete no está en la tabla de modelos documentados.
    UnknownPack(String),
    /// La fuente exige aceptar una licencia o registrarse.
    LicenseRequired { card_url: String },
    /// Se SABE que no cabe.
    InsufficientSpace { needed_bytes: u64, free_bytes: u64 },
    /// Otra operación de motor ocupa la plaza.
    OperationInProgress(UiText),
    /// La carpeta de datos de la app no es utilizable (fuera de ámbito).
    DataFolderUnavailable(UiText),
    /// Ya hay un archivo con ese nombre que no coincide: no se toca.
    ExistingFileDiffers { path: String },
    /// La conexión terminó antes de tiempo (lo recibido se conserva).
    Incomplete { received: u64, expected: u64 },
    /// La fuente anuncia otro tamaño del publicado en la tabla.
    UnexpectedSize { expected: u64, announced: u64 },
    /// El archivo coincide con el publicado pero su cabecera no es la de un
    /// modelo de Basalt (descartado).
    HeaderInvalid(UiText),
    /// Fallo de transferencia, cancelación o verificación (códigos de
    /// T1.5A: `unreachable`, `timeout`, `cancelled`, `digestMismatch`…).
    Transfer(DownloadError),
    /// Fallo interno no clasificable.
    Internal(UiText),
}

impl BasaltModelDownloadError {
    /// Código estable (camelCase).
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownPack(_) => "unknownPack",
            Self::LicenseRequired { .. } => "licenseRequired",
            Self::InsufficientSpace { .. } => "insufficientSpace",
            Self::OperationInProgress(_) => "operationInProgress",
            Self::DataFolderUnavailable(_) => "dataFolderUnavailable",
            Self::ExistingFileDiffers { .. } => "existingFileDiffers",
            Self::Incomplete { .. } => "incomplete",
            Self::UnexpectedSize { .. } => "unexpectedSize",
            Self::HeaderInvalid(_) => "headerInvalid",
            Self::Transfer(error) => error.code(),
            Self::Internal(_) => "internal",
        }
    }

    /// ¿Lo ya descargado se conserva para continuar después?
    pub fn resumable(&self) -> bool {
        match self {
            Self::Incomplete { .. } => true,
            Self::Transfer(error) => !matches!(
                error,
                DownloadError::DigestMismatch { .. }
                    | DownloadError::TooLarge
                    | DownloadError::SourceRejected(_)
            ),
            _ => false,
        }
    }

    /// Detalle técnico (Avanzado): nunca se inventa; `None` si no hay más.
    pub fn detail(&self) -> Option<UiText> {
        match self {
            Self::UnknownPack(pack) => {
                Some(UiText::new("modelDownload.detail.unknownPack").text("pack", pack.to_string()))
            }
            Self::LicenseRequired { card_url } => Some(
                UiText::new("modelDownload.detail.licenseRequired")
                    .text("url", card_url.to_string()),
            ),
            Self::InsufficientSpace {
                needed_bytes,
                free_bytes,
            } => Some(
                UiText::new("modelDownload.detail.space")
                    .int("needed", *needed_bytes)
                    .int("margin", SPACE_MARGIN_BYTES)
                    .int("free", *free_bytes),
            ),
            Self::OperationInProgress(occupant) => {
                Some(UiText::new("modelDownload.detail.occupied").ui("occupant", occupant.clone()))
            }
            Self::DataFolderUnavailable(reason) => Some(reason.clone()),
            Self::ExistingFileDiffers { path } => Some(
                UiText::new("modelDownload.detail.existingFile").text("path", path.to_string()),
            ),
            Self::Incomplete { received, expected } => Some(
                UiText::new("modelDownload.detail.received")
                    .int("received", *received)
                    .int("expected", *expected),
            ),
            Self::UnexpectedSize {
                expected,
                announced,
            } => Some(
                UiText::new("modelDownload.detail.announced")
                    .int("announced", *announced)
                    .int("expected", *expected),
            ),
            Self::HeaderInvalid(reason) => Some(reason.clone()),
            Self::Transfer(error) => Some(error.text()),
            Self::Internal(reason) => Some(reason.clone()),
        }
    }
}

impl BasaltModelDownloadError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::UnknownPack(_) => UiText::new("modelDownload.error.unknownPack"),
            Self::LicenseRequired { .. } => UiText::new("modelDownload.error.licenseRequired"),
            Self::InsufficientSpace {
                needed_bytes,
                free_bytes,
            } => UiText::new("modelDownload.error.insufficientSpace")
                .num("needed", gb(*needed_bytes))
                .num("free", gb(*free_bytes)),
            Self::OperationInProgress(occupant) => {
                UiText::new("modelDownload.error.inProgress").ui("occupant", occupant.clone())
            }
            Self::DataFolderUnavailable(_) => UiText::new("modelDownload.error.dataFolder"),
            Self::ExistingFileDiffers { .. } => UiText::new("modelDownload.error.existingFile"),
            Self::Incomplete { .. } => UiText::new("modelDownload.error.incomplete"),
            Self::UnexpectedSize { .. } => UiText::new("modelDownload.error.unexpectedSize"),
            Self::HeaderInvalid(_) => UiText::new("modelDownload.error.headerInvalid"),
            Self::Transfer(error) => match error {
                DownloadError::Cancelled => UiText::new("modelDownload.error.cancelled"),
                DownloadError::Unreachable => UiText::new("modelDownload.error.unreachable"),
                DownloadError::Timeout => UiText::new("modelDownload.error.timeout"),
                DownloadError::RateLimited => UiText::new("modelDownload.error.rateLimited"),
                DownloadError::DigestMismatch { .. } => {
                    UiText::new("modelDownload.error.digestMismatch")
                }
                DownloadError::Io(_) => UiText::new("modelDownload.error.io"),
                DownloadError::Redirect
                | DownloadError::RedirectRejected(_)
                | DownloadError::SourceRejected(_) => {
                    UiText::new("modelDownload.error.redirectRejected")
                }
                DownloadError::HttpStatus(_) | DownloadError::TooLarge | DownloadError::Other => {
                    UiText::new("modelDownload.error.other")
                }
            },
            Self::Internal(_) => UiText::new("modelDownload.error.internal"),
        }
    }
}

impl std::fmt::Display for BasaltModelDownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for BasaltModelDownloadError {}

impl From<DownloadError> for BasaltModelDownloadError {
    fn from(error: DownloadError) -> Self {
        Self::Transfer(error)
    }
}

fn io_err(error: std::io::Error) -> BasaltModelDownloadError {
    BasaltModelDownloadError::Transfer(DownloadError::Io(UiText::literal(error.to_string())))
}

/// GB decimales (el front los escribe con un decimal).
fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1_000_000_000.0
}

// ---------------------------------------------------------------------------
// Progreso
// ---------------------------------------------------------------------------

/// Fase de la descarga.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BasaltDownloadPhase {
    /// Comprobaciones previas (destino, espacio, lo ya descargado).
    Preparing,
    /// Releyendo lo ya descargado para poder continuar.
    VerifyingPartial,
    /// Descargando.
    Downloading,
    /// Comprobando el archivo y colocándolo en su carpeta.
    FinalStretch,
    /// Terminado.
    Done,
}

/// Aviso de progreso (≤4/s).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasaltDownloadProgressDto {
    pub pack_id: String,
    pub phase: BasaltDownloadPhase,
    /// Bytes hechos en la fase (`verifyingPartial`: releídos; `downloading`:
    /// presentes en el archivo, incluidos los de antes de continuar).
    pub done_bytes: u64,
    /// Total de la fase (tamaño publicado; en `verifyingPartial`, lo ya
    /// descargado).
    pub total_bytes: u64,
    /// Bytes que ya había al empezar esta vez (0 = desde cero).
    pub resumed_from_bytes: u64,
    /// Velocidad media de ~5 s (bytes/s). 0 = todavía no calculable.
    pub speed_bytes_per_sec: u64,
    /// Tiempo restante ESTIMADO con esa velocidad (`None` = sin estimación).
    pub eta_seconds: Option<u64>,
    /// Momento de la observación (epoch ms).
    pub observed_at_ms: u64,
}

/// Medidor PURO: media móvil de velocidad y ritmo de avisos.
#[derive(Debug, Default)]
pub(crate) struct DownloadMeter {
    samples: VecDeque<(u64, u64)>,
    phase: Option<BasaltDownloadPhase>,
    last_emit_ms: Option<u64>,
}

impl DownloadMeter {
    /// Registra una muestra y decide si se avisa (cambio de fase, primera
    /// muestra o ≥250 ms desde el último aviso; `force` siempre).
    pub(crate) fn sample(
        &mut self,
        phase: BasaltDownloadPhase,
        now_ms: u64,
        done: u64,
        force: bool,
    ) -> bool {
        if self.phase != Some(phase) {
            self.phase = Some(phase);
            self.samples.clear();
            self.last_emit_ms = None;
        }
        self.samples.push_back((now_ms, done));
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now_ms.saturating_sub(*at) > SPEED_WINDOW_MS)
        {
            self.samples.pop_front();
        }
        let emit = force
            || self
                .last_emit_ms
                .is_none_or(|last| now_ms.saturating_sub(last) >= PROGRESS_MIN_INTERVAL_MS);
        if emit {
            self.last_emit_ms = Some(now_ms);
        }
        emit
    }

    /// Velocidad media de la ventana (bytes/s); 0 si el tramo es < 1 s.
    pub(crate) fn speed(&self) -> u64 {
        let (Some((t0, b0)), Some((t1, b1))) = (self.samples.front(), self.samples.back()) else {
            return 0;
        };
        let span = t1.saturating_sub(*t0);
        if span < MIN_SPEED_SPAN_MS {
            return 0;
        }
        b1.saturating_sub(*b0).saturating_mul(1000) / span
    }
}

/// Puente medidor → aviso. Implementa el observador de [`ChunkSink`].
struct Reporter<'a> {
    pack_id: &'a str,
    /// Qué parte de todo lo que se baja es este archivo.
    share: Share,
    resumed_from: AtomicU64,
    meter: Mutex<DownloadMeter>,
    clock: &'a (dyn Fn() -> u64 + Send + Sync),
    sink: &'a (dyn Fn(BasaltDownloadProgressDto) + Send + Sync),
}

/// Un archivo dentro de una descarga de varios: la cifra que se ve es la de todos.
#[derive(Debug, Clone, Copy)]
struct Share {
    /// Lo que suman los que van delante.
    before: u64,
    /// Lo que suman todos.
    whole: u64,
    /// Detrás no hay más: el final es el de verdad.
    last: bool,
}

impl Reporter<'_> {
    fn report(&self, phase: BasaltDownloadPhase, done: u64, total: u64, force: bool) {
        use BasaltDownloadPhase::{Done, FinalStretch, VerifyingPartial};
        if !self.share.last && matches!(phase, FinalStretch | Done) {
            return;
        }
        // Al releer lo que ya había, la cuenta es la de esa lectura.
        let (done, total) = if phase == VerifyingPartial {
            (done, total)
        } else {
            (self.share.before + done, self.share.whole)
        };
        let now = (self.clock)();
        let speed = {
            let mut meter = self.meter.lock().unwrap_or_else(|e| e.into_inner());
            if !meter.sample(phase, now, done, force) {
                return;
            }
            meter.speed()
        };
        let eta_seconds = (speed > 0 && matches!(phase, BasaltDownloadPhase::Downloading))
            .then(|| total.saturating_sub(done).div_ceil(speed));
        (self.sink)(BasaltDownloadProgressDto {
            pack_id: self.pack_id.to_string(),
            phase,
            done_bytes: done,
            total_bytes: total,
            resumed_from_bytes: self.resumed_from.load(Ordering::Relaxed),
            speed_bytes_per_sec: speed,
            eta_seconds,
            observed_at_ms: now,
        });
    }
}

impl ProgressObserver for Reporter<'_> {
    fn bytes_received(&self, received: u64, total: u64) {
        self.report(BasaltDownloadPhase::Downloading, received, total, false);
    }
}

// ---------------------------------------------------------------------------
// Resultado
// ---------------------------------------------------------------------------

/// Cómo terminó.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BasaltDownloadOutcome {
    /// Descargado y verificado ahora.
    Downloaded,
    /// Ya estaba en su carpeta con el tamaño publicado (no se descargó).
    AlreadyPresent,
    /// T5: descargado y verificado ahora; sustituye a una versión ANTERIOR
    /// publicada del mismo paquete que estaba en su carpeta.
    Replaced,
}

/// Informe final.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasaltDownloadReport {
    pub pack_id: String,
    pub file: String,
    /// Ruta definitiva del modelo.
    pub path: String,
    pub size_bytes: u64,
    /// SHA-256 publicado (y verificado si `outcome = downloaded`).
    pub sha256: String,
    pub outcome: BasaltDownloadOutcome,
    /// Bytes que ya había al empezar esta vez.
    pub resumed_from_bytes: u64,
    /// La fuente no admitió continuar y se empezó de cero.
    pub restarted_from_zero: bool,
    /// Bytes recibidos por la red en esta ejecución.
    pub downloaded_bytes: u64,
    /// Duración de la parte de red (ms).
    pub network_ms: u64,
    /// Velocidad media de la parte de red (bytes/s; 0 = sin red).
    pub average_bytes_per_sec: u64,
    /// Cabecera comprobada (`verified` siempre que se devuelve un informe).
    pub header_check: ModelHeaderCheck,
}

// ---------------------------------------------------------------------------
// Núcleo de la descarga
// ---------------------------------------------------------------------------

/// Contexto inyectable de una descarga.
pub struct DownloadContext<'a> {
    pub http: &'a dyn ModelHttp,
    pub paths: &'a ModelPaths,
    /// Espacio libre CONOCIDO del volumen (`None` = desconocido, no bloquea).
    pub free_bytes: Option<u64>,
    pub cancel: Option<&'a AtomicBool>,
    pub progress: &'a (dyn Fn(BasaltDownloadProgressDto) + Send + Sync),
    /// Reloj (epoch ms).
    pub clock: &'a (dyn Fn() -> u64 + Send + Sync),
    /// T5 («Actualizar a la versión publicada»): tamaños de las versiones
    /// ANTERIORES publicadas que se pueden sustituir. Vacío = nunca se
    /// sustituye nada (la descarga de siempre). Solo se sustituye un archivo
    /// con cabecera válida y uno de estos tamaños; cualquier otro sigue
    /// siendo `existingFileDiffers` y no se toca.
    pub replace_earlier: &'a [u64],
}

/// ¿El archivo del destino es una versión anterior publicada que se puede
/// sustituir? (cabecera válida + tamaño de una de ellas).
fn replaceable_earlier(spec: &PackSpec, path: &Path, len: u64, replace_earlier: &[u64]) -> bool {
    replace_earlier.contains(&len) && spec.check_header(path) == ModelHeaderCheck::Verified
}

/// Sustituye `final_file` por `part` (T5): el archivo viejo pasa a la
/// papelera propia, el nuevo ocupa su sitio y solo entonces se borra el
/// viejo. Si el paso del nuevo falla, el viejo vuelve a su sitio.
fn replace_with_part(
    paths: &ModelPaths,
    part: &Path,
    final_file: &Path,
    stamp_ms: u64,
) -> Result<(), BasaltModelDownloadError> {
    let trash = paths.trash_dir();
    std::fs::create_dir_all(&trash).map_err(io_err)?;
    let name = final_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parked = trash.join(format!("{name}.{stamp_ms}.replaced"));
    std::fs::rename(final_file, &parked).map_err(io_err)?;
    if let Err(error) = std::fs::rename(part, final_file) {
        // Se devuelve el viejo a su sitio: nada queda a medias.
        let _ = std::fs::rename(&parked, final_file);
        return Err(io_err(error));
    }
    // El viejo ya no hace falta; si no se puede borrar ahora, se retira al
    // arrancar la app (limpieza de `models/.trash`).
    let _ = super::install::remove_path_no_follow(&parked);
    Ok(())
}

/// Borra lo que haya a medias de un paquete, con lo que lo acompaña.
pub fn discard_partial(paths: &ModelPaths, pack_id: &str) -> std::io::Result<bool> {
    let companions = spec_for(pack_id).map(|spec| spec.companions);
    for companion in companions.unwrap_or_default() {
        discard_folder(&paths.partial_of(&companion))?;
    }
    discard_folder(&paths.partial_dir(pack_id))
}

/// Borra una carpeta propia de descarga a medias (sin seguir enlaces). Es el ÚNICO
/// borrado de este módulo.
fn discard_folder(dir: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(dir) {
        Ok(_) => super::install::remove_path_no_follow(dir).map(|()| true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Lo que quedó de una descarga a medias (solo lectura).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartialState {
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// El recibo es el de la versión publicada hoy: se puede continuar. Si
    /// no, al descargar de nuevo se empieza desde cero.
    pub resumable: bool,
}

/// ¿Hay algo a medias de este paquete? Mismos criterios que [`usable_partial`]
/// (sin rehacer el SHA-256), pero sin tocar nada. `None` = no hay.
pub fn partial_state(paths: &ModelPaths, pack_id: &str) -> Option<PartialState> {
    let spec = spec_for(pack_id).ok()?;
    let meta = std::fs::symlink_metadata(paths.partial_dir(pack_id)).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let done_bytes = std::fs::symlink_metadata(paths.part_file(&spec))
        .ok()
        .filter(|meta| meta.is_file())
        .map_or(0, |meta| meta.len());
    Some(PartialState {
        done_bytes,
        total_bytes: spec.size_bytes,
        resumable: receipt_matches(&spec, paths) && done_bytes > 0 && done_bytes <= spec.size_bytes,
    })
}

fn receipt_matches(spec: &PackSpec, paths: &ModelPaths) -> bool {
    std::fs::read_to_string(paths.receipt_file(spec))
        .ok()
        .and_then(|raw| serde_json::from_str::<PartialReceipt>(&raw).ok())
        .is_some_and(|receipt| receipt == PartialReceipt::of(spec))
}

/// Bytes ya descargados válidos para continuar (0 si no hay, o si el recibo
/// no coincide: en ese caso se descarta lo que había).
fn usable_partial(spec: &PackSpec, paths: &ModelPaths) -> Result<u64, BasaltModelDownloadError> {
    let dir = paths.partial_of(spec);
    if std::fs::symlink_metadata(&dir).is_err() {
        return Ok(0);
    }
    let receipt_ok = receipt_matches(spec, paths);
    let part_len = std::fs::symlink_metadata(paths.part_file(spec))
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len());
    match (receipt_ok, part_len) {
        (true, Some(len)) if len <= spec.size_bytes => Ok(len),
        _ => {
            discard_folder(&dir).map_err(io_err)?;
            Ok(0)
        }
    }
}

/// Relee lo ya descargado alimentando el SHA-256 (cancelable, con progreso).
fn rehash_prefix(
    part: &Path,
    len: u64,
    reporter: &Reporter<'_>,
    cancel: Option<&AtomicBool>,
) -> Result<Sha256, BasaltModelDownloadError> {
    let mut hasher = Sha256::new();
    let mut file = File::open(part).map_err(io_err)?;
    let mut buffer = vec![0u8; REHASH_BLOCK_BYTES];
    let mut done = 0u64;
    reporter.report(BasaltDownloadPhase::VerifyingPartial, 0, len, true);
    while done < len {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(DownloadError::Cancelled.into());
        }
        let want = (len - done).min(REHASH_BLOCK_BYTES as u64) as usize;
        let read = file.read(&mut buffer[..want]).map_err(io_err)?;
        if read == 0 {
            return Err(BasaltModelDownloadError::Internal(UiText::new(
                "modelDownload.detail.partialShrank",
            )));
        }
        hasher.update(&buffer[..read]);
        done += read as u64;
        reporter.report(
            BasaltDownloadPhase::VerifyingPartial,
            done,
            len,
            done == len,
        );
    }
    Ok(hasher)
}

/// Descarga (o continúa) un paquete con lo que lo acompaña, y lo coloca todo en su
/// carpeta definitiva. Lo que ya está no se vuelve a bajar.
pub async fn download_pack(
    spec: &PackSpec,
    ctx: &DownloadContext<'_>,
) -> Result<BasaltDownloadReport, BasaltModelDownloadError> {
    let whole = spec.total_bytes();
    if let Some(free) = ctx.free_bytes.filter(|_| !spec.companions.is_empty()) {
        // Cada archivo comprueba el suyo; antes de empezar, que quepan todos.
        let all = spec.companions.iter().chain([spec]);
        let missing: u64 = all.map(|file| missing_bytes(file, ctx.paths)).sum();
        let needed = missing + SPACE_MARGIN_BYTES;
        if missing > 0 && free < needed {
            return Err(BasaltModelDownloadError::InsufficientSpace {
                needed_bytes: needed,
                free_bytes: free,
            });
        }
    }
    let (mut before, mut bytes, mut ms) = (0, 0, 0);
    for companion in &spec.companions {
        let share = Share {
            before,
            whole,
            last: false,
        };
        let done = download_file(companion, ctx, share).await?;
        before += companion.size_bytes;
        bytes += done.downloaded_bytes;
        ms += done.network_ms;
    }
    let share = Share {
        before,
        whole,
        last: true,
    };
    let mut report = download_file(spec, ctx, share).await?;
    if bytes > 0 {
        report.downloaded_bytes += bytes;
        report.network_ms += ms;
        report.average_bytes_per_sec =
            report.downloaded_bytes.saturating_mul(1000) / report.network_ms.max(1);
        // El modelo estaba, pero algo de lo suyo se ha bajado ahora.
        if report.outcome == BasaltDownloadOutcome::AlreadyPresent {
            report.outcome = BasaltDownloadOutcome::Downloaded;
        }
    }
    Ok(report)
}

/// Lo que falta por bajar de un archivo (solo lectura).
fn missing_bytes(spec: &PackSpec, paths: &ModelPaths) -> u64 {
    if super::companions::is_whole(&paths.final_file(spec), spec.size_bytes) {
        return 0;
    }
    let part = std::fs::symlink_metadata(paths.part_file(spec)).map_or(0, |meta| meta.len());
    let usable = receipt_matches(spec, paths) && part <= spec.size_bytes;
    spec.size_bytes - if usable { part } else { 0 }
}

/// Descarga (o continúa) un archivo.
async fn download_file(
    spec: &PackSpec,
    ctx: &DownloadContext<'_>,
    share: Share,
) -> Result<BasaltDownloadReport, BasaltModelDownloadError> {
    if let Some(reason) = policy_block(&spec.url) {
        return Err(DownloadError::SourceRejected(reason).into());
    }
    if spec.gated {
        return Err(BasaltModelDownloadError::LicenseRequired {
            card_url: spec.card_url.clone(),
        });
    }
    let reporter = Reporter {
        pack_id: &spec.pack_id,
        share,
        resumed_from: AtomicU64::new(0),
        meter: Mutex::new(DownloadMeter::default()),
        clock: ctx.clock,
        sink: ctx.progress,
    };
    let size = spec.size_bytes;
    reporter.report(BasaltDownloadPhase::Preparing, 0, size, true);

    let final_file = ctx.paths.final_file(spec);
    let report = |outcome, resumed, restarted, downloaded, network_ms| BasaltDownloadReport {
        pack_id: spec.pack_id.clone(),
        file: spec.file.clone(),
        path: final_file.to_string_lossy().into_owned(),
        size_bytes: size,
        sha256: to_hex(&spec.sha256),
        outcome,
        resumed_from_bytes: resumed,
        restarted_from_zero: restarted,
        downloaded_bytes: downloaded,
        network_ms,
        average_bytes_per_sec: if network_ms == 0 {
            0
        } else {
            downloaded.saturating_mul(1000) / network_ms
        },
        header_check: ModelHeaderCheck::Verified,
    };

    // 1. Destino: nunca se sobrescribe. T5: salvo una versión ANTERIOR
    //    publicada, y solo si se pidió (`replace_earlier`).
    let mut replacing = false;
    if let Ok(meta) = std::fs::symlink_metadata(&final_file) {
        let header = spec.check_header(&final_file);
        if meta.is_file() && meta.len() == size && header == ModelHeaderCheck::Verified {
            reporter.report(BasaltDownloadPhase::Done, size, size, true);
            return Ok(report(
                BasaltDownloadOutcome::AlreadyPresent,
                0,
                false,
                0,
                0,
            ));
        }
        if !(meta.is_file()
            && replaceable_earlier(spec, &final_file, meta.len(), ctx.replace_earlier))
        {
            return Err(BasaltModelDownloadError::ExistingFileDiffers {
                path: final_file.to_string_lossy().into_owned(),
            });
        }
        replacing = true;
    }

    // 2. Ámbito de la carpeta de modelos (sin enlaces ni unidades remotas).
    let folder = ctx.paths.folder(&spec.pack_id);
    std::fs::create_dir_all(&folder).map_err(io_err)?;
    if let Some(block) = super::scope::scope_block(&folder, true) {
        return Err(BasaltModelDownloadError::DataFolderUnavailable(
            block.ui_reason(),
        ));
    }

    // 3. Lo ya descargado y el espacio que falta.
    let mut existing = usable_partial(spec, ctx.paths)?;
    let needed = size - existing + SPACE_MARGIN_BYTES;
    if let Some(free) = ctx.free_bytes
        && free < needed
    {
        return Err(BasaltModelDownloadError::InsufficientSpace {
            needed_bytes: needed,
            free_bytes: free,
        });
    }
    let partial_dir = ctx.paths.partial_of(spec);
    std::fs::create_dir_all(&partial_dir).map_err(io_err)?;
    let receipt = serde_json::to_string_pretty(&PartialReceipt::of(spec))
        .map_err(|e| BasaltModelDownloadError::Internal(UiText::literal(e.to_string())))?;
    std::fs::write(ctx.paths.receipt_file(spec), receipt).map_err(io_err)?;
    let part = ctx.paths.part_file(spec);

    // 4. Continuar: releer lo descargado para rehacer el SHA-256.
    let mut hasher = if existing > 0 {
        reporter.resumed_from.store(existing, Ordering::Relaxed);
        rehash_prefix(&part, existing, &reporter, ctx.cancel)?
    } else {
        Sha256::new()
    };
    let resumed_from = existing;
    let mut restarted = false;
    let mut downloaded = 0u64;
    let mut network_ms = 0u64;

    // 5. Red (si falta algo).
    if existing < size {
        let started = (ctx.clock)();
        let mut url = spec.url.clone();
        let mut redirects = 0usize;
        let mut range = (existing > 0).then_some(existing);
        let mut response = loop {
            let response = ctx.http.get(&url, range).await?;
            match response.status {
                301 | 302 | 303 | 307 | 308 => {
                    if redirects >= MAX_MODEL_REDIRECTS {
                        return Err(DownloadError::Redirect.into());
                    }
                    let location = response
                        .location
                        .as_deref()
                        .ok_or(DownloadError::Redirect)?;
                    url =
                        redirect_block(&url, location).map_err(DownloadError::RedirectRejected)?;
                    redirects += 1;
                }
                401 | 403 => {
                    return Err(BasaltModelDownloadError::LicenseRequired {
                        card_url: spec.card_url.clone(),
                    });
                }
                429 => return Err(DownloadError::RateLimited.into()),
                206 if range.is_some() => {
                    let expected = (existing, size - 1, size);
                    if response
                        .content_range
                        .as_deref()
                        .and_then(parse_content_range)
                        == Some(expected)
                    {
                        break response;
                    }
                    // Tramo distinto del pedido: se empieza de cero (nunca se
                    // mezclan bytes de tramos distintos).
                    restarted = true;
                    existing = 0;
                    hasher = Sha256::new();
                    reporter.resumed_from.store(0, Ordering::Relaxed);
                    range = None;
                    url = spec.url.clone();
                    redirects = 0;
                }
                416 if range.is_some() => {
                    restarted = true;
                    existing = 0;
                    hasher = Sha256::new();
                    reporter.resumed_from.store(0, Ordering::Relaxed);
                    range = None;
                    url = spec.url.clone();
                    redirects = 0;
                }
                200 => {
                    if range.is_some() {
                        // La fuente ignoró el tramo: el cuerpo es el archivo
                        // entero, se empieza de cero con él.
                        restarted = true;
                        existing = 0;
                        hasher = Sha256::new();
                        reporter.resumed_from.store(0, Ordering::Relaxed);
                    }
                    break response;
                }
                status => return Err(DownloadError::HttpStatus(status).into()),
            }
        };
        if let Some(announced) = response.content_length
            && announced != size - existing
        {
            return Err(BasaltModelDownloadError::UnexpectedSize {
                expected: size - existing,
                announced: announced + existing,
            });
        }
        let file = if existing == 0 {
            File::create(&part).map_err(io_err)?
        } else {
            OpenOptions::new()
                .append(true)
                .open(&part)
                .map_err(io_err)?
        };
        let mut sink = ChunkSink::resuming(
            file,
            hasher,
            existing,
            size,
            Some(&reporter as &dyn ProgressObserver),
            ctx.cancel,
        );
        let result = async {
            while let Some(chunk) = response.body.next_chunk().await? {
                sink.write_chunk(&chunk)?;
            }
            Ok::<(), DownloadError>(())
        }
        .await;
        downloaded = sink.written() - existing;
        network_ms = (ctx.clock)().saturating_sub(started);
        result?;
        if sink.written() < size {
            return Err(BasaltModelDownloadError::Incomplete {
                received: sink.written(),
                expected: size,
            });
        }
        reporter.report(BasaltDownloadPhase::FinalStretch, size, size, true);
        if let Err(error) = sink.finish(spec.sha256) {
            discard_folder(&partial_dir).map_err(io_err)?;
            return Err(error.into());
        }
    } else {
        reporter.report(BasaltDownloadPhase::FinalStretch, size, size, true);
        let computed = hasher.finalize();
        if computed.as_slice() != spec.sha256 {
            discard_folder(&partial_dir).map_err(io_err)?;
            return Err(DownloadError::DigestMismatch {
                expected: format!("sha256:{}", to_hex(&spec.sha256)),
                computed: format!("sha256:{}", to_hex(&computed)),
            }
            .into());
        }
    }

    // 6. Cabecera del modelo (defensa adicional al SHA-256).
    let header = spec.check_header(&part);
    if header != ModelHeaderCheck::Verified {
        discard_folder(&partial_dir).map_err(io_err)?;
        return Err(BasaltModelDownloadError::HeaderInvalid(
            UiText::new("modelDownload.detail.header").text("result", format!("{:?}", header)),
        ));
    }

    // 7. Paso atómico a la carpeta definitiva (mismo volumen) sin
    //    sobrescribir nunca.
    let final_dir = ctx.paths.final_dir(spec);
    std::fs::create_dir_all(&final_dir).map_err(io_err)?;
    match std::fs::symlink_metadata(&final_file) {
        // T5: se vuelve a comprobar justo antes de sustituir (lo que hay
        // tiene que seguir siendo una versión anterior publicada).
        Ok(meta)
            if replacing
                && meta.is_file()
                && replaceable_earlier(spec, &final_file, meta.len(), ctx.replace_earlier) =>
        {
            replace_with_part(ctx.paths, &part, &final_file, (ctx.clock)())?;
        }
        Ok(_) => {
            return Err(BasaltModelDownloadError::ExistingFileDiffers {
                path: final_file.to_string_lossy().into_owned(),
            });
        }
        Err(_) => {
            replacing = false;
            std::fs::rename(&part, &final_file).map_err(io_err)?;
        }
    }
    discard_folder(&partial_dir).map_err(io_err)?;
    reporter.report(BasaltDownloadPhase::Done, size, size, true);
    Ok(report(
        if replacing {
            BasaltDownloadOutcome::Replaced
        } else {
            BasaltDownloadOutcome::Downloaded
        },
        resumed_from,
        restarted,
        downloaded,
        network_ms,
    ))
}

// ---------------------------------------------------------------------------
// Gestor de la descarga en curso (una a la vez; plaza compartida)
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct ActiveJob {
    pack_id: String,
    started_at_ms: u64,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<BasaltDownloadProgressDto>>>,
}

/// Gestor de la descarga de modelos de Basalt.
#[derive(Debug)]
pub struct BasaltModelDownloadManager {
    job: Mutex<Option<ActiveJob>>,
    gate: Arc<OperationGate>,
}

/// Plaza reservada; la libera su `Drop` (también ante pánico).
#[derive(Debug)]
pub struct BasaltDownloadGuard<'a> {
    manager: &'a BasaltModelDownloadManager,
    pub cancel: Arc<AtomicBool>,
    pub progress: Arc<Mutex<Option<BasaltDownloadProgressDto>>>,
}

impl Drop for BasaltDownloadGuard<'_> {
    fn drop(&mut self) {
        *self.manager.lock() = None;
        self.manager.gate.release();
    }
}

/// Estado (remontaje de la interfaz).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasaltDownloadStatusDto {
    pub in_progress: bool,
    pub pack_id: Option<String>,
    pub started_at_ms: Option<u64>,
    pub progress: Option<BasaltDownloadProgressDto>,
}

impl BasaltModelDownloadManager {
    /// Gestor sobre la plaza compartida. En la compilación experimental no se
    /// registra (mismo criterio que los comandos IPC).
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn new(gate: Arc<OperationGate>) -> Self {
        Self {
            job: Mutex::new(None),
            gate,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<ActiveJob>> {
        self.job.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reserva la plaza propia y la compartida.
    pub fn begin(
        &self,
        pack_id: &str,
        started_at_ms: u64,
    ) -> Result<BasaltDownloadGuard<'_>, BasaltModelDownloadError> {
        let mut job = self.lock();
        if job.is_some() {
            return Err(BasaltModelDownloadError::OperationInProgress(
                OperationKind::BasaltModel.label(),
            ));
        }
        self.gate
            .try_acquire(OperationKind::BasaltModel)
            .map_err(|occupant| BasaltModelDownloadError::OperationInProgress(occupant.label()))?;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(None));
        *job = Some(ActiveJob {
            pack_id: pack_id.to_string(),
            started_at_ms,
            cancel: Arc::clone(&cancel),
            progress: Arc::clone(&progress),
        });
        Ok(BasaltDownloadGuard {
            manager: self,
            cancel,
            progress,
        })
    }

    /// Pide detener la descarga en curso (`false` si no había ninguna).
    pub fn cancel(&self) -> bool {
        match &*self.lock() {
            Some(job) => {
                job.cancel.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// ¿Hay una descarga en curso?
    pub fn busy(&self) -> bool {
        self.lock().is_some()
    }

    pub fn status(&self) -> BasaltDownloadStatusDto {
        match &*self.lock() {
            None => BasaltDownloadStatusDto {
                in_progress: false,
                pack_id: None,
                started_at_ms: None,
                progress: None,
            },
            Some(job) => BasaltDownloadStatusDto {
                in_progress: true,
                pack_id: Some(job.pack_id.clone()),
                started_at_ms: Some(job.started_at_ms),
                progress: job.progress.lock().ok().and_then(|p| p.clone()),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Comandos IPC (la interfaz solo envía el nombre del paquete)
// ---------------------------------------------------------------------------

/// Error IPC: código estable + frase llana + detalle técnico + si lo
/// descargado se conserva.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasaltDownloadCommandError {
    pub code: String,
    pub message: UiText,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<UiText>,
    pub resumable: bool,
}

impl From<BasaltModelDownloadError> for BasaltDownloadCommandError {
    fn from(error: BasaltModelDownloadError) -> Self {
        Self {
            code: error.code().to_string(),
            message: error.text(),
            detail: error.detail(),
            resumable: error.resumable(),
        }
    }
}

/// `<datos locales de la app>/models/basalt` (la misma raíz que escanea
/// `guided_models_scan`), comprobada contra el ámbito autorizado.
pub(crate) fn app_model_paths(
    app: &tauri::AppHandle,
) -> Result<ModelPaths, BasaltModelDownloadError> {
    use tauri::Manager;
    let base = app.path().app_local_data_dir().map_err(|error| {
        BasaltModelDownloadError::DataFolderUnavailable(UiText::literal(error.to_string()))
    })?;
    if let Some(block) = super::scope::scope_block(&base, true) {
        return Err(BasaltModelDownloadError::DataFolderUnavailable(
            block.ui_reason(),
        ));
    }
    Ok(ModelPaths {
        basalt_dir: base.join("models").join("basalt"),
    })
}

fn spec_for(pack_id: &str) -> Result<PackSpec, BasaltModelDownloadError> {
    basalt_pack(pack_id)
        .and_then(PackSpec::from_table)
        .or_else(|| gguf_pack(pack_id).and_then(PackSpec::from_gguf))
        .or_else(|| gguf_vision(pack_id).and_then(|(pack, own)| PackSpec::from_vision(pack, own)))
        .ok_or_else(|| BasaltModelDownloadError::UnknownPack(pack_id.to_string()))
}

/// Comando IPC: descarga (o continúa) un paquete de la tabla.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn basalt_model_download(
    app: tauri::AppHandle,
    manager: tauri::State<'_, BasaltModelDownloadManager>,
    pack_id: String,
    on_progress: tauri::ipc::Channel<BasaltDownloadProgressDto>,
) -> Result<BasaltDownloadReport, BasaltDownloadCommandError> {
    let spec = spec_for(&pack_id)?;
    let paths = app_model_paths(&app)?;
    let guard = manager.begin(&pack_id, super::basalt::now_ms())?;
    let downloads = tauri::Manager::state::<super::model_downloads::ModelDownloadsState>(&app);
    downloads.started();
    let free_bytes = {
        let dir = paths.basalt_dir.clone();
        tauri::async_runtime::spawn_blocking(move || {
            crate::system::real::probe_volume_at(&dir).free_bytes
        })
        .await
        .ok()
        .flatten()
    };
    let snapshot = Arc::clone(&guard.progress);
    let progress = move |dto: BasaltDownloadProgressDto| {
        if let Ok(mut last) = snapshot.lock() {
            *last = Some(dto.clone());
        }
        // Un canal muerto no detiene la descarga (el remontaje recupera el
        // estado con `basalt_model_download_status`).
        let _ = on_progress.send(dto);
    };
    let clock = super::basalt::now_ms;
    let http = HfModelHttp::new();
    let ctx = DownloadContext {
        http: &http,
        paths: &paths,
        free_bytes,
        cancel: Some(&guard.cancel),
        progress: &progress,
        clock: &clock,
        replace_earlier: &[],
    };
    let result = download_pack(&spec, &ctx).await;
    // Antes de liberar la plaza: la interfaz nunca ve «ni en curso ni
    // terminada».
    downloads.finished(
        super::model_downloads::DownloadTargetDto::pack(&pack_id),
        result
            .as_ref()
            .err()
            .map(|error| (error.code(), error.text())),
        super::basalt::now_ms(),
    );
    drop(guard);
    result.map_err(BasaltDownloadCommandError::from)
}

/// Comando IPC: detiene la descarga en curso (conserva lo descargado).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn basalt_model_download_cancel(manager: tauri::State<'_, BasaltModelDownloadManager>) -> bool {
    manager.cancel()
}

/// Comando IPC: estado de la descarga en curso.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn basalt_model_download_status(
    manager: tauri::State<'_, BasaltModelDownloadManager>,
) -> BasaltDownloadStatusDto {
    manager.status()
}

/// Comando IPC: descarta lo descargado a medias de un paquete (solo su
/// carpeta `.partial/<paquete>/`). Rechazado si hay una descarga en curso.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn basalt_model_download_discard(
    app: tauri::AppHandle,
    manager: tauri::State<'_, BasaltModelDownloadManager>,
    pack_id: String,
) -> Result<bool, BasaltDownloadCommandError> {
    let spec = spec_for(&pack_id)?;
    if manager.busy() {
        return Err(BasaltModelDownloadError::OperationInProgress(
            OperationKind::BasaltModel.label(),
        )
        .into());
    }
    let paths = app_model_paths(&app)?;
    discard_partial(&paths, &spec.pack_id)
        .map_err(|error| BasaltDownloadCommandError::from(io_err(error)))
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("source.policy.notModelHost", &[("host", ParamKind::Text)]),
    UiCode::new("source.policy.urlExtras", &[]),
    UiCode::new("source.policy.notPinnedFile", &[("path", ParamKind::Text)]),
    UiCode::new("source.policy.pathSegments", &[("path", ParamKind::Text)]),
    UiCode::new(
        "source.policy.repositoryNotListed",
        &[("owner", ParamKind::Text), ("repo", ParamKind::Text)],
    ),
    UiCode::new("source.policy.currentUrlNotParsable", &[]),
    UiCode::new("source.policy.notModelCdn", &[("host", ParamKind::Text)]),
    UiCode::new(
        "modelDownload.detail.unknownPack",
        &[("pack", ParamKind::Text)],
    ),
    UiCode::new(
        "modelDownload.detail.licenseRequired",
        &[("url", ParamKind::Text)],
    ),
    UiCode::new(
        "modelDownload.detail.space",
        &[
            ("needed", ParamKind::Int),
            ("margin", ParamKind::Int),
            ("free", ParamKind::Int),
        ],
    ),
    UiCode::new(
        "modelDownload.detail.occupied",
        &[("occupant", ParamKind::UiText)],
    ),
    UiCode::new(
        "modelDownload.detail.existingFile",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "modelDownload.detail.received",
        &[("received", ParamKind::Int), ("expected", ParamKind::Int)],
    ),
    UiCode::new(
        "modelDownload.detail.announced",
        &[("announced", ParamKind::Int), ("expected", ParamKind::Int)],
    ),
    UiCode::new("modelDownload.error.unknownPack", &[]),
    UiCode::new("modelDownload.error.licenseRequired", &[]),
    UiCode::new(
        "modelDownload.error.insufficientSpace",
        &[("needed", ParamKind::Number), ("free", ParamKind::Number)],
    ),
    UiCode::new(
        "modelDownload.error.inProgress",
        &[("occupant", ParamKind::UiText)],
    ),
    UiCode::new("modelDownload.error.dataFolder", &[]),
    UiCode::new("modelDownload.error.existingFile", &[]),
    UiCode::new("modelDownload.error.incomplete", &[]),
    UiCode::new("modelDownload.error.unexpectedSize", &[]),
    UiCode::new("modelDownload.error.headerInvalid", &[]),
    UiCode::new("modelDownload.error.cancelled", &[]),
    UiCode::new("modelDownload.error.unreachable", &[]),
    UiCode::new("modelDownload.error.timeout", &[]),
    UiCode::new("modelDownload.error.rateLimited", &[]),
    UiCode::new("modelDownload.error.digestMismatch", &[]),
    UiCode::new("modelDownload.error.io", &[]),
    UiCode::new("modelDownload.error.redirectRejected", &[]),
    UiCode::new("modelDownload.error.other", &[]),
    UiCode::new("modelDownload.error.internal", &[]),
    UiCode::new("modelDownload.detail.partialShrank", &[]),
    UiCode::new(
        "modelDownload.detail.header",
        &[("result", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests;
