//! Instalación y desinstalación de paquetes oficiales de motor (T1.5A).
//!
//! # Qué es
//!
//! Instala el paquete recomendado para este equipo en la carpeta de datos
//! LOCAL de la app (`app_local_data_dir()` de Tauri; en Windows, la carpeta
//! Local —nunca Roaming—), bajo `engines/<engine-id>/<versión>/`, con
//! verificación de integridad y desinstalación limpia.
//!
//! T1.5A: la instalación en sí (descarga, extracción, recibo y rename) NO
//! ejecuta NINGÚN programa. T1.5B —flujo continuo—: al terminar la
//! instalación, la preparación del entorno Python de las dependencias
//! `appManaged` empieza SOLA como fases más de la MISMA operación
//! ([`super::prepare`]): ahí SÍ se ejecutan el Python base del equipo (crear
//! la `.venv`) y el pip de la venv (instalar `requirements.txt` y
//! verificarla), SIEMPRE por la capa de procesos (`crate::processes::task`:
//! Job Object kill-on-close, captura de stdout/stderr, sin shell, plazos
//! acotados y cancelación colaborativa). Un fallo de preparación NO deshace
//! la instalación: se declara en el informe (`preparation`) y el botón
//! «Preparar» de «Instalaciones locales» la reintenta.
//!
//! T1.7A —Strata—: la instalación del Terminal incluye UNA verificación
//! post-extracción (reproducida de `install.ps1` de la release): el comando
//! documentado `strata update --check --no-engine --feed <carpeta>` se
//! ejecuta con el runtime incluido del paquete POR LA CAPA DE PROCESOS
//! (misma frontera inyectable [`super::prepare::TaskRunner`]) antes de
//! escribir el recibo: si la verificación del canal firmado falla, NO se
//! instala nada (contrato de `install.ps1`). El MOTOR de Strata nunca se
//! ejecuta en la instalación (su preparación —`strata update`— es la acción
//! «Preparar», ver [`super::prepare`]). La preparación continua de T1.5B
//! NO se ejecuta para Strata (su manifiesto no declara dependencias
//! `appManaged` de Python: el Terminal trae su propio runtime).
//!
//! # Flujo de instalación (cada paso rechaza antes de escribir)
//!
//! 1. **Resolución** (solo lectura): motor del registro (funcional, con
//!    fuente oficial y manifiesto) + release CONSERVADA del catálogo (T1.3)
//!    con la versión pedida + paquete recomendado por el evaluador
//!    (T1.4A/T1.4B/T1.4C, revalidado con los mismos insumos que
//!    `engine_compatibility`). La instalación solo procede si el estado
//!    GLOBAL del paquete recomendado es `compatible` y la fuente publica su
//!    digest sha256: **no existe «instalar sin verificar»** en esta fase.
//! 2. **Descarga** ([`super::download`]): el asset recomendado, con la URL
//!    construida desde la fuente tipada y contrastada EXACTAMENTE contra la
//!    `browser_download_url` publicada (si no coincide, no se descarga
//!    nada). SHA-256 en streaming contra el digest del catálogo: si no
//!    coincide, se borra TODO lo descargado y se declara el error.
//! 3. **Extracción segura** ([`super::extract`]) en una carpeta de
//!    preparación (mismo volumen que el destino): rutas de entrada
//!    validadas, enlaces prohibidos, tope anti-archive-desmedido. El
//!    entrypoint declarado por el manifiesto debe existir tras extraer
//!    (fail-closed: el paquete contiene lo que el manifiesto declara).
//!    T1.5A (corrección del fallo real de validación manual, 2026-12-10):
//!    los paquetes oficiales de Basalt envuelven su contenido en UNA
//!    carpeta raíz con el nombre del paquete (evidencia: `tar -tf` sobre
//!    `basalt-v0.7.2-windows-x64.zip` y `basalt-v0.7.0-windows-x64.zip`,
//!    ejecutable en `<raíz>/bin/basalt.exe` en ambos; la estructura NO
//!    cambió entre versiones). El manifiesto declara el entrypoint
//!    relativo al CONTENIDO, así que si la carga tiene una sola entrada de
//!    primer nivel —un directorio— que contiene el entrypoint, esa carpeta
//!    era el envoltorio y se achata (sus hijos suben a la carga; la carpeta
//!    vacía se retira). Sin esto, un paquete correcto fallaba con
//!    `entrypointMissing`.
//!    T1.5A (corrección del fallo INTERMITENTE, 2026-12-10): la validación
//!    manual observó el fallo dos veces con `entrypointMissing` y un éxito
//!    sin cambiar nada (Defender activo). Causa: la comprobación usaba
//!    `Path::is_file()`, que devuelve `false` para CUALQUIER error del
//!    sistema —no solo «no existe»—: con el antivirus escaneando el .exe
//!    recién escrito, la comprobación informaba «no existe» de forma
//!    intermitente. Los ficheros de la extracción ya están CERRADOS antes
//!    de comprobar ([`super::extract`] suelta cada `File` al terminar cada
//!    entrada; la descarga cierra el archivo antes de extraer): la carrera
//!    es del sistema, no del módulo. La comprobación ahora distingue
//!    «no existe» (`NotFound` → `entrypointMissing`) de «no se pudo
//!    comprobar» (reintentos acotados → `entrypointCheckFailed` con el
//!    error real del sistema).
//! 3b. **Verificación post-extracción de Strata (T1.7A)**: entre la
//!    comprobación del entrypoint y el recibo, el canal firmado de la
//!    release se comprueba con el Terminal recién extraído (comando
//!    documentado bajo supervisor; ver la cabecera). Cualquier resultado
//!    distinto de éxito detiene la instalación: no se publica nada.
//! 4. **Recibo + paso atómico**: el recibo de instalación se escribe DENTRO
//!    de la carga extraída ANTES del rename (consistencia ante fallos: o no
//!    hay nada, o hay carga + recibo juntos); el rename al destino final es
//!    atómico dentro del mismo volumen, con reintentos acotados para los
//!    errores transitorios del sistema de archivos (el antivirus también
//!    puede bloquearlo de forma transitoria). Si el destino ya existe
//!    (carrera o reinstallación), se rechaza: nunca se sobrescribe una
//!    instalación.
//! 5. **Registro**: la instalación aparece en «Instalaciones locales»
//!    ([`super::discovery`] consume los recibos con la procedencia
//!    `appInstallation`) y es desinstalable (solo las hechas por la app).
//! 6. **Preparación (T1.5B, flujo continuo)**: la preparación del entorno
//!    Python de las dependencias `appManaged` empieza sola (fases
//!    `preparingVenv` → `preparingRequirements` → `preparingVerify` en el
//!    mismo canal). Ver [`super::prepare`]: solo instalaciones CON recibo de
//!    la app, Python base del sondeo de T1.4C, ejecución por la capa de
//!    procesos y verificación final (T1.4C repetida + `pip check`).
//!
//! # Seguridad (reglas de esta capa)
//!
//! - **El frontend solo envía `engineId` + `version`**: la URL, el nombre del
//!   asset, el digest, el tipo de archive y la ruta de instalación los
//!   resuelve Rust desde el catálogo conservado, el manifiesto y la fuente
//!   tipada. La interfaz jamás aporta URLs, rutas ni nombres de archivo.
//! - **Destino fijo**: `app_local_data_dir()/engines/` lo fija el backend;
//!   no se piden permisos de administrador y las instalaciones existentes del
//!   usuario (p. ej. `C:\IA-Local\Engines`) NO se tocan.
//! - **Ámbito endurecido** ([`super::scope`]): la raíz de instalación se
//!    comprueba contra la política compartida (rutas locales, sin UNC ni
//!    unidades remotas, sin puntos de reanálisis) antes de escribir.
//! - **Recibos validados fail-closed**: esquema desconocido, identificadores
//!    o rutas inválidas → aviso declarado, nunca se actúa sobre ellos. La
//!    desinstalación valida ESTRUCTURALMENTE la ruta del recibo (debe ser
//!    `<raíz>/<motor>/<versión>` con motor y versión válidos) antes de
//!    borrar: un recibo corrupto no puede dirigir un borrado fuera.
//! - **El motor nunca se ejecuta en la instalación**: la verificación es de
//!    bytes (digest) y de forma (entrypoint existe); ejecutar el motor
//!    pertenece al supervisor (capa `processes`). Única excepción (T1.7A,
//!    Strata): la verificación post-extracción ejecuta el runtime INCLUIDO
//!    del Terminal con su comando documentado, SIEMPRE por la capa de
//!    procesos —no el motor, sino el actualizador del propio paquete—.
//!
//! # Límites (acotamiento deliberado)
//!
//! Descarga: lo recibido NUNCA puede superar el tamaño PUBLICADO por la
//! fuente (`sizeExceeded`); la fuente debe publicar tamaño (sin él, no se
//! instala) y rige un tope absoluto de 2 GiB
//! ([`super::download::MAX_ABSOLUTE_DOWNLOAD_BYTES`]) como red de seguridad.
//! Antes de descargar se comprueba el espacio en disco del volumen de
//! destino contra la estimación declarada (3× el tamaño publicado): si no
//! cabe, `insufficientSpace`. Extracción: los de [`super::extract`]. Listado
//! de recibos (descubrimiento/desinstalación): [`MAX_ENGINE_DIRS`] motores ×
//! [`MAX_VERSION_DIRS`] versiones × [`MAX_RECEIPTS`] recibos, con
//! [`MAX_RECEIPT_BYTES`] por recibo. Superar un límite se declara como aviso,
//! nunca se oculta.
//!
//! # Concurrencia, progreso y cancelación (T1.5A, corrección)
//!
//! - **Una sola instalación a la vez**: una segunda instalación concurrente
//!   se rechaza con `installInProgress` (no se encolan ni sustituyen).
//! - **Progreso**: [`InstallProgressBridge`] notifica fases
//!   (descarga → extracción → verificación) y bytes recibidos por
//!   `tauri::ipc::Channel` con ritmo limitado a ≤4 actualizaciones/s
//!   ([`ProgressThrottle`]); nunca se inventan porcentajes (los bytes son
//!   reales). [`engine_install_status`] expone la instantánea para el
//!   remontaje de la interfaz.
//! - **Cancelación colaborativa**: `engine_install_cancel` activa el token
//!   que la descarga (entre chunks) y la extracción (entre entradas)
//!   consultan; cancelar aborta con `cancelled`, borra la preparación y
//!   libera la plaza. Nunca se publica una instalación cancelada (la
//!   cancelación se comprueba también antes del rename atómico).
//! - **Limpieza al arrancar**: los restos de `.staging/` y `.trash/` de
//!   ejecuciones anteriores se borran al inicio de la app
//!   ([`cleanup_startup_leftovers`], solo dentro de esas carpetas, sin
//!   seguir nunca enlaces/puntos de reanálisis).
//! - **Desinstalación segura**: primero se comprueba que la instalación no
//!   está en uso (supervisor o perfiles guardados → `inUse`); después se
//!   RENOMBRA a `engines/.trash/<id>` y solo entonces se borra
//!   ([`remove_path_no_follow`], sin seguir enlaces).
//!
//! # Limitaciones declaradas
//!
//! - Un fallo del sistema entre el rename y el cierre de la app no deja
//!    estados parciales (el recibo viaja con la carga), pero una CAÍDA
//!    durante la descarga/extracción deja la carpeta de preparación como
//!    basura: se limpia al ARRANQUE de la siguiente ejecución
//!    ([`cleanup_startup_leftovers`]; durante la ejecución en curso no hay
//!    limpieza automática por edad).
//! - La carrera entre la comprobación de «ya instalado» y el rename la gana
//!    el rename (atómico): la segunda instalación concurrente de la misma
//!    versión falla con `alreadyInstalled`; nunca queda una instalación
//!    parcial visible en el destino final.
//! - La cancelación es COLABORATIVA: se recoge entre chunks (descarga) y
//!    entre entradas (extracción); una lectura en espera no se interrumpe
//!    (el stall ya lo acota el timeout de lectura del transporte).
//! - Si la interfaz se DESMONTA durante una instalación, el informe final
//!    de esa invocación se pierde (el canal viejo ya no tiene oyente): el
//!    remontaje recupera el estado con [`engine_install_status`] y la
//!    instalación aparece en «Instalaciones locales» al reescanear.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use super::catalog::{CatalogAsset, CatalogCache, CatalogRelease};
use super::download::{
    AssetDownloadRequest, AssetDownloadTransport, DownloadError, GithubAssetDownloadTransport,
    MAX_ABSOLUTE_DOWNLOAD_BYTES, ProgressObserver, parse_digest,
};
use super::extract::{self, ExtractError};
use super::llama::LlamaProfileStore;
use super::manifest::{ArchiveKind, EngineManifest, ManifestPackage, PinnedLibrary, glob_matches};
// T1.7A: la verificación post-extracción de Strata ejecuta el comando
// documentado por la capa de procesos (frontera inyectable `TaskRunner`,
// misma que la preparación de T1.5B).
use super::prepare::{RealTaskRunner, TaskRunner};
use super::registry::{EngineId, EngineRegistry, EngineSource};
use super::requirements::{PackageStatus, evaluate_release};
use super::scope::scope_block;
use super::store::ProfileStore;
use super::strata;
use super::strata_service::StrataProfileStore;
use super::system_facts::{GpuMemoryKind, SystemFacts};
use crate::processes::{
    SpawnOptions, Supervisor, SupervisorState, SupervisorStatus, TaskRequest, TaskResult,
};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Rutas y constantes del instalador
// ---------------------------------------------------------------------------

/// Subcarpeta de la carpeta de datos local de la app donde viven las
/// instalaciones hechas por la app.
pub const ENGINES_DIR_NAME: &str = "engines";
/// Subcarpeta de preparación (mismo volumen que el destino: el rename final
/// es atómico). Oculta por delante del punto.
const STAGING_DIR_NAME: &str = ".staging";
/// Subcarpeta de la papelera de desinstalación (T1.5A): una instalación se
/// renombra aquí ANTES de borrarse (nunca se borra de golpe). Los restos de
/// ejecuciones anteriores se limpian al arrancar la app. Oculta por delante
/// del punto; misma política de no seguir enlaces que `.staging`.
pub const TRASH_DIR_NAME: &str = ".trash";
/// Factor de la estimación DECLARADA de espacio en disco: 5× el tamaño
/// publicado del paquete (descarga + carga extraída + margen). Es una
/// estimación conservadora, no una medida: se compara con el espacio libre
/// del volumen de destino (hecho de T1.4B) antes de descargar. Hasta T11 era 3,
/// que se queda corto con el llama.cpp para AMD: baja 0,6 GB y ocupa 2,1.
const DISK_SPACE_FACTOR: u64 = 5;
/// Nombre del archivo de recibo dentro de cada instalación.
pub const RECEIPT_FILE_NAME: &str = ".forjalai-install.json";
/// Esquema del recibo (versión entera; un esquema desconocido se declara).
pub const RECEIPT_SCHEMA_VERSION: u32 = 1;
/// Tamaño máximo leído de un recibo (64 KiB; acotamiento declarado).
const MAX_RECEIPT_BYTES: u64 = 64 * 1024;
/// Motores (directorios de primer nivel) máximos listados por escaneo.
const MAX_ENGINE_DIRS: usize = 32;
/// Versiones (directorios de segundo nivel) máximas por motor.
const MAX_VERSION_DIRS: usize = 32;
/// Recibos máximos listados por escaneo.
const MAX_RECEIPTS: usize = 256;
/// Longitud máxima de una versión como componente de ruta.
const MAX_VERSION_LEN: usize = 64;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// `<base>/engines`: raíz de las instalaciones hechas por la app.
pub fn engines_root(base: &Path) -> PathBuf {
    base.join(ENGINES_DIR_NAME)
}

/// `<raíz>/<engine-id>/<versión>`: destino final de una instalación.
pub fn installation_dir(engines_root: &Path, engine_id: &str, version: &str) -> PathBuf {
    engines_root.join(engine_id).join(version)
}

/// Política de versión como componente de ruta: ASCII
/// `[A-Za-z0-9.-]`, empieza y termina por alfanumérico (Windows descarta
/// puntos/espacios finales de los nombres), no `.`/`..`, acotada. Las
/// versiones reales llegan del catálogo ya ANALIZADAS (`parse_version`);
/// esta política es defensa en profundidad contra entradas arbitrarias del
/// IPC.
fn is_valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= MAX_VERSION_LEN
        && version != "."
        && version != ".."
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && version
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && version
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------------------
// Recibo de instalación
// ---------------------------------------------------------------------------

/// Recibo serializado de una instalación: lo que se escribe en disco y lo
/// que lee el descubrimiento.
///
/// Validación fail-closed al leer ([`scan_receipts`]): campos desconocidos
/// (`deny_unknown_fields`), esquema distinto del admitido, identificadores o
/// rutas inválidas → aviso declarado y el recibo se omite (nunca se actúa
/// sobre un recibo corrupto).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredReceipt {
    /// Esquema del recibo.
    pub schema_version: u32,
    /// Motor instalado.
    pub engine_id: String,
    /// Versión instalada.
    pub version: String,
    /// Identificador estable de la instalación.
    pub installation_id: String,
    /// Ruta de la instalación.
    pub install_dir: String,
    /// Entrypoint relativo del paquete.
    pub entrypoint: String,
    /// Propietario del repositorio oficial.
    pub source_owner: String,
    /// Repositorio del motor.
    pub source_repo: String,
    /// Identificador de la release publicada.
    pub release_id: u64,
    /// Tag de la release publicada.
    pub release_tag: String,
    /// Identificador del asset en la fuente.
    pub asset_id: u64,
    /// Nombre del asset publicado.
    pub asset_name: String,
    /// Digest sha256 verificado.
    pub digest: String,
    /// Bytes descargados.
    pub size_bytes: u64,
    /// Los otros paquetes de la misma release extraídos en la misma carpeta
    /// (ver `companions` del manifiesto). Ausente = el paquete iba solo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<ReceiptCompanion>,
    /// Epoch ms de la instalación.
    pub installed_at_ms: u64,
}

/// Paquete compañero dentro del recibo: mismos datos que el principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptCompanion {
    pub asset_id: u64,
    pub asset_name: String,
    /// Digest sha256 verificado.
    pub digest: String,
    /// Bytes descargados.
    pub size_bytes: u64,
}

impl StoredReceipt {
    /// Ruta absoluta del entrypoint declarado, o `None` si no es una ruta
    /// relativa segura (recibo corrupto: fail-closed, nunca se usa).
    ///
    /// Se construye componente a componente: el resultado usa los
    /// separadores canónicos de la plataforma (el entrypoint del manifiesto
    /// usa `/`, pero la ruta publicada debe ser la normalizada).
    pub fn exe_path(&self) -> Option<PathBuf> {
        let entrypoint = Path::new(&self.entrypoint);
        if !entrypoint.is_relative() || entrypoint.components().count() == 0 {
            return None;
        }
        let mut path = PathBuf::from(&self.install_dir);
        for component in entrypoint.components() {
            let name = component.as_os_str().to_string_lossy();
            if name == "." || name == ".." || name.contains(':') {
                return None;
            }
            path.push(component.as_os_str());
        }
        Some(path)
    }
}

/// Aviso del escaneo de recibos (parcial, no fatal): un recibo ilegible o
/// inválido no impide reportar los demás.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptWarning {
    /// Código estable (camelCase): `receiptUnreadable`, `receiptInvalid`,
    /// `receiptLimitReached`.
    pub code: String,
    /// Mensaje legible en español.
    pub message: UiText,
    /// Ruta a la que es atribuible el aviso, cuando la hay.
    pub path: Option<String>,
}

/// Resultado del escaneo acotado de recibos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReceiptScan {
    /// Recibos válidos encontrados (orden determinista).
    pub receipts: Vec<StoredReceipt>,
    /// Avisos parciales (no descartan recibos válidos).
    pub warnings: Vec<ReceiptWarning>,
}

// ---------------------------------------------------------------------------
// Errores del instalador
// ---------------------------------------------------------------------------

/// Error de la instalación/desinstalación, con código estable y mensaje
/// legible en español. Los errores de descarga ([`super::download`]) y de
/// extracción ([`super::extract`]) se anidan conservando SUS propios códigos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    /// La versión pedida no es un componente de ruta válido.
    InvalidVersion,
    /// El registro no conoce el motor (o su identificador no es válido).
    UnknownEngine(String),
    /// El motor no es instalable: integración planificada, sin fuente
    /// oficial verificada o sin manifiesto de paquetes.
    EngineNotInstallable(UiText),
    /// El catálogo conservado no tiene ninguna release con esa versión.
    ReleaseNotFound(String),
    /// El paquete recomendado no es `compatible` con este equipo (o no hay
    /// recomendado): la instalación no procede.
    NotCompatible(UiText),
    /// La fuente no publica digest sha256 para el paquete: sin digest
    /// verifiable no se instala (no existe «instalar sin verificar»).
    DigestMissing,
    /// El digest publicado no tiene la forma reconocida (`sha256:<64 hex>`).
    DigestInvalid(String),
    /// La fuente no publica el tamaño del paquete: sin tamaño publicado no se
    /// puede acotar la descarga ni estimar el espacio en disco, así que no se
    /// instala (igual que sin digest: no existe «instalar a ciegas»).
    SizeMissing,
    /// El espacio libre del volumen de destino no alcanza para la estimación
    /// declarada (5× el tamaño del paquete): la instalación no procede.
    InsufficientSpace(UiText),
    /// El asset recomendado no cruza con el manifiesto (glob, tipo de
    /// archive o extensión del nombre).
    PackageMismatch(UiText),
    /// La URL de descarga publicada no coincide con la forma esperada a
    /// partir de la fuente tipada (o la fuente no permite construirla).
    SourceRejected(UiText),
    /// Ya existe una instalación de esa versión: no se sobrescribe.
    AlreadyInstalled,
    /// El motor recién bajado no ve la tarjeta de este equipo (T11). No se ha
    /// cambiado nada: lo que hubiera instalado sigue igual.
    CardNotSeen,
    /// Ya hay OTRA operación de motor en curso: esta app hace UNA sola
    /// operación a la vez (instalación o preparación: plaza compartida
    /// [`super::operation`]; no se encolan ni se sustituyen). El parámetro
    /// describe honestamente qué ocupa la plaza (lo leen los mensajes de
    /// rechazo). Contrato T1.5A conservado: el código estable sigue siendo
    /// `installInProgress`.
    InstallInProgress(UiText),
    /// La instalación fue cancelada por el usuario (token de cancelación
    /// activado): la preparación se limpió y no se publicó nada.
    Cancelled,
    /// El paquete extraído no contiene el entrypoint declarado por el
    /// manifiesto: fail-closed, se descarta la carga. `found` lleva las
    /// entradas de primer nivel de la carga (diagnóstico del modo avanzado:
    /// qué se encontró realmente). T1.5A (corrección): el envoltorio de
    /// carpeta raíz única ya se achata antes de verificar (ver cabecera),
    /// así que este error significa que el paquete NO tiene la forma
    /// declarada.
    EntrypointMissing {
        entrypoint: String,
        found: Vec<String>,
    },
    /// El entrypoint declarado por el manifiesto NO PUDO comprobarse tras
    /// extraer: el sistema de archivos devolvió un error (típicamente el
    /// antivirus retiene el .exe recién escrito) y los reintentos acotados
    /// no fueron suficientes. NO significa que falte —significa que no se
    /// pudo comprobar—: se descarta la carga por seguridad (fail-closed).
    /// `reason` lleva el error REAL del sistema y `found` las entradas de
    /// primer nivel de la carga (diagnóstico del modo avanzado). T1.5A
    /// (corrección del fallo INTERMITENTE de la validación manual): el fallo
    /// original confundía «no se pudo comprobar» con «no existe» y reportaba
    /// `entrypointMissing` de forma intermitente.
    EntrypointCheckFailed {
        entrypoint: String,
        reason: UiText,
        found: Vec<String>,
    },
    /// La raíz de instalación queda fuera del ámbito autorizado.
    OutsideScope(UiText),
    /// Fallo de almacenamiento (preparación, rename, recibo, borrado).
    Storage(UiText),
    /// No existe ninguna instalación hecha por la app con ese identificador.
    InstallationNotFound(String),
    /// La instalación está EN USO: el supervisor ejecuta un motor de esa
    /// carpeta o un perfil guardado apunta a ella. El mensaje detalla qué
    /// la usa (qué perfil, sin modificar los perfiles).
    InUse(UiText),
    /// Fallo interno no clasificable de las fases de resolución (la tarea de
    /// sondeo del equipo o la de dependencias no pudo completarse: el
    /// runtime se está apagando…). Nunca representa un veredicto de
    /// compatibilidad ni un fallo de red.
    Internal(UiText),
    /// Fallo de la descarga (network, tamaño, digest…).
    Download(DownloadError),
    /// Fallo de la extracción segura.
    Extract(ExtractError),
    /// Fallo de la extracción segura con el diagnóstico del modo avanzado
    /// (T1.5A, corrección del fallo INTERMITENTE): las primeras entradas de
    /// primer nivel de la carga extraídas antes del fallo. El código estable
    /// es el del fallo de extracción anidado (la interfaz conserva su frase
    /// llana por código; el modo avanzado lee el diagnóstico del mensaje).
    ExtractDiagnosed {
        error: Box<ExtractError>,
        found: Vec<String>,
    },
    /// Strata (T1.7A): la verificación post-extracción del canal firmado de
    /// la release FALLÓ con el Terminal recién extraído (comando documentado
    /// bajo supervisor): NO se instaló nada (contrato reproducido de
    /// `install.ps1`: «the release folder's signed feed could not be
    /// verified, so nothing was installed»). `exit_code` es el código del
    /// actualizador (0 hecho, 5 rechazado, 6 fallido, 7 hay un motor
    /// sirviendo, 130 detenido — UPDATES.md—) y `detail` lleva la salida
    /// acotada (el mensaje llano lo compone
    /// [`super::strata::feed_check_exit_failure`]).
    StrataFeedCheckFailed { exit_code: u32, detail: UiText },
    /// Strata (T1.7A): la verificación post-extracción NO PUDO completarse
    /// (plazo agotado, lanzamiento fallido o runtime declarado ausente): NO
    /// se instaló nada. `reason` declara el motivo real (nunca se oculta).
    StrataFeedCheckIncomplete { reason: UiText },
}

impl InstallError {
    /// Código estable (camelCase) para que la interfaz diferencie el fallo.
    pub fn code(&self) -> String {
        match self {
            Self::InvalidVersion => "invalidVersion".to_string(),
            Self::UnknownEngine(_) => "unknownEngine".to_string(),
            Self::EngineNotInstallable(_) => "engineNotInstallable".to_string(),
            Self::ReleaseNotFound(_) => "releaseNotFound".to_string(),
            Self::NotCompatible(_) => "notCompatible".to_string(),
            Self::DigestMissing => "digestMissing".to_string(),
            Self::DigestInvalid(_) => "digestInvalid".to_string(),
            Self::SizeMissing => "sizeMissing".to_string(),
            Self::InsufficientSpace(_) => "insufficientSpace".to_string(),
            Self::PackageMismatch(_) => "packageMismatch".to_string(),
            Self::SourceRejected(_) => "sourceRejected".to_string(),
            Self::AlreadyInstalled => "alreadyInstalled".to_string(),
            Self::CardNotSeen => "cardNotSeen".to_string(),
            Self::InstallInProgress(_) => "installInProgress".to_string(),
            Self::Cancelled => "cancelled".to_string(),
            Self::EntrypointMissing { .. } => "entrypointMissing".to_string(),
            Self::EntrypointCheckFailed { .. } => "entrypointCheckFailed".to_string(),
            Self::OutsideScope(_) => "outsideScope".to_string(),
            Self::Storage(_) => "storageError".to_string(),
            Self::InstallationNotFound(_) => "installationNotFound".to_string(),
            Self::InUse(_) => "inUse".to_string(),
            Self::Internal(_) => "internalError".to_string(),
            Self::Download(error) => error.code().to_string(),
            Self::Extract(error) => error.code().to_string(),
            Self::ExtractDiagnosed { error, .. } => error.code().to_string(),
            Self::StrataFeedCheckFailed { .. } => "strataFeedCheckFailed".to_string(),
            Self::StrataFeedCheckIncomplete { .. } => "strataFeedCheckIncomplete".to_string(),
        }
    }
}

impl InstallError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::InvalidVersion => UiText::new("install.error.invalidVersion"),
            Self::UnknownEngine(id) => {
                UiText::new("install.error.unknownEngine").text("id", id.to_string())
            }
            Self::EngineNotInstallable(reason) => reason.clone(),
            Self::ReleaseNotFound(version) => {
                UiText::new("install.error.releaseNotFound").text("version", version.to_string())
            }
            Self::NotCompatible(detail) => {
                UiText::new("install.error.notCompatible").ui("detail", detail.clone())
            }
            Self::DigestMissing => UiText::new("install.error.digestMissing"),
            Self::DigestInvalid(digest) => {
                UiText::new("install.error.digestInvalid").text("digest", digest.to_string())
            }
            Self::SizeMissing => UiText::new("install.error.sizeMissing"),
            Self::InsufficientSpace(detail) => {
                UiText::new("install.error.insufficientSpace").ui("detail", detail.clone())
            }
            Self::PackageMismatch(reason) => {
                UiText::new("install.error.packageMismatch").ui("reason", reason.clone())
            }
            Self::SourceRejected(reason) => {
                UiText::new("install.error.sourceRejected").ui("reason", reason.clone())
            }
            Self::AlreadyInstalled => UiText::new("install.error.alreadyInstalled"),
            Self::CardNotSeen => UiText::new("install.error.cardNotSeen"),
            Self::InstallInProgress(occupant) => {
                UiText::new("install.error.inProgress").ui("occupant", occupant.clone())
            }
            Self::Cancelled => UiText::new("install.error.cancelled"),
            Self::EntrypointMissing { entrypoint, found } => {
                UiText::new("install.error.entrypointMissing")
                    .text("entrypoint", entrypoint.to_string())
                    .ui(
                        "contents",
                        found_list_detail(found, "install.contents.found"),
                    )
            }
            Self::EntrypointCheckFailed {
                entrypoint,
                reason,
                found,
            } => UiText::new("install.error.entrypointCheckFailed")
                .text("entrypoint", entrypoint.to_string())
                .ui("reason", reason.clone())
                .ui(
                    "contents",
                    found_list_detail(found, "install.contents.found"),
                ),
            Self::OutsideScope(reason) => {
                UiText::new("install.error.outsideScope").ui("reason", reason.clone())
            }
            Self::Storage(reason) => {
                UiText::new("install.error.storage").ui("reason", reason.clone())
            }
            Self::InstallationNotFound(id) => {
                UiText::new("install.error.notFound").text("id", id.to_string())
            }
            Self::InUse(detail) => UiText::new("install.error.inUse").ui("detail", detail.clone()),
            Self::Internal(reason) => {
                UiText::new("install.error.internal").ui("reason", reason.clone())
            }
            Self::Download(error) => error.text(),
            Self::Extract(error) => error.text(),
            Self::ExtractDiagnosed { error, found } => {
                UiText::new("install.error.extractDiagnosed")
                    .ui("error", error.text())
                    .ui(
                        "contents",
                        found_list_detail(found, "install.contents.extracted"),
                    )
            }
            // Strata (T1.7A): la frase llana la compone el conocimiento
            // documentado (códigos de UPDATES.md); el detalle técnico (la
            // salida acotada) viaja en `detail`. El contrato con
            // `install.ps1` es explícito: no se instaló NADA.
            Self::StrataFeedCheckFailed { exit_code, detail } => {
                let phrase = strata::feed_check_exit_failure(*exit_code)
                    // Código fuera del mapa documentado: se declara el
                    // código (nunca se inventa un diagnóstico).
                    .unwrap_or_else(|| UiText::new("strata.feed.unexpected"));
                UiText::new("install.error.feedCheckFailed")
                    .ui("phrase", phrase)
                    .ui("detail", detail.clone())
            }
            Self::StrataFeedCheckIncomplete { reason } => {
                UiText::new("install.error.feedCheckIncomplete").ui("reason", reason.clone())
            }
        }
    }
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for InstallError {}

impl From<DownloadError> for InstallError {
    fn from(error: DownloadError) -> Self {
        Self::Download(error)
    }
}

impl From<ExtractError> for InstallError {
    fn from(error: ExtractError) -> Self {
        Self::Extract(error)
    }
}

fn storage_error(error: std::io::Error) -> InstallError {
    InstallError::Storage(UiText::literal(error.to_string()))
}

// ---------------------------------------------------------------------------
// Errores transitorios del sistema de archivos (T1.5A, corrección del
// fallo INTERMITENTE de la validación manual)
// ---------------------------------------------------------------------------
//
// El fallo intermitente observado en la validación manual (instalar Basalt
// 0.7.2: dos fallos con `entrypointMissing` y un éxito sin cambiar nada) se
// debe a que la comprobación del entrypoint usaba `Path::is_file()`, que
// devuelve `false` para CUALQUIER error del sistema (no solo para «no
// existe»): con el antivirus activo, el .exe recién escrito puede estar
// retenido un instante y la comprobación informaba «no existe».
//
/// Intentos de las DOS operaciones del paso final que el sistema puede
/// bloquear de forma TRANSITORIA tras escribir el paquete: comprobar el
/// entrypoint y renombrar staging → destino final. CINCO intentos con
/// esperas cortas ([`FS_RETRY_DELAY`]): ~3 s de espera en total.
const FS_RETRY_ATTEMPTS: usize = 5;
/// Espera entre intentos de una operación con reintentos (750 ms × 4
/// esperas = 3 s en total entre el primer y el último intento).
const FS_RETRY_DELAY: Duration = Duration::from_millis(750);

/// ¿Es un error del sistema de archivos que otro proceso puede provocar de
/// forma TRANSITORIA? En Windows el antivirus (Defender) escanea el .exe
/// recién escrito y puede retenerlo un instante: `ACCESS_DENIED` (Rust lo
/// mapea a `PermissionDenied`) y los códigos de compartición
/// `SHARING_VIOLATION` (32) y `LOCK_VIOLATION` (33), que Rust deja sin
/// mapear (quedan `Uncategorized` con su código crudo). Este es el
/// mecanismo del fallo INTERMITENTE: la comprobación devolvía «no existe»
/// cuando en realidad era «no se pudo comprobar».
fn is_transient_fs_error(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::PermissionDenied {
        return true;
    }
    #[cfg(windows)]
    {
        // ERROR_SHARING_VIOLATION (32) y ERROR_LOCK_VIOLATION (33): otro
        // proceso (típicamente el antivirus) retiene el fichero.
        matches!(error.raw_os_error(), Some(32) | Some(33))
    }
    #[cfg(not(windows))]
    {
        let _ = error;
        false
    }
}

/// Política de reintentos para los errores transitorios del sistema de
/// archivos (T1.5A, corrección del fallo INTERMITENTE): intentos acotados
/// con espera corta. La de producción son [`FS_RETRY_ATTEMPTS`] intentos con
/// [`FS_RETRY_DELAY`] de espera; las pruebas inyectan esperas nulas para no
/// esperar de más (mismos intentos, sin esperas reales).
#[derive(Debug, Clone)]
pub(crate) struct FsRetryPolicy {
    /// Número de intentos (>= 1).
    pub attempts: usize,
    /// Espera entre intentos.
    pub delay: Duration,
}

impl Default for FsRetryPolicy {
    fn default() -> Self {
        Self {
            attempts: FS_RETRY_ATTEMPTS,
            delay: FS_RETRY_DELAY,
        }
    }
}

impl FsRetryPolicy {
    /// Política instantánea para pruebas deterministas.
    fn instant() -> Self {
        Self {
            attempts: FS_RETRY_ATTEMPTS,
            delay: Duration::ZERO,
        }
    }
}

/// Sistema de archivos de la fase final: las DOS operaciones que el sistema
/// (típicamente el antivirus) puede bloquear de forma TRANSITORIA tras
/// escribir el paquete — comprobar el entrypoint y el rename al destino
/// final—. La implementación de producción ([`RealFinalStageFs`]) usa
/// `std::fs`; las pruebas inyectan un doble que falla N veces de forma
/// transitoria y luego funciona (mismo patrón de frontera inyectable que
/// `download::AssetDownloadTransport` y `catalog::ReleaseTransport`).
pub(crate) trait FinalStageFs: Send + Sync {
    /// Metadata de una ruta del paso final (o el error REAL del sistema).
    fn metadata(&self, path: &Path) -> std::io::Result<std::fs::Metadata>;
    /// Rename atómico del staging al destino final (mismo volumen).
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()>;
}

/// Implementación de producción: `std::fs` directo.
struct RealFinalStageFs;

impl FinalStageFs for RealFinalStageFs {
    fn metadata(&self, path: &Path) -> std::io::Result<std::fs::Metadata> {
        std::fs::metadata(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::rename(from, to)
    }
}

/// Metadata de una ruta con reintentos acotados para los errores
/// TRANSITORIOS del sistema de archivos (T1.5A, corrección del fallo
/// INTERMITENTE): el antivirus puede retener un instante el fichero o el
/// directorio recién escrito. `NotFound` y los errores no transitorios se
/// devuelven de inmediato (reintentarlos no ayudaría); los transitorios se
/// reintentan hasta [`FsRetryPolicy::attempts`] veces y, si persisten, se
/// devuelve el último error REAL del sistema.
fn metadata_with_retries(
    fs: &dyn FinalStageFs,
    path: &Path,
    policy: &FsRetryPolicy,
) -> std::io::Result<std::fs::Metadata> {
    let attempts = policy.attempts.max(1);
    let mut last_error: Option<std::io::Error> = None;
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(policy.delay);
        }
        match fs.metadata(path) {
            Ok(metadata) => return Ok(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(error),
            Err(error) if is_transient_fs_error(&error) => {
                last_error = Some(error);
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::Other, "la ruta no se pudo comprobar")
    }))
}

/// Rechazo `entrypointMissing` con el diagnóstico de primer nivel de la
/// carga (el entrypoint no existe o no es un fichero regular).
fn entrypoint_missing(payload: &Path, entrypoint: &str) -> InstallError {
    InstallError::EntrypointMissing {
        entrypoint: entrypoint.to_string(),
        found: top_level_names(payload),
    }
}

/// Comprueba el entrypoint declarado tras extraer (T1.5A, corrección del
/// fallo INTERMITENTE). Distingue —el fallo original los confundía porque
/// `Path::is_file()` devuelve `false` para CUALQUIER error, no solo para
/// «no existe»—:
///
/// - «No existe» (`NotFound`; o comprobación posible que no es un fichero
///   regular): el paquete NO contiene lo que el manifiesto declara →
///   `entrypointMissing` (con diagnóstico de primer nivel). Definitivo: no
///   se reintenta.
/// - «Existe, pero no se pudo comprobar» con error TRANSITORIO (el
///   antivirus puede retener el .exe recién escrito): se reintenta hasta
///   [`FsRetryPolicy::attempts`] veces con espera corta; si persiste →
///   `entrypointCheckFailed` con el error REAL del sistema.
/// - «Existe, pero no se pudo comprobar» con error NO transitorio: no tiene
///   sentido reintentarlo → `entrypointCheckFailed` de inmediato.
///
/// En todos los casos de «no se pudo comprobar» NO se afirma que falte
/// (fail-closed: se descarta la carga por seguridad).
///
/// Los ficheros de la extracción ya están CERRADOS cuando esto se ejecuta
/// ([`super::extract`] suelta cada `File` al terminar la copia de cada
/// entrada): la carrera no es de este módulo, es del sistema (antivirus).
fn check_entrypoint(
    fs: &dyn FinalStageFs,
    payload: &Path,
    entrypoint: &str,
    policy: &FsRetryPolicy,
) -> Result<(), InstallError> {
    let entrypoint_path = payload.join(entrypoint);
    match metadata_with_retries(fs, &entrypoint_path, policy) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        // Comprobación posible y no es un fichero regular: definitivo.
        Ok(_) => Err(entrypoint_missing(payload, entrypoint)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(entrypoint_missing(payload, entrypoint))
        }
        // «Existe, pero no se pudo comprobar» (transitorio persistente o
        // error no transitorio): NO se afirma que falte; se declara con el
        // error REAL del sistema (fail-closed: se descarta la carga).
        Err(error) => Err(InstallError::EntrypointCheckFailed {
            entrypoint: entrypoint.to_string(),
            reason: UiText::literal(error.to_string()),
            found: top_level_names(payload),
        }),
    }
}

/// Renombre final staging → destino con reintentos acotados para los
/// errores TRANSITORIOS (T1.5A, corrección del fallo INTERMITENTE): Windows
/// puede bloquearlo de forma transitoria (el antivirus retiene un fichero
/// de la carga recién escrita). Los errores que no son transitorios (p. ej.
/// el destino ya existe) se devuelven de inmediato: el llamador los
/// distingue (`alreadyInstalled` o almacenamiento).
fn rename_with_retries(
    fs: &dyn FinalStageFs,
    from: &Path,
    to: &Path,
    policy: &FsRetryPolicy,
) -> std::io::Result<()> {
    let attempts = policy.attempts.max(1);
    let mut last_error: Option<std::io::Error> = None;
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(policy.delay);
        }
        match fs.rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if is_transient_fs_error(&error) => {
                last_error = Some(error);
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    // Reintentos agotados con errores transitorios: el último error REAL.
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            "el rename final no se pudo completar",
        )
    }))
}

// ---------------------------------------------------------------------------
// Informes (serializados hacia el frontend en camelCase)
// ---------------------------------------------------------------------------

/// Informe de una instalación completada (lo que la interfaz anuncia).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    pub engine_id: String,
    pub version: String,
    pub installation_id: String,
    /// Ruta de la instalación (`<raíz>/<motor>/<versión>`).
    pub install_dir: String,
    /// Ruta al ejecutable (entrypoint del paquete, verificado contra la carga).
    pub exe_path: String,
    pub asset_id: u64,
    pub asset_name: String,
    pub release_tag: String,
    /// Digest sha256 publicado por la fuente y verificado contra el paquete.
    pub digest: String,
    /// Bytes descargados (verificados por digest).
    pub size_bytes: u64,
    pub installed_at_ms: u64,
    /// T1.5B — Resultado de la preparación del entorno Python (flujo
    /// continuo: la preparación es fase más de la MISMA operación). `None` =
    /// el motor no declara dependencias `appManaged` de Python: no había nada
    /// que preparar (declarado, nunca simulado). La instalación SIEMPRE
    /// existe cuando este informe se devuelve: un fallo de preparación NO
    /// deshace la instalación (se declara en el resultado y el botón
    /// «Preparar» de «Instalaciones locales» la reintenta).
    pub preparation: Option<PreparationOutcome>,
}

/// Resultado de la preparación del entorno Python dentro de una instalación
/// (T1.5B, flujo continuo). Discriminador `status` (camelCase):
/// - `ready`: preparación completada Y «Lista para usarse» (todas las
///   comprobaciones de T1.4C `satisfied`).
/// - `prepared`: entorno Python preparado (venv + requirements + `pip check`
///   OK) pero faltan componentes `userAction` (p. ej. las bibliotecas CUDA):
///   se declara cuántos faltan, nunca se afirma «lista» sobre lo que no se
///   verificó.
/// - `failed`: la preparación falló (la instalación existe; el código estable
///   y el mensaje permiten diferenciar el fallo; «Preparar» la reintenta).
/// - `cancelled`: la preparación fue cancelada (la instalación existe).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PreparationOutcome {
    Ready {
        /// Informe de la preparación completada (verificación final
        /// incluida).
        report: super::prepare::PrepareReport,
    },
    Prepared {
        /// Informe de la preparación completada (faltan componentes
        /// `userAction`: se declaran en `report.dependencies`).
        report: super::prepare::PrepareReport,
    },
    Failed {
        /// Código estable del fallo de preparación ([`super::prepare::PrepareError::code`]).
        code: String,
        /// Mensaje legible en español.
        message: UiText,
    },
    Cancelled {
        /// Mensaje legible (la instalación sigue existiendo).
        message: UiText,
    },
}

impl InstallReport {
    fn from_receipt(receipt: &StoredReceipt) -> Self {
        Self {
            engine_id: receipt.engine_id.clone(),
            version: receipt.version.clone(),
            installation_id: receipt.installation_id.clone(),
            install_dir: receipt.install_dir.clone(),
            // El recibo se escribió con el entrypoint validado; si algún día
            // no lo fuera, la ruta se declara vacía (la instalación existe,
            // la ruta no es afirmable).
            exe_path: receipt
                .exe_path()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            asset_id: receipt.asset_id,
            asset_name: receipt.asset_name.clone(),
            release_tag: receipt.release_tag.clone(),
            digest: receipt.digest.clone(),
            size_bytes: receipt.size_bytes,
            installed_at_ms: receipt.installed_at_ms,
            // T1.5B — La preparación (flujo continuo) se fija DESPUÉS de
            // publicada la instalación y el recibo: aquí todavía no hay
            // resultado que declarar.
            preparation: None,
        }
    }
}

/// Informe de una desinstalación completada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallReport {
    pub installation_id: String,
    pub engine_id: String,
    pub version: String,
    /// Ruta que se eliminó (estructuralmente validada antes de borrar).
    pub install_dir: String,
    pub removed_at_ms: u64,
}

// ---------------------------------------------------------------------------
// Progreso, cancelación y concurrencia (T1.5A, corrección)
// ---------------------------------------------------------------------------

/// Fase de una instalación en curso (lo que ve la interfaz). Códigos
/// estables (camelCase): `downloading`, `extracting`, `verifying` y —desde
/// T1.5B, flujo continuo— `creatingEnvironment`, `installingPackages` y
/// `verifyingEnvironment` (la preparación del entorno Python como fases más
/// de la MISMA operación; los códigos son los DEL PROPIO módulo de
/// preparación —una sola convención—: ver [`super::prepare`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InstallPhase {
    /// Descarga verificada en curso (bytes recibidos: los reporta el
    /// transporte de descarga entre chunk y chunk).
    Downloading,
    /// Extracción segura del paquete en la carpeta de preparación.
    Extracting,
    /// Verificación final (entrypoint + recibo) y rename atómico al
    /// destino.
    Verifying,
    /// T1.5B — Creación (o conservación de la completa) de la `.venv` con el
    /// Python base detectado del equipo (mismo código que la fase del módulo
    /// de preparación).
    CreatingEnvironment,
    /// T1.5B — Instalación de `requirements.txt` en la venv (`pip install`).
    InstallingPackages,
    /// T1.5B — Verificación final de la preparación (`pip check` + repetición
    /// de la comprobación de dependencias de T1.4C).
    VerifyingEnvironment,
}

/// Actualización de progreso de la instalación (DTO del
/// `tauri::ipc::Channel` de la invocación y de la instantánea de
/// `engine_install_status`). Durante la descarga: bytes recibidos/total —
/// datos REALES, jamás porcentajes inventados—. Durante la instalación de
/// los paquetes (T1.5B): conteo «X de Y» SOLO cuando la salida REAL de pip
/// permite contarlo (`None` = sin dato). En el resto de fases: solo la fase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgressDto {
    pub phase: InstallPhase,
    /// Bytes recibidos durante la descarga (`None` en otras fases).
    pub received_bytes: Option<u64>,
    /// Bytes totales del paquete durante la descarga (tope efectivo;
    /// `None` en otras fases).
    pub total_bytes: Option<u64>,
    /// T1.5B — Paquetes directos fijados ya recogidos por pip durante la
    /// fase `installingPackages` (`None` = sin dato o fuera de esa fase).
    pub packages_collected: Option<u32>,
    /// T1.5B — Total de paquetes directos fijados en `requirements.txt`
    /// (`None` = sin dato: nunca se inventan números).
    pub packages_total: Option<u32>,
}

/// Estado de la instalación en curso (lo que devuelve
/// `engine_install_status`): la interfaz lo usa para recuperar el estado
/// en un remontaje (qué motor/versión se está instalando + último
/// progreso conocido) y para ofrecer la cancelación.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallStatusDto {
    /// Hay una instalación en curso.
    pub in_progress: bool,
    /// Motor de la instalación en curso.
    pub engine_id: Option<String>,
    /// Versión de la instalación en curso.
    pub version: Option<String>,
    /// Inicio de la instalación en curso (epoch ms).
    pub started_at_ms: Option<u64>,
    /// Último progreso conocido de la instalación en curso (fase + bytes):
    /// permite recuperar el estado sin esperar al siguiente evento del
    /// canal.
    pub progress: Option<InstallProgressDto>,
}

/// Ritmo máximo de las actualizaciones de bytes de progreso: ≤4 por
/// segundo (una cada 250 ms). Los cambios de fase NO se limitan (son
/// pocos por instalación y no deben retrasarse).
const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(250);

/// Limitador de ritmo de las actualizaciones de progreso (testeable: el
/// intervalo es inyectable). Conserva el instante de la última emisión y
/// solo admite la siguiente cuando ha transcurrido al menos
/// `min_interval`.
pub struct ProgressThrottle {
    last: Option<Instant>,
    min_interval: Duration,
}

impl ProgressThrottle {
    /// Limitador al ritmo de producción (≤4 actualizaciones/s).
    pub fn new() -> Self {
        Self::with_interval(PROGRESS_MIN_INTERVAL)
    }

    /// Limitador con intervalo inyectable (las pruebas usan intervalos
    /// pequeños para verificar el ritmo sin esperar segundos).
    pub fn with_interval(min_interval: Duration) -> Self {
        Self {
            last: None,
            min_interval,
        }
    }

    /// ¿Se puede emitir ahora? La primera vez siempre sí; después, solo si
    /// ha transcurrido `min_interval` desde la última emisión admitida.
    pub fn allow(&mut self) -> bool {
        match self.last {
            None => {
                self.last = Some(Instant::now());
                true
            }
            Some(last) => {
                if last.elapsed() >= self.min_interval {
                    self.last = Some(Instant::now());
                    true
                } else {
                    false
                }
            }
        }
    }
}

impl Default for ProgressThrottle {
    fn default() -> Self {
        Self::new()
    }
}

/// Puente de progreso de una instalación: recibe los eventos del
/// instalador (fases + bytes de descarga vía [`ProgressObserver`]) y los
/// reparte a sus consumidores: el canal IPC de la invocación (las bytes se
/// limitan a ≤4/s con [`ProgressThrottle`]; las fases se emiten siempre) y
/// la instantánea del [`InstallManager`] (para el remontaje de la
/// interfaz).
///
/// `Send + Sync + 'static`: puede viajar a la fase bloqueante (extracción)
/// y compartirse entre el bucle de descarga y el manager.
pub struct InstallProgressBridge {
    channel: Option<tauri::ipc::Channel<InstallProgressDto>>,
    snapshot: Arc<Mutex<Option<InstallProgressDto>>>,
    throttle: Mutex<ProgressThrottle>,
}

impl InstallProgressBridge {
    /// Puente de una invocación: `channel` es el `tauri::ipc::Channel` de
    /// `engine_install` (`None` en pruebas sin interfaz); `snapshot` es la
    /// instantánea compartida del trabajo del [`InstallManager`].
    pub fn new(
        channel: Option<tauri::ipc::Channel<InstallProgressDto>>,
        snapshot: Arc<Mutex<Option<InstallProgressDto>>>,
    ) -> Self {
        Self {
            channel,
            snapshot,
            throttle: Mutex::new(ProgressThrottle::new()),
        }
    }

    /// Este puente como observador de progreso de la descarga.
    pub fn as_observer(&self) -> &dyn ProgressObserver {
        self
    }

    /// Notifica un cambio de fase (siempre se emite: son pocos por
    /// instalación y no deben retrasarse por la limitación de bytes).
    pub fn phase(&self, phase: InstallPhase) {
        self.record(InstallProgressDto {
            phase,
            received_bytes: None,
            total_bytes: None,
            packages_collected: None,
            packages_total: None,
        });
    }

    /// Registra progreso con fase Y conteo de paquetes (T1.5B: lo usa el
    /// observador del flujo continuo con los códigos de fase del módulo de
    /// preparación).
    fn record_with_counts(&self, phase: InstallPhase, collected: u32, total: u32) {
        self.record(InstallProgressDto {
            phase,
            received_bytes: None,
            total_bytes: None,
            packages_collected: Some(collected),
            packages_total: Some(total),
        });
    }

    /// Registra progreso: instantánea (siempre) + canal (limitado para
    /// bytes, libre para fases — ver callers).
    fn record(&self, dto: InstallProgressDto) {
        if let Ok(mut snapshot) = self.snapshot.lock() {
            *snapshot = Some(dto.clone());
        }
        if let Some(channel) = &self.channel {
            // Un canal cerrado/muerto NO es un error que detenga la
            // instalación: la interfaz ya no escucha (un remontaje
            // recupera el estado con `engine_install_status`).
            let _ = channel.send(dto);
        }
    }
}

impl ProgressObserver for InstallProgressBridge {
    fn bytes_received(&self, received: u64, total: u64) {
        // Limitación de bytes: ≤4 actualizaciones/s (la primera siempre se
        // emite). Un canal muerto no detiene la descarga.
        let emit = {
            let mut throttle = self.throttle.lock().unwrap_or_else(|e| e.into_inner());
            throttle.allow()
        };
        if !emit {
            return;
        }
        self.record(InstallProgressDto {
            phase: InstallPhase::Downloading,
            received_bytes: Some(received),
            total_bytes: Some(total),
            packages_collected: None,
            packages_total: None,
        });
    }
}

/// Trabajo de instalación en curso (identidad + cancelación + instantánea
/// de progreso compartida con el puente).
#[derive(Debug)]
struct ActiveInstallJob {
    engine_id: String,
    version: String,
    started_at_ms: u64,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<InstallProgressDto>>>,
}

/// Plaza reservada de una instalación en curso (lo recibe la tarea de
/// instalación): token de cancelación + instantánea de progreso
/// compartida. La identidad del trabajo (motor, versión, inicio) vive en
/// el [`InstallManager`] (la consume `status`). La libera
/// [`InstallJobGuard`] al terminar la tarea.
#[derive(Debug)]
pub struct InstallJobHandle {
    /// Token de cancelación colaborativa (la descarga/extracción lo
    /// consultan entre chunks/entradas).
    pub cancel: Arc<AtomicBool>,
    /// Instantánea compartida de progreso (la registra el puente; la lee
    /// [`InstallManager::status`]).
    pub progress: Arc<Mutex<Option<InstallProgressDto>>>,
}

/// Guard de la plaza de instalación: al caer libera la plaza del
/// [`InstallManager`] (aunque la instalación termine con éxito, con error
/// o por unwind de un pánico: la plaza nunca queda ocupada de más).
#[derive(Debug)]
pub struct InstallJobGuard<'a> {
    manager: &'a InstallManager,
    /// Plaza reservada (la consume la tarea de instalación).
    pub handle: InstallJobHandle,
}

impl std::ops::Deref for InstallJobGuard<'_> {
    type Target = InstallJobHandle;
    fn deref(&self) -> &Self::Target {
        &self.handle
    }
}

impl Drop for InstallJobGuard<'_> {
    fn drop(&mut self) {
        self.manager.finish();
    }
}

/// Estado interno del manager (se serializa con el mutex exterior).
#[derive(Debug, Default)]
struct InstallManagerState {
    job: Option<ActiveInstallJob>,
}

/// Gestor de la instalación en curso (T1.5A, corrección): garantiza UNA
/// sola instalación a la vez (`installInProgress`), expone su estado para
/// el remontaje de la interfaz ([`InstallManager::status`] →
/// `engine_install_status`) y porta el token de cancelación
/// ([`InstallManager::cancel`] → `engine_install_cancel`).
///
/// Desde T1.5B comparte la plaza de operaciones de motor
/// ([`super::operation::OperationGate`]) con la preparación: una sola
/// operación de motor —instalación o preparación— a la vez (la segunda
/// concurrente se rechaza con su código estable describiendo al ocupante).
/// El flujo continuo de la preparación es UNA sola operación: ocupa la
/// plaza desde el inicio de la instalación y no vuelve a adquirirla.
///
/// Vive en el estado gestionado de Tauri (instancia única por app). Sus
/// operaciones se serializan con un mutex interno; NUNCA se retiene el
/// mutex durante la instalación en sí (la plaza son solo datos). Orden de
/// bloqueo: estado propio → plaza compartida (ninguna ruta las toma al
/// revés).
#[derive(Debug)]
pub struct InstallManager {
    state: Mutex<InstallManagerState>,
    gate: Arc<super::operation::OperationGate>,
}

impl InstallManager {
    /// Manager sobre la plaza compartida de operaciones de motor.
    pub fn new(gate: Arc<super::operation::OperationGate>) -> Self {
        Self {
            state: Mutex::new(InstallManagerState::default()),
            gate,
        }
    }

    /// Intenta reservar la plaza de instalación en curso.
    /// `Err(InstallInProgress)` si ya hay OTRA operación de motor en curso
    /// (otra instalación u otra preparación: no se encolan ni se sustituyen;
    /// el mensaje declara honestamente qué ocupa la plaza). Si procede,
    /// devuelve el guard que libera la plaza al terminar la tarea (aunque
    /// termine por pánico).
    pub fn begin(
        &self,
        engine_id: &str,
        version: &str,
        started_at_ms: u64,
    ) -> Result<InstallJobGuard<'_>, InstallError> {
        let mut state = self.lock_state();
        if state.job.is_some() {
            return Err(InstallError::InstallInProgress(UiText::new(
                "operation.label.otherInstall",
            )));
        }
        match self
            .gate
            .try_acquire(super::operation::OperationKind::Install)
        {
            Ok(()) => {}
            Err(occupant) => {
                return Err(InstallError::InstallInProgress(occupant.label()));
            }
        }
        let job = ActiveInstallJob {
            engine_id: engine_id.to_string(),
            version: version.to_string(),
            started_at_ms,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(None)),
        };
        let handle = InstallJobHandle {
            cancel: Arc::clone(&job.cancel),
            progress: Arc::clone(&job.progress),
        };
        state.job = Some(job);
        Ok(InstallJobGuard {
            manager: self,
            handle,
        })
    }

    /// Pide la cancelación de la instalación en curso (señal
    /// colaborativa: la tarea la recoge entre chunks/entradas). `false`
    /// si no había instalación en curso.
    pub fn cancel(&self) -> bool {
        let state = self.lock_state();
        match &state.job {
            Some(job) => {
                job.cancel.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// Estado actual (lo que devuelve `engine_install_status`).
    pub fn status(&self) -> InstallStatusDto {
        let state = self.lock_state();
        match &state.job {
            None => InstallStatusDto {
                in_progress: false,
                engine_id: None,
                version: None,
                started_at_ms: None,
                progress: None,
            },
            Some(job) => InstallStatusDto {
                in_progress: true,
                engine_id: Some(job.engine_id.clone()),
                version: Some(job.version.clone()),
                started_at_ms: Some(job.started_at_ms),
                progress: job
                    .progress
                    .lock()
                    .ok()
                    .and_then(|snapshot| snapshot.clone()),
            },
        }
    }

    /// Libera la plaza propia Y la compartida (la llama el `Drop` de
    /// [`InstallJobGuard`]; no se usa directamente).
    fn finish(&self) {
        self.lock_state().job = None;
        self.gate.release();
    }

    /// Bloquea el estado recuperándose de un mutex envenenado (un pánico
    /// dentro del manager no debe dejar la plaza inutilizable para
    /// siempre).
    fn lock_state(&self) -> std::sync::MutexGuard<'_, InstallManagerState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// ---------------------------------------------------------------------------
// Núcleo de instalación (independiente de Tauri para poder probarse)
// ---------------------------------------------------------------------------

/// Una de las descargas de una instalación.
struct Download<'a> {
    url: String,
    name: &'a str,
    /// Cero en las bibliotecas: no son de la release.
    asset_id: u64,
    digest: [u8; 32],
    max_bytes: u64,
}

/// Paquete compañero ya resuelto (mismas garantías que el principal: digest y
/// tamaño publicados).
#[derive(Debug, Clone, Copy)]
pub struct CompanionAsset<'a> {
    pub asset: &'a CatalogAsset,
    pub digest: [u8; 32],
    pub max_bytes: u64,
}

/// Progreso de varios paquetes como una sola descarga: suma lo ya recibido de
/// los anteriores y declara el total de todos.
struct CombinedProgress<'a> {
    inner: &'a dyn ProgressObserver,
    before: u64,
    total: u64,
}

impl ProgressObserver for CombinedProgress<'_> {
    fn bytes_received(&self, received: u64, _total: u64) {
        self.inner
            .bytes_received(self.before + received, self.total);
    }
}

/// Contexto de instalación YA resuelto: el comando IPC lo resuelve desde el
/// registro, el manifiesto, el catálogo conservado y la evaluación de
/// compatibilidad; el núcleo solo lo consume (no vuelve a resolver nada).
pub struct InstallContext<'a> {
    /// Raíz `<base>/engines` (ámbito ya validado por el comando).
    pub engines_root: &'a Path,
    /// Motor instalado (identificador del registro).
    pub engine_id: &'a EngineId,
    /// Fuente oficial tipada (construcción de la URL de descarga).
    pub source: &'a EngineSource,
    /// Versión analizada de la release (componente de ruta validado).
    pub version: &'a str,
    /// Release conservada del catálogo (tag, id).
    pub release: &'a CatalogRelease,
    /// Asset recomendado (nombre, id, digest, URL publicada, tamaño).
    pub asset: &'a CatalogAsset,
    /// Paquete del manifiesto que casa con el asset (archive + entrypoint).
    pub package: &'a ManifestPackage,
    /// SHA-256 parseado del digest publicado (forma estricta validada).
    pub digest: [u8; 32],
    /// Tope de la descarga: `min(tamaño publicado, tope absoluto 2 GiB)`.
    pub download_max_bytes: u64,
    /// Paquetes que se descargan y extraen con el principal.
    pub companions: Vec<CompanionAsset<'a>>,
    /// Bibliotecas de otro que también hacen falta (T11).
    pub libraries: Vec<&'a PinnedLibrary>,
    /// Cambiar el paquete que ya está instalado en esa versión por este (T11).
    pub replace: bool,
    /// Puente de progreso de la instalación (`None` en pruebas sin
    /// interfaz): registra las fases y los bytes de descarga.
    pub progress: Option<Arc<InstallProgressBridge>>,
    /// Token de cancelación colaborativa (`None` = instalación no
    /// cancelable): la descarga lo consulta entre chunks y la extracción
    /// entre entradas.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Epoch ms de la instalación.
    pub now_ms: u64,
}

/// Plan de instalación YA resuelto y con propiedad propia: todo lo que la
/// fase bloqueante final necesita (extracción, entrypoint, recibo, rename
/// atómico). Lo construye [`install_package`] tras la validación y la
/// descarga; es propio para poder moverse fuera del hilo del runtime
/// (`spawn_blocking`, patrón del proyecto: el trabajo bloqueante de sistema
/// de archivos nunca corre en el hilo del runtime).
pub struct InstallPlan {
    /// Motor instalado (identificador del registro, en forma de texto).
    pub engine_id: String,
    /// Versión analizada de la release (componente de ruta validado).
    pub version: String,
    /// SHA-256 parseado del digest publicado (forma estricta validada).
    pub digest: [u8; 32],
    /// Bytes descargados (verificados por digest).
    pub downloaded_bytes: u64,
    /// Epoch ms de la instalación.
    pub now_ms: u64,
    /// Identificador de la release publicada.
    pub release_id: u64,
    /// Tag de la release publicada.
    pub release_tag: String,
    /// Identificador del asset en la fuente.
    pub asset_id: u64,
    /// Nombre del asset publicado.
    pub asset_name: String,
    /// Entrypoint relativo del paquete (validado al cargar el manifiesto).
    pub entrypoint: String,
    /// Tipo de archive del paquete (del manifiesto).
    pub archive_kind: ArchiveKind,
    /// Propietario del repositorio oficial (fuente tipada).
    pub source_owner: String,
    /// Repositorio del motor (fuente tipada).
    pub source_repo: String,
    /// Carpeta de preparación (staging).
    pub staging: PathBuf,
    /// Subcarpeta de la carga extraída dentro de la preparación.
    pub payload: PathBuf,
    /// Archivo del paquete descargado dentro de la preparación.
    pub archive_path: PathBuf,
    /// Los compañeros ya descargados: archivo y ficha para el recibo.
    pub companions: Vec<(PathBuf, ReceiptCompanion)>,
    /// Las bibliotecas ya descargadas: archivo, ficha y qué se saca.
    pub libraries: Vec<(PathBuf, ReceiptCompanion, PinnedLibrary)>,
    /// Antes de darlo por bueno, preguntarle al motor si ve la tarjeta: el que no la
    /// ve no avisa, trabaja con el procesador (T11).
    pub checks_card: bool,
    /// Lo que haya en el destino se cambia por esto.
    pub replace: bool,
    /// Destino final `<raíz>/<motor>/<versión>`.
    pub final_dir: PathBuf,
    /// Puente de progreso (viaja a la fase bloqueante: `Send + 'static`).
    pub progress: Option<Arc<InstallProgressBridge>>,
    /// Token de cancelación (la fase bloqueante lo consulta entre
    /// entradas de extracción y antes del rename atómico).
    pub cancel: Option<Arc<AtomicBool>>,
    /// Sistema de archivos de la fase final (comprobación del entrypoint +
    /// rename final): inyectable para pruebas —un doble que falle de forma
    /// transitoria N veces y luego funciona—; la producción usa `std::fs`
    /// ([`RealFinalStageFs`]). T1.5A (corrección del fallo INTERMITENTE).
    pub(crate) fs: Arc<dyn FinalStageFs>,
    /// Política de reintentos para los errores transitorios del sistema de
    /// archivos (T1.5A, corrección del fallo INTERMITENTE).
    pub(crate) retry: FsRetryPolicy,
    /// Ejecutor de tareas de la capa de procesos (T1.7A): lo consume SOLO la
    /// verificación post-extracción de Strata (el comando documentado bajo
    /// supervisor). Inyectable para pruebas —las pruebas de Strata guionizan
    /// el resultado SIN ejecutar nada—; la producción usa
    /// [`RealTaskRunner`]. Los demás motores no lo invocan nunca (su
    /// instalación no ejecuta programas: regla conservada de T1.5A).
    pub task_runner: Arc<dyn TaskRunner>,
}

/// Instala el paquete del contexto: descarga verificada → extracción segura
/// en preparación → entrypoint verificado → recibo dentro de la carga →
/// rename atómico al destino final.
///
/// Garbage collection garantizada: cualquier fallo elimina la preparación
/// completa (nunca queda una carga a medias) y NUNCA se toca el destino
/// final si el rename no tiene lugar. El destino solo contiene la instalación
/// si carga + recibo llegaron juntos (el recibo viaja con la carga).
pub async fn install_package(
    transport: &dyn AssetDownloadTransport,
    context: &InstallContext<'_>,
) -> Result<InstallReport, InstallError> {
    // 1. Política de versión como componente de ruta (defensa en
    //    profundidad: el comando IPC también la valida).
    if !is_valid_version(context.version) {
        return Err(InstallError::InvalidVersion);
    }
    // 2. URL de descarga construida desde la fuente tipada y contrastada
    //    EXACTAMENTE contra la publicada (un catálogo manipulado no puede
    //    dirigir la descarga a otro destino). Se valida ANTES de tocar la
    //    red ni crear la preparación.
    let main = CompanionAsset {
        asset: context.asset,
        digest: context.digest,
        max_bytes: context.download_max_bytes,
    };
    let mut downloads = Vec::new();
    for item in std::iter::once(&main).chain(&context.companions) {
        downloads.push(Download {
            url: checked_download_url(context, item.asset)?,
            name: &item.asset.name,
            asset_id: item.asset.asset_id,
            digest: item.digest,
            max_bytes: item.max_bytes,
        });
    }
    for library in &context.libraries {
        downloads.push(Download {
            url: library.url.clone(),
            name: library.name(),
            asset_id: 0,
            digest: super::download::parse_digest(&format!("sha256:{}", library.sha256))
                .ok_or(InstallError::DigestMissing)?,
            max_bytes: library.size_bytes,
        });
    }
    // 3. Destino final y comprobación de «ya instalado» (no se sobrescribe).
    let final_dir = installation_dir(
        context.engines_root,
        context.engine_id.as_str(),
        context.version,
    );
    if final_dir.exists() && !context.replace {
        return Err(InstallError::AlreadyInstalled);
    }
    // 4. Preparación única bajo la raíz (mismo volumen: el rename es atómico).
    let staging = create_staging(context.engines_root)?;
    let payload = staging.join("payload");

    // 5. Descarga verificada (SHA-256 en streaming contra el digest del
    //    catálogo; tope de tamaño; el archivo vive en la preparación). Un
    //    fallo aquí elimina la preparación completa.
    //
    //    T1.5A (corrección): fase «Descargando» + token de cancelación +
    //    observador de progreso (bytes por chunk, ritmo ≤4/s en el puente).
    if let Some(progress) = &context.progress {
        progress.phase(InstallPhase::Downloading);
    }
    let progress_observer: Option<&dyn ProgressObserver> = context
        .progress
        .as_deref()
        .map(|bridge| -> &dyn ProgressObserver { bridge.as_observer() });
    let total: u64 = downloads.iter().map(|item| item.max_bytes).sum();
    let mut before = 0;
    let mut fetched: Vec<(PathBuf, ReceiptCompanion)> = Vec::new();
    for (index, item) in downloads.iter().enumerate() {
        let archive_path = staging.join(format!(
            "package{}{}",
            if index == 0 {
                String::new()
            } else {
                format!("-{index}")
            },
            Path::new(item.name)
                .extension()
                .map(|ext| format!(".{}", ext.to_string_lossy()))
                .unwrap_or_default()
        ));
        // Un paquete solo informa tal cual; varios, como una sola descarga.
        let combined = progress_observer.map(|inner| CombinedProgress {
            inner,
            before,
            total,
        });
        let progress = if downloads.len() == 1 {
            progress_observer
        } else {
            combined.as_ref().map(|c| -> &dyn ProgressObserver { c })
        };
        let outcome = match transport
            .fetch_asset(AssetDownloadRequest {
                url: &item.url,
                expected_sha256: item.digest,
                max_bytes: item.max_bytes,
                dest_path: &archive_path,
                cancel: context.cancel.as_deref(),
                progress,
            })
            .await
        {
            Ok(outcome) => outcome,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staging);
                // La cancelación de la descarga conserva SU código
                // (`cancelled`) anidada: la preparación ya se limpió aquí.
                return Err(InstallError::Download(error));
            }
        };
        before += outcome.bytes_written;
        fetched.push((
            archive_path,
            ReceiptCompanion {
                asset_id: item.asset_id,
                asset_name: item.name.to_string(),
                digest: format!("sha256:{}", super::download::to_hex(&item.digest)),
                size_bytes: outcome.bytes_written,
            },
        ));
    }
    // El primero es el principal; luego, sus compañeros y las bibliotecas.
    let libraries = fetched
        .split_off(1 + context.companions.len())
        .into_iter()
        .zip(&context.libraries)
        .map(|((path, receipt), library)| (path, receipt, (*library).clone()))
        .collect();
    let companions = fetched.split_off(1);
    let (archive_path, main) = fetched.remove(0);

    // 6-10. Fase final bloqueante (extracción, entrypoint, recibo, rename
    //    atómico): fuera del hilo del runtime vía el pool de bloqueo. El
    //    plan es dueño de sus datos; la fase final es dueña de la limpieza
    //    de la preparación ante cualquier fallo.
    let (source_owner, source_repo) = match context.source {
        EngineSource::GitHubReleases { owner, repo, .. } => (owner.clone(), repo.clone()),
    };
    let plan = InstallPlan {
        engine_id: context.engine_id.as_str().to_string(),
        version: context.version.to_string(),
        digest: context.digest,
        downloaded_bytes: main.size_bytes,
        now_ms: context.now_ms,
        release_id: context.release.id,
        release_tag: context.release.tag.clone(),
        asset_id: context.asset.asset_id,
        asset_name: context.asset.name.clone(),
        entrypoint: context.package.entrypoint.clone(),
        archive_kind: context.package.archive_kind,
        source_owner,
        source_repo,
        staging: staging.clone(),
        payload,
        archive_path,
        companions,
        libraries,
        checks_card: context
            .package
            .accelerator
            .as_ref()
            .is_some_and(|accelerator| {
                accelerator.vendor == super::manifest::Vendor::Amd && accelerator.has_requirements()
            }),
        replace: context.replace,
        final_dir,
        progress: context.progress.clone(),
        cancel: context.cancel.clone(),
        // Fase final contra el sistema de archivos REAL, con la política de
        // reintentos de producción (T1.5A, corrección del fallo
        // INTERMITENTE).
        fs: Arc::new(RealFinalStageFs),
        retry: FsRetryPolicy::default(),
        // T1.7A: ejecutor REAL de la capa de procesos (solo lo consume la
        // verificación post-extracción de Strata; el resto de motores no
        // ejecuta nada).
        task_runner: Arc::new(RealTaskRunner),
    };
    let staging_for_cleanup = staging;
    match tauri::async_runtime::spawn_blocking(move || finalize_install(plan)).await {
        Ok(result) => result,
        Err(error) => {
            // El plan se movió al pool: si la tarea no pudo completarse
            // (pánico o cancelación), la preparación se retira igual.
            let _ = std::fs::remove_dir_all(&staging_for_cleanup);
            Err(InstallError::Storage(
                UiText::new("install.reason.taskFailed").text("error", error.to_string()),
            ))
        }
    }
}

/// URL de un paquete construida desde la fuente tipada y contrastada
/// EXACTAMENTE contra la publicada.
fn checked_download_url(
    context: &InstallContext<'_>,
    asset: &CatalogAsset,
) -> Result<String, InstallError> {
    let expected = GithubAssetDownloadTransport::download_url(
        context.source,
        &context.release.tag,
        &asset.name,
    )?;
    if asset.download_url != expected {
        return Err(InstallError::SourceRejected(
            UiText::new("install.reason.urlMismatch")
                .text("published", asset.download_url.to_string())
                .text("expected", expected),
        ));
    }
    Ok(expected)
}

/// Extrae un paquete compañero en su propia carpeta y sube su contenido a la
/// carga. Un nombre que ya trae el principal es un rechazo: no se sobrescribe.
fn extract_companion(plan: &InstallPlan, index: usize, archive: &Path) -> Result<(), InstallError> {
    let folder = plan.staging.join(format!("companion-{index}"));
    std::fs::create_dir_all(&folder).map_err(storage_error)?;
    extract::extract_archive_with_cancel(
        archive,
        &folder,
        plan.archive_kind,
        plan.cancel.as_deref(),
    )
    .map_err(|error| InstallError::ExtractDiagnosed {
        error: Box::new(error),
        found: top_level_names(&folder),
    })?;
    for name in top_level_names(&folder) {
        let target = plan.payload.join(&name);
        if target.exists() {
            return Err(InstallError::PackageMismatch(
                UiText::new("install.reason.companionCollision").text("name", name),
            ));
        }
        rename_with_retries(plan.fs.as_ref(), &folder.join(&name), &target, &plan.retry)
            .map_err(storage_error)?;
    }
    Ok(())
}

/// Fase final bloqueante (corre en el pool de bloqueo): extracción segura →
/// entrypoint verificado → recibo dentro de la carga → rename atómico al
/// destino final → limpieza de la preparación.
///
/// Dueña del ciclo de vida de la preparación: cualquier fallo la elimina
/// completa (el destino final nunca se toca si el rename no tiene lugar).
fn finalize_install(plan: InstallPlan) -> Result<InstallReport, InstallError> {
    let result = finalize_into_payload(&plan);
    // La preparación se retira SIEMPRE (éxito: ya no contiene nada útil;
    // fallo: descarga a medias, carga parcial, recibo sin escribir…). Lo
    // que no se pueda retirar se declara como basura de preparación (no hay
    // limpieza automática por edad en esta fase).
    let _ = std::fs::remove_dir_all(&plan.staging);
    result
}

/// Núcleo de la fase final sobre la carga preparada (separado del ciclo de
/// vida de la preparación para que las pruebas controlen cada paso).
///
/// T1.5A (corrección): fases «Extrayendo» y «Verificando» + cancelación
/// colaborativa (entre entradas de extracción y ANTES del rename
/// atómico: una instalación cancelada nunca se publica).
fn finalize_into_payload(plan: &InstallPlan) -> Result<InstallReport, InstallError> {
    std::fs::create_dir_all(&plan.payload).map_err(storage_error)?;

    // 6. Extracción segura (rutas validadas, enlaces prohibidos, tope
    //    anti-archive-desmedido) dentro de la carga, con cancelación
    //    entre entradas.
    if let Some(progress) = &plan.progress {
        progress.phase(InstallPhase::Extracting);
    }
    check_cancelled(plan.cancel.as_deref())?;
    let _summary = match extract::extract_archive_with_cancel(
        &plan.archive_path,
        &plan.payload,
        plan.archive_kind,
        plan.cancel.as_deref(),
    ) {
        Ok(summary) => summary,
        // T1.5A (corrección del fallo INTERMITENTE): el diagnóstico del modo
        // avanzado lleva las primeras entradas de primer nivel extraídas
        // antes del fallo (el error real del sistema ya lo trae el propio
        // fallo de extracción). El código estable se conserva (el del fallo
        // anidado): la interfaz sigue diferenciando el rechazo.
        Err(error) => {
            return Err(InstallError::ExtractDiagnosed {
                error: Box::new(error),
                found: top_level_names(&plan.payload),
            });
        }
    };

    // 6b. El paquete oficial envuelve su contenido en UNA carpeta raíz
    //     (evidencia real de los paquetes oficiales de Basalt, 2026-12-10);
    //     el manifiesto declara el entrypoint relativo al contenido: si la
    //     carga tiene una sola entrada de primer nivel que contiene el
    //     entrypoint, esa carpeta era el envoltorio y se achata.
    flatten_package_wrapper(
        &plan.payload,
        &plan.entrypoint,
        plan.fs.as_ref(),
        &plan.retry,
    )?;

    // 6c. Los compañeros, junto al ejecutable (llama.cpp busca las bibliotecas
    //     CUDA en su propia carpeta).
    for (index, (archive, _)) in plan.companions.iter().enumerate() {
        extract_companion(plan, index, archive)?;
    }

    // 6d. De las bibliotecas, lo que hace falta y en la carpeta que dice el
    //     manifiesto (T11).
    for (archive, _, library) in &plan.libraries {
        let into = plan.payload.join(&library.into);
        extract::extract_selected(
            archive,
            &into,
            &library.from,
            &library.only,
            plan.cancel.as_deref(),
        )
        .map_err(|error| InstallError::ExtractDiagnosed {
            error: Box::new(error),
            found: vec![library.name().to_string()],
        })?;
    }

    // 7. Fase «Verificando»: el entrypoint declarado por el manifiesto
    //    debe existir en la carga (fail-closed: el paquete contiene lo que
    //    el manifiesto declara). El entrypoint ya fue validado como ruta
    //    relativa segura al cargar el manifiesto (T1.4A). T1.5A (corrección
    //    del fallo INTERMITENTE): la comprobación distingue «no existe» de
    //    «no se pudo comprobar» y reintenta los errores transitorios del
    //    sistema de archivos (el antivirus puede retener el .exe recién
    //    escrito). El rechazo lleva qué se encontró realmente en el primer
    //    nivel (diagnóstico del modo avanzado).
    if let Some(progress) = &plan.progress {
        progress.phase(InstallPhase::Verifying);
    }
    check_entrypoint(
        plan.fs.as_ref(),
        &plan.payload,
        &plan.entrypoint,
        &plan.retry,
    )?;

    // 7b. Strata (T1.7A): verificación post-extracción (reproducida de
    // `install.ps1` de la release): el Terminal recién extraído comprueba el
    // canal firmado de SU release con el comando documentado, bajo
    // supervisor. Si la verificación falla NO se instala nada (la preparación
    // la retira el llamador: el destino final nunca se toca).
    if plan.engine_id == strata::ENGINE_ID {
        verify_release_feed(plan)?;
    }
    // 7c. llama.cpp para AMD (T11): que vea la tarjeta.
    if plan.checks_card {
        verify_card(plan)?;
    }

    // 8. Recibo DENTRO de la carga, antes del rename: consistencia ante
    //    fallos (o no hay nada, o hay carga + recibo juntos).
    let receipt = build_receipt(plan, plan.downloaded_bytes);
    write_receipt(&plan.payload, &receipt)?;

    // 9. Paso atómico al destino final (mismo volumen). Si el destino
    //    apareció entre la comprobación y aquí (carrera), la segunda
    //    instalación falla con `alreadyInstalled`: nunca se sobrescribe.
    //    Cancelación ALSO antes del rename: lo cancelado no se publica
    //    (la preparación la limpia el llamador). T1.5A (corrección del
    //    fallo INTERMITENTE): el rename también puede bloquearse de forma
    //    transitoria (el antivirus retiene un fichero de la carga recién
    //    escrita): reintentos acotados antes de declarar el fallo.
    check_cancelled(plan.cancel.as_deref())?;
    let parent = plan
        .final_dir
        .parent()
        .ok_or_else(|| InstallError::Storage(UiText::new("install.reason.noParent")))?;
    std::fs::create_dir_all(parent).map_err(storage_error)?;
    // 9b. Al cambiar un paquete por otro, el que había sale por la papelera y no
    //     se borra hasta que el nuevo está en su sitio: si algo falla, vuelve.
    let old = set_aside(plan)?;
    if let Err(error) = rename_with_retries(
        plan.fs.as_ref(),
        &plan.payload,
        &plan.final_dir,
        &plan.retry,
    ) {
        if let Some(old) = old {
            rename_with_retries(plan.fs.as_ref(), &old, &plan.final_dir, &plan.retry)
                .map_err(storage_error)?;
            return Err(storage_error(error));
        }
        // El directorio del motor puede quedar vacío tras un fallo: se retira
        // solo si está vacío (nunca se borra contenido ajeno).
        let _ = std::fs::remove_dir(parent);
        if plan.final_dir.exists() {
            return Err(InstallError::AlreadyInstalled);
        }
        return Err(storage_error(error));
    }
    if let Some(old) = old {
        // Lo que no se pueda borrar ahora lo retira el próximo arranque.
        let _ = remove_path_no_follow_with_retries(&old, &plan.retry);
    }

    Ok(InstallReport::from_receipt(&receipt))
}

/// Aparta a la papelera lo que hay en el destino, si se va a cambiar. Devuelve adónde ha ido.
fn set_aside(plan: &InstallPlan) -> Result<Option<PathBuf>, InstallError> {
    if !plan.replace || !plan.final_dir.exists() {
        return Ok(None);
    }
    // <raíz>/<motor>/<versión>
    let root = plan
        .final_dir
        .ancestors()
        .nth(2)
        .ok_or_else(|| InstallError::Storage(UiText::new("install.reason.noParent")))?;
    let trash = root.join(TRASH_DIR_NAME);
    std::fs::create_dir_all(&trash).map_err(storage_error)?;
    let old = unique_trash_path(&trash, &format!("{}-{}", plan.engine_id, plan.version));
    rename_with_retries(plan.fs.as_ref(), &plan.final_dir, &old, &plan.retry).map_err(|error| {
        InstallError::Storage(
            UiText::new("install.reason.notMovedToTrash")
                .text("path", old.to_string_lossy().to_string())
                .text("error", error.to_string()),
        )
    })?;
    Ok(Some(old))
}

/// Lo que tarda el motor en decir qué tarjetas ve: aquí, medio segundo.
const CARD_CHECK_TIMEOUT: Duration = Duration::from_secs(60);

/// ¿Ve el motor recién extraído la tarjeta? Se lo pregunta a él (`--list-devices`), con el mismo
/// entorno con que se va a arrancar. No carga ningún modelo.
fn verify_card(plan: &InstallPlan) -> Result<(), InstallError> {
    let program = plan.payload.join(&plan.entrypoint);
    #[cfg(windows)]
    super::vc_runtime::lend(&program);
    let mut request = TaskRequest::new(SpawnOptions {
        env: Some(super::llama::launch_environment(&program)),
        working_dir: Some(plan.payload.clone()),
        program,
        args: vec!["--list-devices".to_string()],
        hide_window: true,
    });
    request.timeout = Some(CARD_CHECK_TIMEOUT);
    request.cancel = plan.cancel.clone();
    let result = plan
        .task_runner
        .run(request)
        .map_err(|_| InstallError::CardNotSeen)?;
    if result.cancelled {
        return Err(InstallError::Cancelled);
    }
    // Con el controlador colgado la nombra igual, pero sin memoria: «(0 MiB, 0 MiB free)».
    let sees_card = [&result.stdout, &result.stderr].iter().any(|output| {
        output
            .lines()
            .any(|line| line.trim_start().starts_with("ROCm0:") && !line.contains("(0 MiB"))
    });
    if sees_card {
        Ok(())
    } else {
        Err(InstallError::CardNotSeen)
    }
}

/// Verificación post-extracción de Strata (T1.7A, reproducida de
/// `install.ps1` de la release v0.2.29): el Terminal recién extraído
/// comprueba el canal firmado de SU release con el comando documentado
/// (`strata update --check --no-engine --feed <carpeta>`), ejecutado SIEMPRE
/// por la capa de procesos (Job Object kill-on-close, entorno saneado,
/// plazos acotados, cancelación colaborativa).
///
/// Lanzamiento: el runtime incluido del paquete (`python\python.exe` +
/// `strata.py`) —la capa de procesos prohíbe `cmd /c` y el lanzador
/// documentado `strata.cmd` en su ruta del runtime incluido hace exactamente
/// este lanzamiento (ver [`strata`])—. La dirección del canal se construye
/// desde la fuente tipada (owner/repo del registro + tag de la release),
/// NUNCA desde la interfaz.
///
/// Contrato con `install.ps1`: cualquier resultado distinto de éxito
/// detiene la instalación (no se publica nada). La cancelación conserva SU
/// código (`cancelled`); los plazos agotados y los fallos de lanzamiento se
/// declaran como verificación NO completada (nunca se ocultan).
fn verify_release_feed(plan: &InstallPlan) -> Result<(), InstallError> {
    // Dirección de la carpeta de la release (fuente tipada + tag publicado).
    let feed_url =
        strata::release_feed_url(&plan.source_owner, &plan.source_repo, &plan.release_tag)
            .ok_or_else(|| {
                InstallError::Storage(
                    UiText::new("install.reason.feedUrl").text("tag", plan.release_tag.to_string()),
                )
            })?;
    // Runtime incluido documentado del paquete (disposición del Terminal).
    let (python, script) = strata::runtime_paths(&plan.payload);
    if !(std::fs::metadata(&python).is_ok_and(|m| m.is_file())
        && std::fs::metadata(&script).is_ok_and(|m| m.is_file()))
    {
        return Err(InstallError::PackageMismatch(UiText::new(
            "install.reason.noBundledRuntime",
        )));
    }
    // Tarea bajo supervisor: comando documentado + entorno de lanzamiento de
    // Strata (saneado + UTF-8 del lanzador + las variables de sistema que
    // NVML necesita: ver [`strata::launch_environment`]); plazo TOTAL acotado
    // (la comprobación consulta el canal y verifica la firma: rápida) e
    // inactividad acotada.
    let env = strata::launch_environment();
    let mut args = vec![script.to_string_lossy().into_owned()];
    args.extend(strata::feed_check_args(&feed_url));
    let mut request = TaskRequest::new(SpawnOptions {
        program: python,
        args,
        working_dir: Some(plan.payload.clone()),
        hide_window: true,
        env: Some(env),
    });
    request.timeout = Some(Duration::from_secs(strata::FEED_CHECK_TIMEOUT_SECS));
    request.inactivity_timeout = Some(Duration::from_secs(strata::FEED_CHECK_INACTIVITY_SECS));
    request.cancel = plan.cancel.clone();
    let result: TaskResult =
        plan.task_runner
            .run(request)
            .map_err(|error| InstallError::StrataFeedCheckIncomplete {
                reason: UiText::new("install.reason.feedNotRun").text("error", error.to_string()),
            })?;
    if result.cancelled {
        return Err(InstallError::Cancelled);
    }
    if result.timed_out || result.inactivity_timed_out {
        return Err(InstallError::StrataFeedCheckIncomplete {
            reason: UiText::new("install.reason.feedTimeout"),
        });
    }
    match result.exit_code {
        Some(0) => Ok(()),
        Some(exit_code) => Err(InstallError::StrataFeedCheckFailed {
            exit_code,
            detail: feed_check_detail(&result),
        }),
        None => Err(InstallError::StrataFeedCheckIncomplete {
            reason: UiText::new("install.reason.feedNoExitCode")
                .ui("detail", feed_check_detail(&result)),
        }),
    }
}

/// Detalle acotado de la salida de la verificación (últimas líneas no
/// vacías, con tope de tamaño: el diagnóstico viaja SIN desbordar la
/// memoria ni el mensaje). Misma política que el detalle de las tareas.
fn feed_check_detail(result: &TaskResult) -> UiText {
    const MAX_DETAIL_LINES: usize = 20;
    const MAX_DETAIL_CHARS: usize = 4000;
    let mut lines: Vec<&str> = result
        .stdout
        .lines()
        .chain(result.stderr.lines())
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() > MAX_DETAIL_LINES {
        let start = lines.len() - MAX_DETAIL_LINES;
        lines = lines[start..].to_vec();
    }
    let mut detail = lines.join(" · ");
    if detail.chars().count() > MAX_DETAIL_CHARS {
        let cut: String = detail.chars().take(MAX_DETAIL_CHARS).collect();
        detail = format!("…{cut}");
    }
    UiText::literal(detail)
}

/// Comprueba el token de cancelación (T1.5A, corrección): si está
/// activado, la instalación aborta con `cancelled` (el llamador limpia la
/// preparación: la cancelación nunca deja restos ni publica nada).
fn check_cancelled(cancel: Option<&AtomicBool>) -> Result<(), InstallError> {
    if cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed)) {
        return Err(InstallError::Cancelled);
    }
    Ok(())
}

/// Texto de diagnóstico de los rechazos de la carga (`entrypointMissing`,
/// `entrypointCheckFailed`, fallos de extracción con diagnóstico): qué se
/// encontró realmente en el primer nivel de la carga (lo lee el modo
/// avanzado). `what` describe el origen del contenido («encontrado»,
/// «extraído antes del fallo»). Lista acotada (como máximo 8 entradas; el
/// resto se cuenta).
fn found_list_detail(found: &[String], contents: &'static str) -> UiText {
    const MAX_SHOWN: usize = 8;
    if found.is_empty() {
        return UiText::new("install.contents.empty");
    }
    let shown = found.len().min(MAX_SHOWN);
    UiText::new(contents)
        .list(
            "names",
            found[..shown]
                .iter()
                .map(|name| UiText::new("install.item.name").text("name", name))
                .collect(),
        )
        .int("hidden", found.len() - shown)
}

/// Achata la carpeta raíz única del paquete (T1.5A, corrección del fallo
/// real de validación manual: evidencia de los paquetes oficiales de Basalt
/// del 2026-12-10 — el archive envuelve su contenido en una carpeta con el
/// nombre del paquete y el manifiesto declara el entrypoint relativo al
/// contenido—). Solo achata cuando la carga tiene UNA sola entrada de
/// primer nivel, es un directorio y contiene el entrypoint declarado; en
/// cualquier otro caso deja todo tal cual (fail-closed: la verificación del
/// entrypoint lo rechazará con diagnóstico). El achataje son RENOMBRADOS
/// (mismo volumen: sin copiar): los hijos del envoltorio suben a la carga —
/// que solo contenía el envoltorio, así que no hay colisión posible— y la
/// carpeta vacía se retira.
///
/// T1.5A (corrección del fallo INTERMITENTE): las DOS comprobaciones de
/// forma («¿es un directorio?», «¿contiene el entrypoint?») usan metadata
/// con reintentos para errores transitorios del sistema de archivos (el
/// antivirus puede retener un instante el contenido recién escrito);
/// `is_dir()`/`is_file()` confundían «no se pudo comprobar» con «no es».
/// Si tras los reintentos la forma sigue sin poder comprobarse, se declara
/// `entrypointCheckFailed` con el error real (fail-closed: no se achata a
/// ciegas ni se afirma que falte).
fn flatten_package_wrapper(
    payload: &Path,
    entrypoint: &str,
    fs: &dyn FinalStageFs,
    policy: &FsRetryPolicy,
) -> Result<(), InstallError> {
    let mut entries = std::fs::read_dir(payload).map_err(storage_error)?;
    let mut single_dir: Option<PathBuf> = None;
    let mut count = 0usize;
    while let Some(entry) = entries.next().transpose().map_err(storage_error)? {
        count += 1;
        if count > 1 {
            // Varias entradas de primer nivel: no hay envoltorio
            // identificable (el paquete ya trae el contenido a primer nivel).
            return Ok(());
        }
        let path = entry.path();
        match metadata_with_retries(fs, &path, policy) {
            Ok(metadata) if metadata.is_dir() => single_dir = Some(path),
            // La entrada única no es un directorio: no hay envoltorio
            // identificable (el paquete ya trae el contenido a primer nivel).
            Ok(_) => return Ok(()),
            // Desapareció entre el listado y la comprobación: sin envoltorio
            // identificable.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                // Forma de primer nivel NO comprobable (transitorio
                // persistente o error no transitorio): sin ella no puede
                // decidirce si hay envoltorio. Fail-closed con el error real.
                return Err(InstallError::EntrypointCheckFailed {
                    entrypoint: entrypoint.to_string(),
                    reason: UiText::new("install.reason.topLevelNotChecked")
                        .text("error", error.to_string()),
                    found: top_level_names(payload),
                });
            }
        }
    }
    let Some(wrapper) = single_dir else {
        // Carga vacía o un único fichero de primer nivel: no hay envoltorio.
        return Ok(());
    };
    let contains_entrypoint = match metadata_with_retries(fs, &wrapper.join(entrypoint), policy) {
        Ok(metadata) => metadata.is_file(),
        // El entrypoint NO está dentro del envoltorio: achatarla no ayudaría;
        // la verificación lo rechazará con diagnóstico.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        // El entrypoint dentro del envoltorio NO se pudo comprobar: no se
        // achata a ciegas (fail-closed) y se declara con el error real.
        Err(error) => {
            return Err(InstallError::EntrypointCheckFailed {
                entrypoint: entrypoint.to_string(),
                reason: UiText::new("install.reason.wrapperNotChecked")
                    .text("error", error.to_string()),
                found: top_level_names(payload),
            });
        }
    };
    if !contains_entrypoint {
        // La carpeta única NO contiene el entrypoint: achatarla no ayudaría;
        // la verificación lo rechazará con diagnóstico.
        return Ok(());
    }
    let children = std::fs::read_dir(&wrapper).map_err(storage_error)?;
    for child in children {
        let child = child.map_err(storage_error)?;
        std::fs::rename(child.path(), payload.join(child.file_name())).map_err(storage_error)?;
    }
    std::fs::remove_dir(&wrapper).map_err(storage_error)?;
    Ok(())
}

/// Nombres del primer nivel de la carga (ordenados; diagnóstico de
/// `entrypointMissing`). Si el directorio no puede leerse devuelve vacío:
/// el rechazo principal no se enmascara con un fallo secundario.
fn top_level_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Crea la carpeta de preparación única bajo `<raíz>/.staging/` (nombre con
/// nanos del reloj + id de proceso + intento: colisiones se reintentan; un
/// fallo del sistema de archivos se declara).
fn create_staging(engines_root: &Path) -> Result<PathBuf, InstallError> {
    let staging_root = engines_root.join(STAGING_DIR_NAME);
    std::fs::create_dir_all(&staging_root).map_err(storage_error)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    for attempt in 0..64u32 {
        let candidate = staging_root.join(format!(
            "inst-{:x}-{attempt}-{:x}",
            nanos,
            std::process::id()
        ));
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(storage_error(error)),
        }
    }
    Err(InstallError::Storage(UiText::new(
        "install.reason.stagingFolder",
    )))
}

/// Construye el recibo de la instalación (identidad de ruta con la MISMA
/// semántica que el descubrimiento: [`super::discovery::identity_key`]).
fn build_receipt(plan: &InstallPlan, bytes_written: u64) -> StoredReceipt {
    let identity = super::discovery::identity_key(&plan.final_dir);
    StoredReceipt {
        schema_version: RECEIPT_SCHEMA_VERSION,
        installation_id: format!(
            "app-{}-{:016x}",
            plan.engine_id,
            super::discovery::fnv1a64(identity.as_bytes())
        ),
        engine_id: plan.engine_id.clone(),
        version: plan.version.clone(),
        install_dir: plan.final_dir.to_string_lossy().into_owned(),
        entrypoint: plan.entrypoint.clone(),
        source_owner: plan.source_owner.clone(),
        source_repo: plan.source_repo.clone(),
        release_id: plan.release_id,
        release_tag: plan.release_tag.clone(),
        asset_id: plan.asset_id,
        asset_name: plan.asset_name.clone(),
        digest: format!("sha256:{}", super::download::to_hex(&plan.digest)),
        size_bytes: bytes_written,
        companions: plan
            .companions
            .iter()
            .map(|(_, companion)| companion)
            .chain(plan.libraries.iter().map(|(_, library, _)| library))
            .cloned()
            .collect(),
        installed_at_ms: plan.now_ms,
    }
}

/// Escribe el recibo dentro de la carga (archivo nuevo + datos + `sync_all`:
/// el recibo viaja con la carga hasta el destino en el rename atómico).
fn write_receipt(payload: &Path, receipt: &StoredReceipt) -> Result<(), InstallError> {
    let bytes = serde_json::to_vec_pretty(receipt).map_err(|error| {
        InstallError::Storage(
            UiText::new("install.reason.receiptNotSerialized").text("error", error.to_string()),
        )
    })?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Err(InstallError::Storage(UiText::new(
            "install.reason.receiptTooLarge",
        )));
    }
    let path = payload.join(RECEIPT_FILE_NAME);
    let mut file = File::create_new(&path).map_err(storage_error)?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(storage_error)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Escaneo acotado de recibos (lo consume el descubrimiento y la
// desinstalación)
// ---------------------------------------------------------------------------

/// Escanea `<raíz>/<motor>/<versión>/<recibo>` de forma acotada y devuelve los
/// recibos VÁLIDOS con sus avisos parciales. Una carpeta de versión sin
/// recibo no es una instalación de la app (se omite sin aviso: no es basura
/// que esta capa tenga que gestionar). Un recibo ilegible, de esquema
/// desconocido o estructuralmente inválido se declara como aviso y se omite
/// (fail-closed: nunca se actúa sobre un recibo corrupto).
pub fn scan_receipts(engines_root: &Path) -> ReceiptScan {
    let mut scan = ReceiptScan::default();
    let engine_entries = match std::fs::read_dir(engines_root) {
        Ok(entries) => entries,
        // La raíz no existe: no hay instalaciones (no es un aviso: nada se
        // ha instalado todavía).
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return scan,
        Err(error) => {
            scan.warnings.push(ReceiptWarning {
                code: "receiptUnreadable".to_string(),
                message: UiText::new("install.receipt.rootNotRead")
                    .text("path", engines_root.to_string_lossy().to_string())
                    .text("error", error.to_string()),
                path: Some(engines_root.to_string_lossy().into_owned()),
            });
            return scan;
        }
    };

    // Motores (directorios de primer nivel), orden determinista por nombre.
    let mut engine_dirs: Vec<PathBuf> = Vec::new();
    let mut engine_limit_hit = false;
    for entry in engine_entries {
        let Ok(entry) = entry else { continue };
        if !entry.path().is_dir() {
            continue;
        }
        if engine_dirs.len() >= MAX_ENGINE_DIRS {
            engine_limit_hit = true;
            break;
        }
        engine_dirs.push(entry.path());
    }
    engine_dirs.sort();
    if engine_limit_hit {
        scan.warnings.push(ReceiptWarning {
            code: "receiptLimitReached".to_string(),
            message: UiText::new("install.receipt.engineLimit").int("limit", MAX_ENGINE_DIRS),
            path: Some(engines_root.to_string_lossy().into_owned()),
        });
    }

    for engine_dir in engine_dirs {
        let version_entries = match std::fs::read_dir(&engine_dir) {
            Ok(entries) => entries,
            Err(error) => {
                scan.warnings.push(ReceiptWarning {
                    code: "receiptUnreadable".to_string(),
                    message: UiText::new("install.receipt.engineNotRead")
                        .text("path", engine_dir.to_string_lossy().to_string())
                        .text("error", error.to_string()),
                    path: Some(engine_dir.to_string_lossy().into_owned()),
                });
                continue;
            }
        };
        let mut version_dirs: Vec<PathBuf> = Vec::new();
        let mut version_limit_hit = false;
        for entry in version_entries {
            let Ok(entry) = entry else { continue };
            if !entry.path().is_dir() {
                continue;
            }
            if version_dirs.len() >= MAX_VERSION_DIRS {
                version_limit_hit = true;
                break;
            }
            version_dirs.push(entry.path());
        }
        version_dirs.sort();
        if version_limit_hit {
            scan.warnings.push(ReceiptWarning {
                code: "receiptLimitReached".to_string(),
                message: UiText::new("install.receipt.versionLimit")
                    .int("limit", MAX_VERSION_DIRS)
                    .text("path", engine_dir.to_string_lossy().to_string()),
                path: Some(engine_dir.to_string_lossy().into_owned()),
            });
        }

        for version_dir in version_dirs {
            if scan.receipts.len() >= MAX_RECEIPTS {
                scan.warnings.push(ReceiptWarning {
                    code: "receiptLimitReached".to_string(),
                    message: UiText::new("install.receipt.receiptLimit").int("limit", MAX_RECEIPTS),
                    path: Some(engines_root.to_string_lossy().into_owned()),
                });
                return scan;
            }
            let receipt_path = version_dir.join(RECEIPT_FILE_NAME);
            match std::fs::metadata(&receipt_path) {
                // Sin recibo: la carpeta de versión no es una instalación de
                // la app (no es basura que esta capa gestione: se omite).
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    scan.warnings.push(ReceiptWarning {
                        code: "receiptUnreadable".to_string(),
                        message: UiText::new("install.receipt.notQueried")
                            .text("path", receipt_path.to_string_lossy().to_string())
                            .text("error", error.to_string()),
                        path: Some(receipt_path.to_string_lossy().into_owned()),
                    });
                    continue;
                }
                Ok(metadata) => {
                    if metadata.len() > MAX_RECEIPT_BYTES {
                        scan.warnings.push(ReceiptWarning {
                            code: "receiptInvalid".to_string(),
                            message: UiText::new("install.receipt.tooLarge")
                                .text("path", receipt_path.to_string_lossy().to_string())
                                .int("limit", MAX_RECEIPT_BYTES),
                            path: Some(receipt_path.to_string_lossy().into_owned()),
                        });
                        continue;
                    }
                }
            }
            match std::fs::read(&receipt_path) {
                Err(error) => {
                    scan.warnings.push(ReceiptWarning {
                        code: "receiptUnreadable".to_string(),
                        message: UiText::new("install.receipt.notRead")
                            .text("path", receipt_path.to_string_lossy().to_string())
                            .text("error", error.to_string()),
                        path: Some(receipt_path.to_string_lossy().into_owned()),
                    });
                }
                Ok(bytes) => match validate_receipt_bytes(&bytes, engines_root, &receipt_path) {
                    Ok(receipt) => scan.receipts.push(receipt),
                    Err(warning) => scan.warnings.push(warning),
                },
            }
        }
    }
    scan
}

/// Valida un recibo leído: esquema conocido, versión e identificadores
/// válidos y ESTRUCTURA coherente con su ubicación (`<raíz>/<motor>/<versión>`
/// + entrypoint relativo seguro). Cualquier fallo es un aviso declarado (el
/// recibo se omite: nunca se actúa sobre un recibo corrupto).
fn validate_receipt_bytes(
    bytes: &[u8],
    engines_root: &Path,
    receipt_path: &Path,
) -> Result<StoredReceipt, ReceiptWarning> {
    let invalid = |message: UiText| ReceiptWarning {
        code: "receiptInvalid".to_string(),
        message: UiText::new("install.receipt.invalid")
            .text("path", receipt_path.to_string_lossy().to_string())
            .ui("reason", message),
        path: Some(receipt_path.to_string_lossy().into_owned()),
    };
    let receipt: StoredReceipt = serde_json::from_slice(bytes).map_err(|error| {
        invalid(UiText::new("install.receipt.schemaMismatch").text("error", error.to_string()))
    })?;
    if receipt.schema_version != RECEIPT_SCHEMA_VERSION {
        return Err(invalid(
            UiText::new("install.receipt.schemaVersion")
                .int("found", receipt.schema_version)
                .int("supported", RECEIPT_SCHEMA_VERSION),
        ));
    }
    if !is_valid_version(&receipt.version) {
        return Err(invalid(
            UiText::new("install.receipt.versionInvalid")
                .text("version", receipt.version.to_string()),
        ));
    }
    if EngineId::parse(&receipt.engine_id).is_err() {
        return Err(invalid(
            UiText::new("install.receipt.engineInvalid")
                .text("engine", receipt.engine_id.to_string()),
        ));
    }
    if receipt.installation_id.is_empty() || !super::store::is_valid_id(&receipt.installation_id) {
        return Err(invalid(UiText::new("install.receipt.idInvalid")));
    }
    // Estructura: la ruta del recibo debe ser exactamente la que le
    // corresponde (`<raíz>/<motor>/<versión>`): un recibo que apunte a otra
    // parte es corrupto o fue manipulado.
    let expected_dir = installation_dir(engines_root, &receipt.engine_id, &receipt.version);
    if Path::new(&receipt.install_dir) != expected_dir {
        return Err(invalid(
            UiText::new("install.receipt.locationMismatch")
                .text("path", receipt.install_dir.to_string())
                .text("expected", expected_dir.to_string_lossy().to_string()),
        ));
    }
    if receipt.exe_path().is_none() {
        return Err(invalid(UiText::new("install.receipt.entrypointInvalid")));
    }
    Ok(receipt)
}

// ---------------------------------------------------------------------------
// Limpieza de arranque y borrado seguro (T1.5A, corrección)
// ---------------------------------------------------------------------------

/// Informe de la limpieza de arranque: lo que se retiró y los avisos de lo
/// que NO se pudo retirar (los fallos se declaran, nunca se ocultan).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct StartupCleanupReport {
    /// Entradas de primer nivel retiradas (rutas completas).
    pub removed: Vec<String>,
    /// Entradas que no se pudieron retirar (motivo legible).
    pub warnings: Vec<String>,
}

/// Borra `path` SIN SEGUIR NUNCA enlaces ni puntos de reanálisis (T1.5A,
/// corrección): cada nodo se inspecciona con [`std::fs::symlink_metadata`]
/// (metadatos del propio nodo, no del destino); un enlace se borra como
/// enlace (nunca se entra en su destino) y un directorio real se recorre
/// aplicando la misma regla a cada hijo. Lo comparten la limpieza de
/// arranque (`.staging/`, `.trash/`), la desinstalación (la papelera) y —desde
/// T1.5B (`pub(crate)`)— la preparación del entorno Python, que retira una
/// `.venv` anterior no válida con la MISMA política (sin seguir enlaces).
pub(crate) fn remove_path_no_follow(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        // Enlace (simbólico o punto de reanálisis): se borra EL ENLACE,
        // nunca su destino. En Windows una junction/symlink de directorio
        // se retira con `remove_dir` (retira el enlace); en Unix un symlink
        // es un fichero (`remove_file`).
        if file_type.is_dir() {
            std::fs::remove_dir(path)
        } else {
            std::fs::remove_file(path)
        }
    } else if file_type.is_dir() {
        // Directorio real: primero los hijos (misma regla), después él.
        for entry in std::fs::read_dir(path)? {
            remove_path_no_follow(&entry?.path())?;
        }
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Borra una ruta SIN seguir enlaces, con reintentos acotados para los
/// errores TRANSITORIOS del sistema de archivos (T1.5B): el antivirus puede
/// retener un instante los ficheros de una `.venv` recién escrita (la
/// preparación borra la venv fallida/cancelada y la desinstalación borra la
/// instalación con su `.venv` dentro —árboles grandes y muchos ficheros—).
/// Mismos intentos y esperas que el paso final de T1.5A
/// ([`FsRetryPolicy`]); `NotFound` y los errores no transitorios se devuelven
/// de inmediato (reintentarlos no ayudaría); si persiste el transitorio, se
/// devuelve el último error REAL del sistema.
pub(crate) fn remove_path_no_follow_with_retries(
    path: &Path,
    policy: &FsRetryPolicy,
) -> std::io::Result<()> {
    let attempts = policy.attempts.max(1);
    let mut last_error: Option<std::io::Error> = None;
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(policy.delay);
        }
        match remove_path_no_follow(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(error),
            Err(error) if is_transient_fs_error(&error) => {
                last_error = Some(error);
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    // Reintentos agotados con errores transitorios: el último error REAL.
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::Other, "la ruta no se pudo borrar")
    }))
}

/// Limpia los restos de ejecuciones ANTERIORES dentro de
/// `<raíz>/.staging/` y `<raíz>/.trash/` al arrancar la app (T1.5A,
/// corrección): SOLO dentro de esas dos carpetas (nunca se toca nada más),
/// sin seguir nunca enlaces/puntos de reanálisis (cada nodo se inspecciona
/// con [`remove_path_no_follow`]). Las carpetas en sí se conservan (las
/// reutiliza el instalador); solo se retira su contenido.
///
/// Lo llama el arranque de la app (producción); las pruebas ejercitan la
/// MISMA lógica con fixtures. Lo que no se pueda retirar se declara como
/// aviso (fail-visible: nunca se oculta un fallo).
pub fn cleanup_startup_leftovers(engines_root: &Path) -> StartupCleanupReport {
    let mut report = StartupCleanupReport::default();
    for folder in [STAGING_DIR_NAME, TRASH_DIR_NAME] {
        let dir = engines_root.join(folder);
        // La carpeta no existe: nada que limpiar (no es un aviso).
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                report.warnings.push(format!(
                    "No se pudo leer «{}»: {}. Los restos continúan sin retirar.",
                    dir.to_string_lossy(),
                    error
                ));
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            match remove_path_no_follow(&path) {
                Ok(()) => report.removed.push(path.to_string_lossy().into_owned()),
                Err(error) => report.warnings.push(format!(
                    "No se pudo retirar el resto «{}»: {}.",
                    path.to_string_lossy(),
                    error
                )),
            }
        }
    }
    report
}

// ---------------------------------------------------------------------------
// Desinstalación (solo instalaciones hechas por la app)
// ---------------------------------------------------------------------------

/// ¿`child` está dentro de `parent`? Comparación POR COMPONENTES (no de
/// cadena: `C:\a\b` no contiene a `C:\a\b2`). En Windows los componentes se
/// comparan sin distinguir mayúsculas/minúsculas (las rutas de los diálogos
/// y las de los recibos pueden diferir de caso); en el resto, exacta.
fn path_is_within(child: &Path, parent: &Path) -> bool {
    let mut child_components = child.components();
    let mut parent_components = parent.components();
    loop {
        match (child_components.next(), parent_components.next()) {
            // Ambos agotados a la vez: rutas iguales → dentro.
            (None, None) => return true,
            // La hija se agota antes que la madre: es más corta → fuera.
            (None, Some(_)) => return false,
            // La madre se agota y la hija conserva componentes: la hija es
            // MÁS PROFUNDA que la madre → dentro.
            (Some(_), None) => return true,
            (Some(child_component), Some(parent_component)) => {
                #[cfg(windows)]
                let same = child_component
                    .as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&parent_component.as_os_str().to_string_lossy());
                #[cfg(not(windows))]
                let same = child_component == parent_component;
                if !same {
                    return false;
                }
            }
        }
    }
}

/// Qué impide desinstalar una instalación (está EN USO). `kind`:
/// `supervisor` (proceso en ejecución) o `profile` (perfil guardado que
/// apunta a la carpeta).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageBlocker {
    /// Fuente del uso (`supervisor` o `profile`).
    pub kind: &'static str,
    /// Detalle legible (para un perfil: «nombre» (id)).
    pub detail: UiText,
}

/// Referencia a un perfil guardado para la comprobación de uso (T1.5A,
/// corrección): solo se consumen su id, nombre y las rutas que señala —el
/// perfil JAMÁS se modifica—.
pub struct ProfileRef<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub exe_path: &'a Path,
    pub python_path: Option<&'a Path>,
    pub model_path: &'a Path,
}

/// Comprueba si una instalación está EN USO (T1.5A, corrección): el
/// supervisor ejecuta un ejecutable de esa carpeta (`supervisor_exe`: la
/// ruta del exe de la ejecución en curso, `None` si no hay ninguna) o un
/// perfil guardado apunta a ella. Función PURA sobre datos inyectados (sin
/// estado de Tauri: la glue del comando la alimenta); devuelve TODOS los
/// bloqueos encontrados (la interfaz reporta cuál(es) perfil(es), sin
/// modificar los perfiles).
pub fn find_in_use_blockers(
    install_dir: &Path,
    supervisor_exe: Option<&Path>,
    profiles: &[ProfileRef<'_>],
) -> Vec<UsageBlocker> {
    let mut blockers = Vec::new();
    if let Some(exe) = supervisor_exe {
        if path_is_within(exe, install_dir) {
            blockers.push(UsageBlocker {
                kind: "supervisor",
                detail: UiText::new("install.blocker.supervisorExecutable"),
            });
        }
    }
    for profile in profiles {
        let points_here = path_is_within(profile.exe_path, install_dir)
            || path_is_within(profile.model_path, install_dir)
            || profile
                .python_path
                .is_some_and(|python| path_is_within(python, install_dir));
        if points_here {
            blockers.push(UsageBlocker {
                kind: "profile",
                detail: UiText::new("install.blocker.profile")
                    .text("name", profile.name.to_string())
                    .text("id", profile.id.to_string()),
            });
        }
    }
    blockers
}

/// Construye el mensaje de `inUse` a partir de los bloqueos encontrados
/// (todos se listan: la interfaz reporta cuál(es) perfil(es) usan la
/// instalación).
pub fn in_use_message(blockers: &[UsageBlocker]) -> UiText {
    UiText::new("install.blocker.list").list(
        "items",
        blockers
            .iter()
            .map(|blocker| blocker.detail.clone())
            .collect(),
    )
}

/// Localiza la instalación hecha por la app con el identificador dado y
/// valida ESTRUCTURALMENTE su ruta (debe ser `<raíz>/<motor>/<versión>` con
/// motor y versión válidos —un recibo corrupto no puede dirigir una
/// operación fuera—). Devuelve el recibo validado.
///
/// Solo alcanza instalaciones CON recibo: las instalaciones detectadas por
/// otras fuentes (perfiles, directorios conocidos, PATH, carpetas del
/// usuario) no se tocan nunca por esta vía.
pub fn locate_installation(
    engines_root: &Path,
    installation_id: &str,
) -> Result<StoredReceipt, InstallError> {
    let scan = scan_receipts(engines_root);
    let receipt = scan
        .receipts
        .iter()
        .find(|receipt| receipt.installation_id == installation_id)
        .ok_or_else(|| InstallError::InstallationNotFound(installation_id.to_string()))?
        .clone();
    // Validación estructural (defensa en profundidad: el escaneo ya la hizo,
    // pero toda operación sobre la ruta se merece su propia comprobación).
    let expected_dir = installation_dir(engines_root, &receipt.engine_id, &receipt.version);
    if Path::new(&receipt.install_dir) != expected_dir {
        return Err(InstallError::Storage(
            UiText::new("install.reason.receiptPathMismatch")
                .text("path", receipt.install_dir.to_string())
                .text("expected", expected_dir.to_string_lossy().to_string()),
        ));
    }
    Ok(receipt)
}

/// Ruta única de la papelera para una instalación: `<papelera>/<id>` y, si
/// ya existe un resto con ese nombre (una desinstalación anterior que no
/// pudo completarse), `<papelera>/<id>-<nanos>` (nunca se sobrescribe).
fn unique_trash_path(trash_root: &Path, installation_id: &str) -> PathBuf {
    let candidate = trash_root.join(installation_id);
    if !candidate.exists() {
        return candidate;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    trash_root.join(format!("{installation_id}-{nanos:x}"))
}

/// Desinstala la instalación hecha por la app con el identificador dado
/// (T1.5A, corrección — desinstalación SEGURA):
///
/// 1. Localiza el recibo y valida ESTRUCTURALMENTE la ruta (ver
///    [`locate_installation`]).
/// 2. RENOMBRA el directorio de instalación a `engines/.trash/<id>` ANTES
///    de borrar nada (nunca se borra de golpe: el rename es atómico y el
///    contenido intacto hasta el último momento).
/// 3. Borra desde la papelera con [`remove_path_no_follow`]: sin seguir
///    nunca enlaces/puntos de reanálisis.
///
/// Las comprobaciones de USO (`inUse`: supervisor/perfiles) las hace el
/// comando IPC ANTES de llamar a esta función (necesitan el estado de
/// Tauri); esta función es la ejecución estructural ya autorizada. Solo
/// alcanza instalaciones CON recibo: las detectadas por otras fuentes no se
/// tocan nunca por esta vía.
pub fn uninstall_receipt(
    engines_root: &Path,
    installation_id: &str,
    now: u64,
) -> Result<UninstallReport, InstallError> {
    let receipt = locate_installation(engines_root, installation_id)?;
    let install_dir = PathBuf::from(&receipt.install_dir);
    // 2. Rename a la papelera (mismo volumen: la papelera vive dentro de la
    //    raíz de instalaciones).
    let trash_root = engines_root.join(TRASH_DIR_NAME);
    std::fs::create_dir_all(&trash_root).map_err(storage_error)?;
    let trash_path = unique_trash_path(&trash_root, &receipt.installation_id);
    std::fs::rename(&install_dir, &trash_path).map_err(|error| {
        InstallError::Storage(
            UiText::new("install.reason.notMovedToTrash")
                .text("path", trash_path.to_string_lossy().to_string())
                .text("error", error.to_string()),
        )
    })?;
    // 3. Borrado seguro desde la papelera (sin seguir enlaces; T1.5B: con
    //    los mismos reintentos transitorios —la instalación puede llevar una
    //    `.venv` dentro: árbol grande y muchos ficheros que el antivirus
    //    puede retener un instante—).
    if let Err(error) = remove_path_no_follow_with_retries(&trash_path, &FsRetryPolicy::default()) {
        return Err(InstallError::Storage(
            UiText::new("install.reason.notDeletedFromTrash")
                .text("path", trash_path.to_string_lossy().to_string())
                .text("error", error.to_string()),
        ));
    }
    Ok(UninstallReport {
        installation_id: receipt.installation_id,
        engine_id: receipt.engine_id,
        version: receipt.version,
        install_dir: receipt.install_dir,
        removed_at_ms: now,
    })
}

// ---------------------------------------------------------------------------
// Comandos IPC (la interfaz solo envía `engineId` + `version`)
// ---------------------------------------------------------------------------

/// Error devuelto a la interfaz por los comandos de instalación: código
/// estable (camelCase, [`InstallError::code`]) + mensaje legible en español.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallCommandError {
    pub code: String,
    pub message: UiText,
}

impl From<InstallError> for InstallCommandError {
    fn from(error: InstallError) -> Self {
        Self {
            code: error.code(),
            message: error.text(),
        }
    }
}

/// Resolución del paquete a instalar: salida de la función pura de
/// resolución, que el comando consume para construir el [`InstallContext`].
#[derive(Debug)]
pub struct InstallResolution<'a> {
    /// Release conservada del catálogo con la versión pedida.
    pub release: &'a CatalogRelease,
    /// Asset recomendado por el evaluador (nombre, id, digest, URL, tamaño).
    pub asset: &'a CatalogAsset,
    /// Paquete del manifiesto que casa con el asset (archive + entrypoint).
    pub package: &'a ManifestPackage,
    /// SHA-256 parseado del digest publicado (forma estricta validada).
    pub digest: [u8; 32],
    /// Tope de la descarga: `min(tamaño publicado por la fuente, tope
    /// absoluto 2 GiB)`. Lo recibido nunca puede superar el tamaño
    /// publicado (`sizeExceeded`).
    pub download_max_bytes: u64,
    /// Paquetes que se descargan con él, con las mismas exigencias.
    pub companions: Vec<CompanionAsset<'a>>,
    /// Bibliotecas de otro que necesita en este equipo (T11).
    pub libraries: Vec<&'a PinnedLibrary>,
}

/// Formatea bytes para un mensaje legible (GiB/MiB con un decimal + el valor
/// exacto entre paréntesis). Solo se usa en mensajes de error (espacio en
/// disco): la cifra exacta viaja siempre para que el mensaje sea verificable.
/// `pub(crate)`: lo reutiliza la preparación del entorno Python (T1.5B) para
/// el mismo mensaje de espacio insuficiente.
pub(crate) fn format_bytes_hint(bytes: u64) -> UiText {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;
    if bytes >= GIB {
        UiText::new("common.bytes.gib")
            .num("gib", bytes as f64 / GIB as f64)
            .int("bytes", bytes)
    } else {
        UiText::new("common.bytes.mib")
            .num("mib", bytes as f64 / MIB as f64)
            .int("bytes", bytes)
    }
}

/// Comprobación previa de espacio en disco (T1.5A, ANTES de descargar):
/// compara el espacio libre del volumen de destino (hecho de T1.4B:
/// `disk_free_bytes`, el volumen de la carpeta de datos de la app donde se
/// instala) con la estimación DECLARADA (`DISK_SPACE_FACTOR` × el tamaño
/// publicado). Si NO cabe → `insufficientSpace` con un mensaje claro.
///
/// Si el espacio libre es `None` (el sondeo no lo determined), la comprobación
/// NO puede hacerse: no bloquea la instalación (la descarga tiene su propio
/// tope y la extracción, los suyos). Solo se rechaza cuando SE SABE que no
/// cabe («si no cabe → insufficientSpace»).
fn check_disk_space(facts: &SystemFacts, published_size: u64) -> Result<(), InstallError> {
    let Some(free) = facts.disk_free_bytes else {
        return Ok(());
    };
    let needed = published_size.saturating_mul(DISK_SPACE_FACTOR);
    if free < needed {
        return Err(InstallError::InsufficientSpace(
            UiText::new("install.reason.spaceEstimate")
                .ui("needed", format_bytes_hint(needed))
                .int("factor", DISK_SPACE_FACTOR)
                .ui("size", format_bytes_hint(published_size))
                .ui("free", format_bytes_hint(free)),
        ));
    }
    Ok(())
}

/// Resolución PURA del paquete a instalar (sin Tauri, sin red, sin disco):
/// dado el catálogo conservado, el manifiesto, los hechos del equipo y sus
/// dependencias, encuentra la release con la versión pedida y su paquete
/// recomendado.
///
/// Reglas (fail-closed):
/// - La versión debe ser un componente de ruta válido.
/// - Solo se instala si el estado GLOBAL del paquete recomendado es
///   `compatible` (un paquete `unverified` NO se instala: no se afirma
///   compatibilidad sin evidencia completa).
/// - La fuente debe publicar digest sha256 con forma reconocida: sin digest
///   verifiable no hay instalación (no existe «instalar sin verificar»).
/// - La fuente debe publicar el tamaño del paquete: sin tamaño no se puede
///   acotar la descarga ni estimar el espacio (no se instala a ciegas).
/// - Debe haber espacio en el volumen de destino para la estimación
///   declarada (5× el tamaño publicado): si no cabe, `insufficientSpace`.
/// - El asset recomendado debe estar en la release y cruzar con el paquete
///   declarado del manifiesto (glob revalidado: defensa en profundidad).
pub fn resolve_install_package<'a>(
    releases: &'a [CatalogRelease],
    manifest: &'a EngineManifest,
    facts: &SystemFacts,
    dependencies: &[super::dependencies::DependencyCheckResult],
    version: &str,
) -> Result<InstallResolution<'a>, InstallError> {
    resolve_install_package_with(releases, manifest, facts, dependencies, version, false)
}

/// [`resolve_install_package`] con la elección explícita del usuario (T6,
/// 1c): con `accept_incompatible`, si la release no tiene paquete
/// recomendado se usa el que la evaluación declara instalable «de todos
/// modos» (lo único que falla es la tarjeta gráfica). Las demás reglas
/// —plataforma, rango, dependencias, digest, tamaño, espacio— no cambian.
pub fn resolve_install_package_with<'a>(
    releases: &'a [CatalogRelease],
    manifest: &'a EngineManifest,
    facts: &SystemFacts,
    dependencies: &[super::dependencies::DependencyCheckResult],
    version: &str,
    accept_incompatible: bool,
) -> Result<InstallResolution<'a>, InstallError> {
    // Versión como componente de ruta (defensa en profundidad).
    if !is_valid_version(version) {
        return Err(InstallError::InvalidVersion);
    }
    // Release conservada con esa versión analizada.
    let release = releases
        .iter()
        .find(|release| release.version.as_deref() == Some(version))
        .ok_or_else(|| InstallError::ReleaseNotFound(version.to_string()))?;
    // Evaluación con LOS MISMOS insumos que `engine_compatibility`: una sola
    // fuente de verdad del veredicto de compatibilidad.
    let compatibility = evaluate_release(manifest, facts, release, dependencies);
    let at_own_risk = if accept_incompatible {
        compatibility.installable_anyway
    } else {
        None
    };
    let accepted = at_own_risk.is_some();
    let recommended = compatibility.recommended.or(at_own_risk).ok_or_else(|| {
        InstallError::NotCompatible(UiText::new("install.reason.noPackageForMachine"))
    })?;
    if recommended.status != PackageStatus::Compatible && !accepted {
        return Err(InstallError::NotCompatible(recommended.detail.clone()));
    }
    // Asset recomendado por nombre (el evaluador lo derivó de la release).
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == recommended.asset_name)
        .ok_or_else(|| {
            InstallError::PackageMismatch(
                UiText::new("install.reason.assetGone")
                    .text("name", recommended.asset_name.to_string()),
            )
        })?;
    let digest = published_digest(asset)?;
    // Paquete del manifiesto que casa con el asset (índice del evaluador +
    // revalidación del glob: defensa en profundidad).
    let package = manifest
        .packages
        .get(recommended.package_index)
        .ok_or_else(|| {
            InstallError::PackageMismatch(
                UiText::new("install.reason.packageNotDeclared")
                    .int("index", recommended.package_index),
            )
        })?;
    if !glob_matches(&package.name_pattern, &asset.name) {
        return Err(InstallError::PackageMismatch(
            UiText::new("install.reason.globMismatch")
                .text("name", asset.name.to_string())
                .text("pattern", package.name_pattern.to_string()),
        ));
    }
    // Tamaño publicado por la fuente: OBLIGATORIO (igual que el digest). Sin
    // tamaño publicado no se puede acotar la descarga ni estimar el espacio:
    // no se instala (ya no existe la vía «tope fijo sin tamaño publicado»).
    let published_size = asset.size_bytes.ok_or(InstallError::SizeMissing)?;
    let companions = super::requirements::companion_assets(package, release)
        .map_err(|pattern| {
            InstallError::PackageMismatch(
                UiText::new("compat.asset.companionMissing").text("pattern", pattern),
            )
        })?
        .into_iter()
        .map(|asset| {
            Ok(CompanionAsset {
                asset,
                digest: published_digest(asset)?,
                max_bytes: asset
                    .size_bytes
                    .ok_or(InstallError::SizeMissing)?
                    .min(MAX_ABSOLUTE_DOWNLOAD_BYTES),
            })
        })
        .collect::<Result<Vec<_>, InstallError>>()?;
    let architectures: Vec<String> = facts
        .gpus
        .iter()
        .filter(|gpu| gpu.memory_kind == GpuMemoryKind::Vram)
        .filter_map(|gpu| gpu.architecture.clone())
        .collect();
    let libraries = package.libraries_for(&architectures);
    // Comprobación previa de espacio en disco (ANTES de descargar): la
    // estimación declarada (`DISK_SPACE_FACTOR` × el tamaño publicado) contra el espacio libre
    // del volumen de destino. Si no cabe, no se descarga nada.
    let all_bytes = companions
        .iter()
        .map(|item| item.max_bytes)
        .chain(libraries.iter().map(|library| library.size_bytes))
        .fold(published_size, u64::saturating_add);
    check_disk_space(facts, all_bytes)?;
    // Tope de descarga: lo recibido nunca puede superar el tamaño publicado;
    // el tope absoluto (2 GiB) es una red de seguridad ante un paquete
    // anómalo (el mínimo de ambos manda).
    let download_max_bytes = published_size.min(MAX_ABSOLUTE_DOWNLOAD_BYTES);
    Ok(InstallResolution {
        release,
        asset,
        package,
        digest,
        download_max_bytes,
        companions,
        libraries,
    })
}

/// Digest publicado de un asset: sin digest verificable no se instala.
fn published_digest(asset: &CatalogAsset) -> Result<[u8; 32], InstallError> {
    let raw = asset.digest.as_deref().ok_or(InstallError::DigestMissing)?;
    parse_digest(raw).ok_or_else(|| InstallError::DigestInvalid(raw.to_string()))
}

/// Resuelve la carpeta de datos LOCAL de la app y comprueba su ámbito
/// autorizado: las instalaciones hechas por la app viven en `<base>/engines/`
/// (Windows: `%LOCALAPPDATA%\<identificador>`, la carpeta Local —nunca
/// Roaming—). No se piden permisos de administrador y las instalaciones
/// existentes del usuario no se tocan.
///
/// `pub(crate)`: desde T1.5B la reutiliza la preparación del entorno Python
/// (`engines/prepare.rs`): la preparación opera sobre la MISMA raíz que la
/// instalación y la desinstalación (una sola fuente de verdad del destino).
pub(crate) fn resolve_install_base(app: &tauri::AppHandle) -> Result<PathBuf, InstallError> {
    let base = app.path().app_local_data_dir().map_err(|error| {
        InstallError::Storage(
            UiText::new("install.reason.dataFolder").text("error", error.to_string()),
        )
    })?;
    if let Some(block) = scope_block(&base, true) {
        return Err(InstallError::OutsideScope(block.ui_reason()));
    }
    Ok(base)
}

/// Raíz de las instalaciones creadas por la app (`<carpeta de datos
/// local>/engines`, T1.5A): la resuelven los consumidores de SOLO LECTURA
/// (descubrimiento y catálogo) para reportar las instalaciones hechas por la
/// app. `None` si la carpeta de datos local no se puede resolver o queda
/// fuera del ámbito autorizado: en ese caso no hay instalaciones de la app
/// que reportar (el descubrimiento nunca falla por esto; el comando de
/// instalación sí lo declara como error).
pub fn app_installation_root(app: &tauri::AppHandle) -> Option<PathBuf> {
    let base = app.path().app_local_data_dir().ok()?;
    if scope_block(&base, true).is_some() {
        return None;
    }
    Some(engines_root(&base))
}

/// Comando IPC: instala el paquete recomendado para este equipo de una
/// versión del catálogo conservado de un motor (T1.5A).
///
/// La interfaz solo envía `engineId` + `version` (+ el canal opcional de
/// progreso): la URL de descarga, el asset, el digest, el tipo de archive y
/// la ruta de instalación los resuelve Rust desde el registro, el
/// manifiesto, el catálogo conservado y la fuente tipada. La instalación
/// solo procede si el estado GLOBAL del paquete recomendado es
/// `compatible` Y la fuente publica su digest sha256.
/// **Nunca se ejecuta nada**: ni el motor, ni Python, ni pip (la
/// preparación del entorno de Python es T1.5B).
///
/// T1.5A (corrección): una sola instalación a la vez (la segunda
/// concurrente recibe `installInProgress`), progreso por
/// [`tauri::ipc::Channel`] (≤4 actualizaciones/s de bytes), cancelación
/// colaborativa ([`engine_install_cancel`]) y estado recuperable en un
/// remontaje ([`engine_install_status`]).
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_install(
    app: tauri::AppHandle,
    cache: State<'_, CatalogCache>,
    facts_cache: State<'_, SystemFactsCache>,
    manager: State<'_, InstallManager>,
    engine_id: String,
    version: String,
    // T6 (1c): «Instalar de todos modos» (elección expresa del usuario tras
    // la confirmación). Ausente = `false`: la regla de siempre.
    accept_incompatible: Option<bool>,
    // T11: cambiar el paquete instalado de esa versión por el de este equipo.
    // Ausente = `false`: una versión instalada no se toca.
    replace: Option<bool>,
    on_progress: tauri::ipc::Channel<InstallProgressDto>,
) -> Result<InstallReport, InstallCommandError> {
    // Plaza de instalación en curso: una segunda instalación concurrente
    // se rechaza con `installInProgress` (no se encolan ni sustituyen).
    let guard = manager
        .begin(&engine_id, &version, now_ms())
        .map_err(InstallCommandError::from)?;
    // Puente de progreso: canal de la invocación + instantánea del manager
    // (bytes limitados a ≤4/s; fases siempre emitidas).
    let bridge = Arc::new(InstallProgressBridge::new(
        Some(on_progress),
        Arc::clone(&guard.progress),
    ));
    let result = run_install_job(
        &app,
        &cache,
        &facts_cache,
        &bridge,
        &guard.cancel,
        &engine_id,
        &version,
        accept_incompatible.unwrap_or(false),
        replace.unwrap_or(false),
    )
    .await;
    // El guard libera la plaza al caer (éxito, error o unwind).
    drop(guard);
    result.map_err(InstallCommandError::from)
}

/// Comando IPC: cancela la instalación en curso (T1.5A, corrección). La
/// cancelación es COLABORATIVA: la descarga recoge el token entre chunks y
/// la extracción entre entradas; la preparación se limpia, la plaza se
/// libera y el rechazo viaja con el código `cancelled`. Devuelve `true` si
/// había instalación que cancelar; `false` si no había ninguna en curso.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn engine_install_cancel(manager: State<'_, InstallManager>) -> bool {
    manager.cancel()
}

/// Comando IPC: estado de la instalación en curso (T1.5A, corrección). La
/// interfaz lo usa en el MONTAJE para recuperar el estado (qué motor y
/// versión se están instalando + último progreso conocido) y para ofrecer
/// la cancelación. Sin efectos secundarios: solo lectura del manager.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn engine_install_status(manager: State<'_, InstallManager>) -> InstallStatusDto {
    manager.status()
}

/// Cuerpo de la instalación (separado del wrapper IPC para que el error
/// tipado viaje sin anotaciones repetidas): resolución desde el registro +
/// el catálogo conservado + evaluación de compatibilidad, y ejecución del
/// pipeline con el puente de progreso y el token de cancelación de la
/// plaza reservada.
#[allow(clippy::too_many_arguments)]
async fn run_install_job(
    app: &tauri::AppHandle,
    cache: &CatalogCache,
    facts_cache: &SystemFactsCache,
    bridge: &Arc<InstallProgressBridge>,
    cancel: &Arc<AtomicBool>,
    engine_id: &str,
    version: &str,
    accept_incompatible: bool,
    replace: bool,
) -> Result<InstallReport, InstallError> {
    // 1. Motor del registro (rechazo explícito, nunca selección
    //    silenciosa; misma vía que el catálogo y la compatibilidad).
    let id = EngineId::parse(engine_id)
        .map_err(|_| InstallError::UnknownEngine(engine_id.to_string()))?;
    let definition = EngineRegistry::builtin()
        .get(&id)
        .cloned()
        .ok_or_else(|| InstallError::UnknownEngine(engine_id.to_string()))?;
    if !definition.is_functional() {
        return Err(InstallError::EngineNotInstallable(
            UiText::new("install.reason.enginePlanned")
                .text("engine", definition.display_name.to_string()),
        ));
    }
    // 2. Fuente oficial tipada (la URL de descarga se construye desde ella;
    //    el dato crudo del catálogo solo se contrasta contra su forma).
    let source = definition.source.clone().ok_or_else(|| {
        InstallError::EngineNotInstallable(
            UiText::new("install.reason.engineNoSource")
                .text("engine", definition.display_name.to_string()),
        )
    })?;
    // 3. Manifiesto incorporado del motor (sin él no se instala nada).
    let manifest = match super::manifest::load_builtin(definition.id.as_str()) {
        Ok(Some(manifest)) => manifest,
        Ok(None) => {
            return Err(InstallError::EngineNotInstallable(
                UiText::new("install.reason.engineNoManifest")
                    .text("engine", definition.display_name.to_string()),
            ));
        }
        Err(error) => {
            return Err(InstallError::EngineNotInstallable(
                UiText::new("install.reason.engineInvalidManifest")
                    .text("engine", definition.display_name.to_string())
                    .text("error", error.to_string()),
            ));
        }
    };
    // 4. Carpeta de datos LOCAL de la app (ámbito autorizado comprobado).
    let base = resolve_install_base(app)?;
    let root = engines_root(&base);
    // 5. Hechos del equipo + dependencias: LOS MISMOS insumos que
    //    `engine_compatibility` (una sola fuente de verdad del veredicto).
    let facts = crate::system::ipc::resolve_system_facts(app, facts_cache, false)
        .await
        .map_err(InstallError::Internal)?
        .facts;
    let (dependencies, _dependency_notes) =
        super::requirements::machine_dependency_context(&manifest, &facts)
            .await
            .map_err(InstallError::Internal)?;
    // 6. Resolución del paquete a instalar (versión del catálogo conservado
    //    + evaluación de compatibilidad + digest publicado).
    let releases = cache.cached_releases(definition.id.as_str());
    let resolution = resolve_install_package_with(
        &releases,
        &manifest,
        &facts,
        &dependencies,
        version,
        accept_incompatible,
    )?;
    if replace {
        check_replaceable(app, &root, id.as_str(), version)?;
    }
    // 7. Instalación (descarga verificada + extracción segura + recibo +
    //    rename atómico). La descarga es asíncrona; la fase bloqueante
    //    (extracción, recibo, rename) corre en el pool de bloqueo. El
    //    puente de progreso y el token de cancelación viajan con la plaza.
    let context = InstallContext {
        engines_root: &root,
        engine_id: &id,
        source: &source,
        version,
        release: resolution.release,
        asset: resolution.asset,
        package: resolution.package,
        digest: resolution.digest,
        download_max_bytes: resolution.download_max_bytes,
        companions: resolution.companions,
        libraries: resolution.libraries,
        replace,
        progress: Some(Arc::clone(bridge)),
        cancel: Some(Arc::clone(cancel)),
        now_ms: now_ms(),
    };
    let mut report = install_package(&GithubAssetDownloadTransport::new(), &context).await?;
    // 8. T1.5B — Flujo continuo: al terminar la instalación, la preparación
    //    del entorno Python de las dependencias `appManaged` empieza SOLA,
    //    como fases más de la MISMA operación (mismo token de cancelación y
    //    mismo canal de progreso). Un fallo de preparación NO deshace la
    //    instalación (ya está publicada con su recibo): se declara en el
    //    resultado y «Preparar» la reintenta.
    report.preparation =
        run_continuous_preparation(app, &report, &manifest, &facts, bridge, cancel).await;
    Ok(report)
}

/// ¿Se puede cambiar el paquete de esa versión? Lo instaló ForJalAI, y no está en marcha. Que lo usen
/// perfiles no importa: la carpeta es la misma, y siguen valiendo (T11).
fn check_replaceable(
    app: &tauri::AppHandle,
    root: &Path,
    engine_id: &str,
    version: &str,
) -> Result<(), InstallError> {
    let install_dir = installation_dir(root, engine_id, version);
    let ours = scan_receipts(root)
        .receipts
        .iter()
        .any(|receipt| Path::new(&receipt.install_dir) == install_dir);
    if !ours {
        return Err(InstallError::InstallationNotFound(format!(
            "{engine_id} {version}"
        )));
    }
    let running: Vec<UsageBlocker> = collect_usage_blockers(app, &install_dir)?
        .into_iter()
        .filter(|blocker| blocker.kind == "supervisor")
        .collect();
    if running.is_empty() {
        Ok(())
    } else {
        Err(InstallError::InUse(in_use_message(&running)))
    }
}

/// T1.5B — Observador del flujo continuo: mapifica las fases y el conteo de
/// paquetes de la preparación a las fases de la instalación del MISMO canal
/// de progreso (la preparación es fase más de la misma operación; ver
/// [`super::prepare`]). Los códigos de fase son los del propio módulo de
/// preparación (`creatingEnvironment`/`installingPackages`/
/// `verifyingEnvironment`): una sola convención entre instalación y
/// preparación.
struct PreparationFlowObserver(Arc<InstallProgressBridge>);

impl super::prepare::PrepareObserver for PreparationFlowObserver {
    fn progress(&self, progress: super::prepare::PrepareProgressDto) {
        let phase = match progress.phase {
            super::prepare::PreparePhase::CreatingEnvironment => {
                Some(InstallPhase::CreatingEnvironment)
            }
            super::prepare::PreparePhase::InstallingPackages => {
                Some(InstallPhase::InstallingPackages)
            }
            super::prepare::PreparePhase::VerifyingEnvironment => {
                Some(InstallPhase::VerifyingEnvironment)
            }
            // Strata (T1.7A): INALCANZABLE —este observador pertenece al
            // flujo continuo de preparación (venv de Python), y la
            // preparación continua de Strata NO se ejecuta (su manifiesto no
            // declara dependencias `appManaged` de Python:
            // `run_continuous_preparation` devuelve `None`). Si una fase
            // futura cambiara eso, la actualización del motor necesitaría su
            // PROPIA fase de instalación (cambio de contrato), no mapearse
            // sobre otra: se registra NADA antes que mentir.
            super::prepare::PreparePhase::UpdatingEngine => None,
        };
        // Fase sin equivalente en el contrato de instalación: no se registra
        // (ver el comentario de UpdatingEngine).
        let Some(phase) = phase else { return };
        match (progress.packages_collected, progress.packages_total) {
            // Conteo «X de Y» REAL de la salida de pip: viaja con la fase.
            (Some(collected), Some(total)) => {
                self.0.record_with_counts(phase, collected, total);
            }
            (None, _) => self.0.phase(phase),
            // Degenerado (total sin collected): se declara la fase sola.
            (Some(_), None) => self.0.phase(phase),
        }
    }
}

/// T1.5B — Preparación del entorno Python después de una instalación
/// completada (flujo continuo). Devuelve el resultado que viaja en el
/// informe de instalación:
/// - `None`: el motor no declara dependencias `appManaged` de Python (no hay
///   nada que preparar; declarado, nunca simulado).
/// - [`PreparationOutcome`]: el resultado de la preparación (lista,
///   preparada con componentes `userAction` pendientes, fallida o
///   cancelada). La instalación SIEMPRE existe: un fallo de preparación no
///   la deshace.
///
/// Reutiliza TODA la política de la preparación independiente
/// ([`super::prepare`]): recibo (la identidad viene del informe recién
/// emitido), comprobación de uso, Python base de los hechos del sistema y el
/// MISMO núcleo de ejecución. Los hechos del sistema son los ya resueltos por
/// la instalación (una sola fuente de verdad del veredicto).
async fn run_continuous_preparation(
    app: &tauri::AppHandle,
    report: &InstallReport,
    manifest: &EngineManifest,
    facts: &SystemFacts,
    bridge: &Arc<InstallProgressBridge>,
    cancel: &Arc<AtomicBool>,
) -> Option<PreparationOutcome> {
    use super::prepare::{
        PreparationDeclaration, PrepareError, PreparePlan, PrepareTimeouts, RealTaskRunner,
        select_python_base,
    };
    // 1. Qué declara el manifiesto (qué se prepara y con qué mínimos).
    let spec = match super::prepare::preparation_declaration(manifest) {
        PreparationDeclaration::Nothing => return None,
        PreparationDeclaration::Incomplete(reason) => {
            let error = PrepareError::ManifestIncomplete(reason);
            return Some(PreparationOutcome::Failed {
                code: error.code(),
                message: error.text(),
            });
        }
        PreparationDeclaration::Needed(spec) => spec,
    };
    // 2. Comprobación de uso (misma política que la desinstalación: no se
    //    modifica la .venv con un motor en ejecución o un perfil apuntando
    //    a la carpeta).
    let install_dir = PathBuf::from(&report.install_dir);
    let blockers = match collect_usage_blockers(app, &install_dir) {
        Ok(blockers) => blockers,
        Err(error) => {
            let error = PrepareError::Storage(UiText::literal(error.to_string()));
            return Some(PreparationOutcome::Failed {
                code: error.code(),
                message: error.text(),
            });
        }
    };
    if !blockers.is_empty() {
        let error = PrepareError::InUse(in_use_message(&blockers));
        return Some(PreparationOutcome::Failed {
            code: error.code(),
            message: error.text(),
        });
    }
    // 3. Python base ELEGIBLE (ruta absoluta + evidencia de archivo +
    //    versión ≥ mínimo). Sin él NO se ejecuta nada.
    let Some(python_base) = select_python_base(facts, &spec.python_min) else {
        let error =
            PrepareError::PythonBaseMissing(super::prepare::python_base_guidance(&spec.python_min));
        return Some(PreparationOutcome::Failed {
            code: error.code(),
            message: error.text(),
        });
    };
    // 4. Ejecutable de la instalación (para la repetición de la comprobación
    //    de T1.4C). El informe lo trae del entrypoint verificado de la carga.
    if report.exe_path.is_empty() {
        let error = PrepareError::Internal(UiText::new("prepare.reason.noExecutable"));
        return Some(PreparationOutcome::Failed {
            code: error.code(),
            message: error.text(),
        });
    }
    let exe_path = PathBuf::from(&report.exe_path);
    // 5. Núcleo de la preparación en el pool de bloqueo (lanza procesos: el
    //    hilo del runtime de Tauri nunca se bloquea).
    let plan = PreparePlan {
        installation_id: report.installation_id.clone(),
        engine_id: report.engine_id.clone(),
        version: report.version.clone(),
        install_dir,
        exe_path,
        spec,
        python_base: PathBuf::from(&python_base.exe_path),
        python_version: python_base
            .version
            .clone()
            .unwrap_or_else(|| "desconocida".to_string()),
        facts: facts.clone(),
        observer: Some(Arc::new(PreparationFlowObserver(Arc::clone(bridge)))),
        cancel: Some(Arc::clone(cancel)),
        timeouts: PrepareTimeouts::default(),
    };
    match tauri::async_runtime::spawn_blocking(move || {
        super::prepare::run_preparation(&plan, &RealTaskRunner)
    })
    .await
    {
        Ok(Ok(prepare_report)) => {
            if prepare_report.ready {
                Some(PreparationOutcome::Ready {
                    report: prepare_report,
                })
            } else {
                Some(PreparationOutcome::Prepared {
                    report: prepare_report,
                })
            }
        }
        Ok(Err(error)) => Some(match error {
            // La cancelación NO es un fallo: se declara como tal (la
            // instalación sigue existiendo; «Preparar» la reintenta).
            PrepareError::Cancelled => PreparationOutcome::Cancelled {
                message: error.text(),
            },
            other => PreparationOutcome::Failed {
                code: other.code(),
                message: other.text(),
            },
        }),
        Err(error) => Some(PreparationOutcome::Failed {
            code: PrepareError::Internal(
                UiText::new("prepare.reason.taskFailed").text("error", error.to_string()),
            )
            .code(),
            message: UiText::new("prepare.error.taskFailed").text("error", error.to_string()),
        }),
    }
}

/// Comprueba si la instalación está EN USO (T1.5A, corrección): glue entre
/// el estado de Tauri (supervisor de procesos + los tres almacenes de
/// perfiles: Basalt, Strata y llama.cpp) y [`usage_blockers`].
///
/// - **Supervisor**: si hay una ejecución en curso (`Starting`/`Ready`/
///   `Stopping`), su `run_label` es el id del perfil que la lanzó; se
///   resuelve su exe y se comprueba si está dentro de la carpeta.
///   Fail-closed: si el supervisor ejecuta pero el perfil ya no se puede
///   resolver (o no hay etiqueta), se declara en uso (el proceso existe;
///   no puede verificarse su ruta).
/// - **Perfiles guardados**: cualquiera, sea del motor que sea, que apunte
///   (programa, Python o modelo) a la carpeta bloquea la desinstalación; se
///   REPORTA cuál(es), sin modificar los perfiles.
///
/// Un almacén de perfiles ilegible impide completar la comprobación: se
/// declara como error de almacenamiento (fail-closed: no se desinstala sin
/// poder verificar el uso).
///
/// `pub(crate)`: desde T1.5B la reutiliza la preparación del entorno Python
/// (`engines/prepare.rs`): modificar la carpeta de una instalación también
/// exige comprobar que no está EN USO (misma política que la desinstalación).
pub(crate) fn collect_usage_blockers(
    app: &tauri::AppHandle,
    install_dir: &Path,
) -> Result<Vec<UsageBlocker>, InstallError> {
    let supervisor = app.state::<Arc<Supervisor>>();
    usage_blockers(
        install_dir,
        &supervisor.status(),
        supervisor.running_program().as_deref(),
        &app.state::<ProfileStore>(),
        &app.state::<StrataProfileStore>(),
        &app.state::<LlamaProfileStore>(),
    )
}

/// Núcleo de [`collect_usage_blockers`], sin estado de Tauri.
///
/// `running` = el programa en marcha, que puede no ser el del perfil: mientras se prueba una versión
/// nueva, el perfil aún dice la suya, y hacen falta las dos (T16).
fn usage_blockers(
    install_dir: &Path,
    status: &SupervisorStatus,
    running: Option<&Path>,
    basalt: &ProfileStore,
    strata: &StrataProfileStore,
    llama: &LlamaProfileStore,
) -> Result<Vec<UsageBlocker>, InstallError> {
    let not_checked = |error: UiText| {
        InstallError::Storage(UiText::new("install.reason.usageNotChecked").ui("error", error))
    };
    let basalt = basalt.list().map_err(|error| not_checked(error.text()))?;
    let strata = strata.list().map_err(|error| not_checked(error.text()))?;
    let llama = llama.list().map_err(|error| not_checked(error.text()))?;
    // Basalt primero: es el orden en que se busca un perfil en toda la app.
    let profiles: Vec<ProfileRef<'_>> = basalt
        .iter()
        .map(|stored| ProfileRef {
            id: &stored.profile.id,
            name: &stored.profile.name,
            exe_path: &stored.profile.exe_path,
            python_path: stored.profile.python_path.as_deref(),
            model_path: &stored.profile.model_path,
        })
        .chain(strata.iter().map(|stored| ProfileRef {
            id: &stored.profile.id,
            name: &stored.profile.name,
            // Todo lo que Strata ejecuta sale de la raíz de su instalación.
            exe_path: Path::new(&stored.profile.install_root),
            python_path: None,
            model_path: Path::new(&stored.profile.run_config),
        }))
        .chain(llama.iter().map(|stored| ProfileRef {
            id: &stored.profile.id,
            name: &stored.profile.name,
            exe_path: Path::new(&stored.profile.exe_path),
            python_path: None,
            model_path: Path::new(&stored.profile.model_path),
        }))
        .collect();

    let mut blockers = Vec::new();
    let mut supervisor_exe: Option<&Path> = None;
    if matches!(
        status.state,
        SupervisorState::Starting | SupervisorState::Ready | SupervisorState::Stopping
    ) {
        let unresolved = match &status.run_label {
            Some(id) => match profiles.iter().find(|profile| profile.id == id) {
                Some(profile) => {
                    let here = running.filter(|program| path_is_within(program, install_dir));
                    supervisor_exe = Some(here.unwrap_or(profile.exe_path));
                    None
                }
                None => Some("install.blocker.supervisorProfileGone"),
            },
            None => Some("install.blocker.supervisorUnattributed"),
        };
        blockers.extend(unresolved.map(|code| UsageBlocker {
            kind: "supervisor",
            detail: UiText::new(code),
        }));
    }
    blockers.extend(find_in_use_blockers(install_dir, supervisor_exe, &profiles));
    Ok(blockers)
}

/// Comando IPC: desinstala una instalación hecha por la app (T1.5A). Solo
/// alcanza instalaciones CON recibo de la app en `<base>/engines/`: las
/// instalaciones detectadas por otras fuentes (perfiles, directorios
/// conocidos, PATH, carpetas del usuario) no se tocan nunca por esta vía.
///
/// T1.5A (corrección — desinstalación segura):
/// 1. Localiza el recibo y valida ESTRUCTURALMENTE la ruta.
/// 2. Comprueba que la instalación NO está en uso (supervisor ejecutando
///    un motor de esa carpeta, o un perfil guardado apuntando a ella →
///    `inUse` con el detalle de qué la usa; los perfiles nunca se
///    modifican).
/// 3. RENOMBRA a `engines/.trash/<id>` y solo entonces borra (sin seguir
///    nunca enlaces/puntos de reanálisis).
///
/// El trabajo de sistema de archivos se ejecuta en el pool de bloqueo.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_uninstall(
    app: tauri::AppHandle,
    installation_id: String,
) -> Result<UninstallReport, InstallCommandError> {
    let base = resolve_install_base(&app).map_err(InstallCommandError::from)?;
    let root = engines_root(&base);
    if let Some(block) = scope_block(&root, true) {
        return Err(InstallCommandError::from(InstallError::OutsideScope(
            block.ui_reason(),
        )));
    }
    // 1. Localización + validación estructural (E/S: pool de bloqueo).
    let receipt = tauri::async_runtime::spawn_blocking({
        let root = root.clone();
        let installation_id = installation_id.clone();
        move || locate_installation(&root, &installation_id)
    })
    .await
    .map_err(|error| {
        InstallCommandError::from(InstallError::Storage(
            UiText::new("install.reason.uninstallFailed").text("error", error.to_string()),
        ))
    })?
    .map_err(InstallCommandError::from)?;
    // 2. Comprobación de uso (supervisor + perfiles guardados).
    let install_dir = PathBuf::from(&receipt.install_dir);
    let blockers = collect_usage_blockers(&app, &install_dir).map_err(InstallCommandError::from)?;
    if !blockers.is_empty() {
        return Err(InstallCommandError::from(InstallError::InUse(
            in_use_message(&blockers),
        )));
    }
    // 3. Desinstalación segura: rename a la papelera + borrado sin seguir
    //    enlaces (E/S: pool de bloqueo).
    let report = tauri::async_runtime::spawn_blocking(move || {
        uninstall_receipt(&root, &installation_id, now_ms())
    })
    .await
    .map_err(|error| {
        InstallCommandError::from(InstallError::Storage(
            UiText::new("install.reason.uninstallFailed").text("error", error.to_string()),
        ))
    })?
    .map_err(InstallCommandError::from)?;
    Ok(report)
}

// ---------------------------------------------------------------------------
// Pruebas (fixtures aislados; ninguna prueba toca la red ni la máquina real)
// ---------------------------------------------------------------------------

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new(
        "common.bytes.gib",
        &[("gib", ParamKind::Number), ("bytes", ParamKind::Int)],
    ),
    UiCode::new(
        "common.bytes.mib",
        &[("mib", ParamKind::Number), ("bytes", ParamKind::Int)],
    ),
    UiCode::new("strata.feed.unexpected", &[]),
    UiCode::new("install.contents.empty", &[]),
    UiCode::new("install.item.name", &[("name", ParamKind::Text)]),
    UiCode::new(
        "install.contents.found",
        &[("names", ParamKind::UiTextList), ("hidden", ParamKind::Int)],
    ),
    UiCode::new(
        "install.contents.extracted",
        &[("names", ParamKind::UiTextList), ("hidden", ParamKind::Int)],
    ),
    UiCode::new("install.blocker.list", &[("items", ParamKind::UiTextList)]),
    UiCode::new("install.error.invalidVersion", &[]),
    UiCode::new("install.error.unknownEngine", &[("id", ParamKind::Text)]),
    UiCode::new(
        "install.error.releaseNotFound",
        &[("version", ParamKind::Text)],
    ),
    UiCode::new(
        "install.error.notCompatible",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new("install.error.digestMissing", &[]),
    UiCode::new(
        "install.error.digestInvalid",
        &[("digest", ParamKind::Text)],
    ),
    UiCode::new("install.error.sizeMissing", &[]),
    UiCode::new(
        "install.error.insufficientSpace",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "install.error.packageMismatch",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "install.error.sourceRejected",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("install.error.alreadyInstalled", &[]),
    UiCode::new("install.error.cardNotSeen", &[]),
    UiCode::new(
        "install.error.inProgress",
        &[("occupant", ParamKind::UiText)],
    ),
    UiCode::new("install.error.cancelled", &[]),
    UiCode::new(
        "install.error.entrypointMissing",
        &[
            ("entrypoint", ParamKind::Text),
            ("contents", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "install.error.entrypointCheckFailed",
        &[
            ("entrypoint", ParamKind::Text),
            ("reason", ParamKind::UiText),
            ("contents", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "install.error.outsideScope",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("install.error.storage", &[("reason", ParamKind::UiText)]),
    UiCode::new("install.error.notFound", &[("id", ParamKind::Text)]),
    UiCode::new("install.error.inUse", &[("detail", ParamKind::UiText)]),
    UiCode::new("install.error.internal", &[("reason", ParamKind::UiText)]),
    UiCode::new(
        "install.error.extractDiagnosed",
        &[
            ("error", ParamKind::UiText),
            ("contents", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "install.error.feedCheckFailed",
        &[("phrase", ParamKind::UiText), ("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "install.error.feedCheckIncomplete",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("operation.label.otherInstall", &[]),
    UiCode::new(
        "install.reason.urlMismatch",
        &[
            ("published", ParamKind::Text),
            ("expected", ParamKind::Text),
        ],
    ),
    UiCode::new("install.reason.taskFailed", &[("error", ParamKind::Text)]),
    UiCode::new("install.reason.noParent", &[]),
    UiCode::new("install.reason.feedUrl", &[("tag", ParamKind::Text)]),
    UiCode::new("install.reason.noBundledRuntime", &[]),
    UiCode::new("install.reason.feedNotRun", &[("error", ParamKind::Text)]),
    UiCode::new("install.reason.feedTimeout", &[]),
    UiCode::new(
        "install.reason.feedNoExitCode",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "install.reason.topLevelNotChecked",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.wrapperNotChecked",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new("install.reason.stagingFolder", &[]),
    UiCode::new(
        "install.reason.receiptNotSerialized",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new("install.reason.receiptTooLarge", &[]),
    UiCode::new(
        "install.receipt.rootNotRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new("install.receipt.engineLimit", &[("limit", ParamKind::Int)]),
    UiCode::new(
        "install.receipt.engineNotRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "install.receipt.versionLimit",
        &[("limit", ParamKind::Int), ("path", ParamKind::Text)],
    ),
    UiCode::new("install.receipt.receiptLimit", &[("limit", ParamKind::Int)]),
    UiCode::new(
        "install.receipt.notQueried",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "install.receipt.tooLarge",
        &[("path", ParamKind::Text), ("limit", ParamKind::Int)],
    ),
    UiCode::new(
        "install.receipt.notRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "install.receipt.invalid",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "install.receipt.schemaMismatch",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "install.receipt.schemaVersion",
        &[("found", ParamKind::Int), ("supported", ParamKind::Int)],
    ),
    UiCode::new(
        "install.receipt.versionInvalid",
        &[("version", ParamKind::Text)],
    ),
    UiCode::new(
        "install.receipt.engineInvalid",
        &[("engine", ParamKind::Text)],
    ),
    UiCode::new("install.receipt.idInvalid", &[]),
    UiCode::new(
        "install.receipt.locationMismatch",
        &[("path", ParamKind::Text), ("expected", ParamKind::Text)],
    ),
    UiCode::new("install.receipt.entrypointInvalid", &[]),
    UiCode::new("install.blocker.supervisorExecutable", &[]),
    UiCode::new(
        "install.blocker.profile",
        &[("name", ParamKind::Text), ("id", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.receiptPathMismatch",
        &[("path", ParamKind::Text), ("expected", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.notMovedToTrash",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.notDeletedFromTrash",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.spaceEstimate",
        &[
            ("needed", ParamKind::UiText),
            ("factor", ParamKind::Int),
            ("size", ParamKind::UiText),
            ("free", ParamKind::UiText),
        ],
    ),
    UiCode::new("install.reason.noPackageForMachine", &[]),
    UiCode::new(
        "install.reason.companionCollision",
        &[("name", ParamKind::Text)],
    ),
    UiCode::new("install.reason.assetGone", &[("name", ParamKind::Text)]),
    UiCode::new(
        "install.reason.packageNotDeclared",
        &[("index", ParamKind::Int)],
    ),
    UiCode::new(
        "install.reason.globMismatch",
        &[("name", ParamKind::Text), ("pattern", ParamKind::Text)],
    ),
    UiCode::new("install.reason.dataFolder", &[("error", ParamKind::Text)]),
    UiCode::new(
        "install.reason.enginePlanned",
        &[("engine", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.engineNoSource",
        &[("engine", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.engineNoManifest",
        &[("engine", ParamKind::Text)],
    ),
    UiCode::new(
        "install.reason.engineInvalidManifest",
        &[("engine", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new("prepare.reason.noExecutable", &[]),
    UiCode::new("prepare.reason.taskFailed", &[("error", ParamKind::Text)]),
    UiCode::new("prepare.error.taskFailed", &[("error", ParamKind::Text)]),
    UiCode::new("install.blocker.supervisorProfileGone", &[]),
    UiCode::new("install.blocker.supervisorUnattributed", &[]),
    UiCode::new(
        "install.reason.usageNotChecked",
        &[("error", ParamKind::UiText)],
    ),
    UiCode::new(
        "install.reason.uninstallFailed",
        &[("error", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::engines::adapter::BoxFuture;
    use crate::engines::download::{ChunkSink, DownloadOutcome, to_hex};
    use crate::engines::manifest::{Arch, CpuExtension, Os};
    use sha2::Digest as _;

    // -----------------------------------------------------------------------
    // Fixtures
    // -----------------------------------------------------------------------

    /// Directorio temporal aislado por prueba (mismo patrón que el store y
    /// el módulo de extracción).
    struct TempDir {
        path: std::path::PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-install-{tag}-{:x}-{n}", std::process::id()));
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
        let mut hasher = sha2::Sha256::new();
        hasher.update(bytes);
        hasher.finalize().into()
    }

    /// Creación de symlinks según la plataforma (las pruebas de «no
    /// seguir enlaces» se omiten con elegancia si la plataforma deniega
    /// los privilegios: Windows sin modo desarrollador).
    #[cfg(windows)]
    fn try_symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::windows::fs::symlink_dir(target, link)
    }

    #[cfg(not(windows))]
    fn try_symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink_dir(target, link)
    }

    #[cfg(windows)]
    fn try_symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    #[cfg(not(windows))]
    fn try_symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink_file(target, link)
    }

    /// Hechos de una máquina Windows x64 con AVX2 (la de referencia del
    /// proyecto): hechos sintéticos, no los de la máquina de pruebas.
    fn facts_windows_x64() -> SystemFacts {
        SystemFacts {
            os: Some(Os::Windows),
            os_version: None,
            arch: Some(Arch::X64),
            cpu_extensions: vec![CpuExtension::Avx2],
            ..crate::engines::system_facts::current()
        }
    }

    /// Manifiesto sintético (un paquete windows-x64, requisito de CPU
    /// cumplido por la máquina de referencia): con estos insumos el
    /// evaluador da veredicto `compatible`.
    fn synthetic_manifest() -> EngineManifest {
        serde_json::from_str(
            r#"{
            "schemaVersion": 1,
            "engineId": "motor-prueba",
            "appliesTo": {},
            "packages": [
                { "namePattern": "motor-v*-windows-x64.zip", "os": "windows", "arch": "x64",
                  "entrypoint": "bin/motor.exe", "archiveKind": "zip" }
            ],
            "requirements": [
                { "id": "necesita-avx2", "kind": "cpuExtension", "extension": "avx2",
                  "evidence": { "source": "README.md", "verifiedAt": "2026-12-09" } }
            ]
        }"#,
        )
        .expect("manifiesto sintético válido")
    }

    const OFFICIAL_URL_BASE: &str = "https://github.com/jestest/motortest/releases/download";

    fn asset(name: &str, digest: Option<&str>, url: Option<&str>) -> CatalogAsset {
        CatalogAsset {
            asset_id: 853_000_000 + name.bytes().map(u64::from).sum::<u64>(),
            name: name.to_string(),
            size_bytes: Some(113_947_537),
            download_url: url
                .map(str::to_string)
                .unwrap_or_else(|| format!("{OFFICIAL_URL_BASE}/v1.0.0/{name}")),
            digest: digest.map(str::to_string),
            platform: None,
        }
    }

    /// Asset con tamaño publicado configurable (las pruebas de tamaño/espacio
    /// lo necesitan; el resto usan `asset()` con su tamaño por defecto).
    fn asset_with_size(name: &str, digest: Option<&str>, size: Option<u64>) -> CatalogAsset {
        CatalogAsset {
            size_bytes: size,
            ..asset(name, digest, None)
        }
    }

    fn release(version: &str, assets: Vec<CatalogAsset>) -> CatalogRelease {
        CatalogRelease {
            id: 5,
            tag: format!("v{version}"),
            name: None,
            version: Some(version.to_string()),
            published_at_ms: Some(1_700_000_000_000),
            channel: crate::engines::catalog::ReleaseChannel::Stable,
            compatibility: crate::engines::registry::CapabilitySupport::Unknown,
            assets,
        }
    }

    fn test_receipt(entrypoint: &str, install_dir: &str) -> StoredReceipt {
        StoredReceipt {
            schema_version: RECEIPT_SCHEMA_VERSION,
            engine_id: "motor-prueba".to_string(),
            version: "1.0.0".to_string(),
            installation_id: "app-motor-prueba-0123456789abcdef".to_string(),
            install_dir: install_dir.to_string(),
            entrypoint: entrypoint.to_string(),
            source_owner: "jestest".to_string(),
            source_repo: "motortest".to_string(),
            release_id: 5,
            release_tag: "v1.0.0".to_string(),
            asset_id: 853_000_000,
            asset_name: "motor-v1.0.0-windows-x64.zip".to_string(),
            digest: format!("sha256:{}", to_hex(&sha256_of(b"paquete"))),
            size_bytes: 113_947_537,
            companions: Vec::new(),
            installed_at_ms: 1_700_000_000_000,
        }
    }

    // -----------------------------------------------------------------------
    // Política de versión y entrypoint (funciones puras)
    // -----------------------------------------------------------------------

    #[test]
    fn la_política_de_versión_como_componente_de_ruta_es_fail_closed() {
        for valid in ["1.0.0", "v0.7.2", "2026.12", "a1"] {
            assert!(is_valid_version(valid), "«{valid}» debe ser válida");
        }
        let largo = "a".repeat(MAX_VERSION_LEN + 1);
        for invalid in [
            "",
            ".",
            "..",
            "a b",
            "a/b",
            "a\\b",
            "a:b",
            "1.0.0 ",
            " 1.0.0",
            "-1.0",
            "1.0.-",
            largo.as_str(),
        ] {
            assert!(!is_valid_version(invalid), "«{invalid}» debe rechazarse");
        }
    }

    #[test]
    fn el_entrypoint_del_recibo_se_valida_como_ruta_relativa_segura() {
        let mut receipt = test_receipt("bin/motor.exe", r"C:\instalaciones\motor\1.0.0");
        assert_eq!(
            receipt.exe_path(),
            Some(
                Path::new(r"C:\instalaciones\motor\1.0.0")
                    .join("bin")
                    .join("motor.exe")
            )
        );
        // Entrypoints inseguros: None (fail-closed, nunca se usa).
        receipt.entrypoint = "../escape.exe".to_string();
        assert_eq!(receipt.exe_path(), None);
        receipt.entrypoint = "bin/../escape.exe".to_string();
        assert_eq!(receipt.exe_path(), None);
        receipt.entrypoint = r"C:\Windows\system32\calc.exe".to_string();
        assert_eq!(receipt.exe_path(), None);
        receipt.entrypoint = String::new();
        assert_eq!(receipt.exe_path(), None);
    }

    // -----------------------------------------------------------------------
    // Resolución del paquete a instalar (pura: sin Tauri, sin red, sin disco)
    // -----------------------------------------------------------------------

    #[test]
    fn la_resolución_requiere_un_paquete_compatible_con_digest_publicado() {
        let manifest = synthetic_manifest();
        let digest_hex = to_hex(&sha256_of(b"paquete"));
        let releases = vec![release(
            "1.0.0",
            vec![asset(
                "motor-v1.0.0-windows-x64.zip",
                Some(&format!("sha256:{digest_hex}")),
                None,
            )],
        )];
        let resolution =
            resolve_install_package(&releases, &manifest, &facts_windows_x64(), &[], "1.0.0")
                .expect("la resolución procede");
        assert_eq!(resolution.asset.name, "motor-v1.0.0-windows-x64.zip");
        assert_eq!(resolution.release.tag, "v1.0.0");
        assert_eq!(resolution.package.entrypoint, "bin/motor.exe");
        assert_eq!(resolution.digest, sha256_of(b"paquete"));
        // Tope de descarga: el tamaño publicado por la fuente.
        assert_eq!(resolution.download_max_bytes, 113_947_537);
    }

    #[test]
    fn sin_digest_publicado_no_se_instala() {
        let manifest = synthetic_manifest();
        let releases = vec![release(
            "1.0.0",
            vec![asset("motor-v1.0.0-windows-x64.zip", None, None)],
        )];
        let error =
            resolve_install_package(&releases, &manifest, &facts_windows_x64(), &[], "1.0.0")
                .expect_err("sin digest no se instala");
        assert_eq!(error.code(), "digestMissing");
    }

    #[test]
    fn un_digest_de_forma_desconocida_se_declara() {
        let manifest = synthetic_manifest();
        let releases = vec![release(
            "1.0.0",
            vec![asset(
                "motor-v1.0.0-windows-x64.zip",
                Some("sha512:abc"),
                None,
            )],
        )];
        let error =
            resolve_install_package(&releases, &manifest, &facts_windows_x64(), &[], "1.0.0")
                .expect_err("digest inválido");
        assert_eq!(error.code(), "digestInvalid");
    }

    #[test]
    fn sin_tamaño_publicado_no_se_instala() {
        // Sin tamaño publicado no se puede acotar la descarga ni estimar el
        // espacio: no se instala (igual que sin digest; ya no existe la vía
        // «tope fijo sin tamaño publicado»).
        let manifest = synthetic_manifest();
        let digest_hex = to_hex(&sha256_of(b"paquete"));
        let releases = vec![release(
            "1.0.0",
            vec![asset_with_size(
                "motor-v1.0.0-windows-x64.zip",
                Some(&format!("sha256:{digest_hex}")),
                None,
            )],
        )];
        let error =
            resolve_install_package(&releases, &manifest, &facts_windows_x64(), &[], "1.0.0")
                .expect_err("sin tamaño no se instala");
        assert_eq!(error.code(), "sizeMissing");
    }

    #[test]
    fn el_espacio_en_disco_insuficiente_se_declara_antes_de_descargar() {
        // El paquete publicado ocupa 113_947_537 bytes; la estimación
        // declarada es 3× (~341 MiB). Un volumen de destino con solo
        // 100 MiB libres NO cabe: `insufficientSpace` (antes de descargar).
        let manifest = synthetic_manifest();
        let digest_hex = to_hex(&sha256_of(b"paquete"));
        let releases = vec![release(
            "1.0.0",
            vec![asset(
                "motor-v1.0.0-windows-x64.zip",
                Some(&format!("sha256:{digest_hex}")),
                None,
            )],
        )];
        let facts = SystemFacts {
            disk_free_bytes: Some(100_000_000),
            ..facts_windows_x64()
        };
        let error = resolve_install_package(&releases, &manifest, &facts, &[], "1.0.0")
            .expect_err("no cabe en el volumen de destino");
        assert_eq!(error.code(), "insufficientSpace");
        // El mensaje es claro: nombra la estimación y el espacio libre.
        let message = error.to_string();
        assert!(
            message.contains("install.error.insufficientSpace"),
            "{message}"
        );
    }

    #[test]
    fn el_espacio_libre_suficiente_o_desconocido_no_bloquea() {
        let manifest = synthetic_manifest();
        let digest_hex = to_hex(&sha256_of(b"paquete"));
        let releases = vec![release(
            "1.0.0",
            vec![asset(
                "motor-v1.0.0-windows-x64.zip",
                Some(&format!("sha256:{digest_hex}")),
                None,
            )],
        )];
        // Espacio libre sobrado: la resolución procede.
        let con_espacio = SystemFacts {
            disk_free_bytes: Some(1_000_000_000_000),
            ..facts_windows_x64()
        };
        assert!(resolve_install_package(&releases, &manifest, &con_espacio, &[], "1.0.0").is_ok());
        // Espacio libre DESCONOCIDO (el sondeo no lo determined): la
        // comprobación no puede hacerse y NO bloquea (la descarga tiene su
        // propio tope; solo se rechaza cuando SE SABE que no cabe).
        let desconocido = facts_windows_x64();
        assert_eq!(desconocido.disk_free_bytes, None);
        assert!(resolve_install_package(&releases, &manifest, &desconocido, &[], "1.0.0").is_ok());
    }

    #[test]
    fn la_comprobación_de_espacio_es_la_estimación_declarada() {
        // `check_disk_space` puro: 5× el tamaño publicado contra el libre.
        let size = 100u64;
        // Exactamente 5×: cabe (no es «menos que»).
        assert!(
            check_disk_space(
                &SystemFacts {
                    disk_free_bytes: Some(500),
                    ..facts_windows_x64()
                },
                size
            )
            .is_ok()
        );
        // Un byte por debajo de 5×: no cabe.
        assert!(
            check_disk_space(
                &SystemFacts {
                    disk_free_bytes: Some(499),
                    ..facts_windows_x64()
                },
                size
            )
            .is_err()
        );
        // Libre desconocido: no bloquea.
        assert!(
            check_disk_space(
                &SystemFacts {
                    disk_free_bytes: None,
                    ..facts_windows_x64()
                },
                size
            )
            .is_ok()
        );
    }

    #[test]
    fn un_paquete_sin_evidencia_completa_no_se_instala() {
        // Basalt real: sin GPU sondeada, el veredicto es `unverified` (no se
        // afirma compatibilidad sin evidencia completa): la instalación no
        // procede aunque exista paquete recomendado.
        let manifest = crate::engines::manifest::load_builtin("basalt")
            .expect("la carga no falla")
            .expect("Basalt tiene manifiesto");
        let releases = vec![CatalogRelease {
            id: 471_621_045,
            tag: "v0.7.1".to_string(),
            name: None,
            version: Some("0.7.1".to_string()),
            published_at_ms: Some(1_700_000_000_000),
            channel: crate::engines::catalog::ReleaseChannel::Stable,
            compatibility: crate::engines::registry::CapabilitySupport::Unknown,
            assets: vec![asset("basalt-v0.7.1-windows-x64.zip", None, None)],
        }];
        let error =
            resolve_install_package(&releases, &manifest, &facts_windows_x64(), &[], "0.7.1")
                .expect_err("unverified no se instala");
        assert_eq!(error.code(), "notCompatible");
    }

    /// Release de Basalt 0.7.1 con el digest y el tamaño dados.
    fn basalt_release(digest: Option<&str>, size: Option<u64>) -> Vec<CatalogRelease> {
        vec![CatalogRelease {
            tag: "v0.7.1".to_string(),
            ..release(
                "0.7.1",
                vec![asset_with_size(
                    "basalt-v0.7.1-windows-x64.zip",
                    digest,
                    size,
                )],
            )
        }]
    }

    #[test]
    fn instalar_de_todos_modos_solo_salta_la_tarjeta_y_solo_si_se_acepta() {
        let manifest = crate::engines::manifest::load_builtin("basalt")
            .expect("la carga no falla")
            .expect("Basalt tiene manifiesto");
        let rtx_3060 = crate::system::fake::con_gpus_nvidia(
            SystemFacts {
                os_version: Some("10.0.26100".to_string()),
                ..facts_windows_x64()
            },
            vec![crate::system::fake::gpu_nvidia(
                0,
                "NVIDIA GeForce RTX 3060",
                Some("8.6"),
                Some(13),
                Some(12_884_901_888),
            )],
        );
        let digest = format!("sha256:{}", to_hex(&sha256_of(b"paquete")));
        let good = basalt_release(Some(&digest), Some(1_000));
        let code = |releases: &[CatalogRelease], facts: &SystemFacts, accept: bool| {
            resolve_install_package_with(releases, &manifest, facts, &[], "0.7.1", accept)
                .map(|resolution| resolution.asset.name.clone())
                .map_err(|error| error.code())
        };

        // Sin aceptarlo, la regla de siempre.
        assert_eq!(
            code(&good, &rtx_3060, false),
            Err("notCompatible".to_string())
        );
        assert_eq!(
            code(&good, &rtx_3060, true),
            Ok("basalt-v0.7.1-windows-x64.zip".to_string())
        );
        // Aceptarlo no salta ninguna otra comprobación.
        assert_eq!(
            code(&basalt_release(None, Some(1_000)), &rtx_3060, true),
            Err("digestMissing".to_string())
        );
        assert_eq!(
            code(
                &basalt_release(Some("sha512:abc"), Some(1_000)),
                &rtx_3060,
                true
            ),
            Err("digestInvalid".to_string())
        );
        assert_eq!(
            code(&basalt_release(Some(&digest), None), &rtx_3060, true),
            Err("sizeMissing".to_string())
        );
        let full_disk = SystemFacts {
            disk_free_bytes: Some(10),
            ..rtx_3060.clone()
        };
        assert_eq!(
            code(&good, &full_disk, true),
            Err("insufficientSpace".to_string())
        );
        let old_windows = SystemFacts {
            os_version: Some("10.0.10240".to_string()),
            ..rtx_3060.clone()
        };
        assert_eq!(
            code(&good, &old_windows, true),
            Err("notCompatible".to_string())
        );
        // Tarjeta sin sondear: `unverified` sigue sin instalarse.
        assert_eq!(
            code(&good, &facts_windows_x64(), true),
            Err("notCompatible".to_string())
        );
    }

    #[test]
    fn una_versión_inexistente_o_inválida_se_rechaza() {
        let manifest = synthetic_manifest();
        let releases = vec![release(
            "1.0.0",
            vec![asset("motor-v1.0.0-windows-x64.zip", None, None)],
        )];
        let error =
            resolve_install_package(&releases, &manifest, &facts_windows_x64(), &[], "9.9.9")
                .expect_err("versión inexistente");
        assert_eq!(error.code(), "releaseNotFound");
        // Versión inválida como componente de ruta: rechazo previo.
        let error =
            resolve_install_package(&releases, &manifest, &facts_windows_x64(), &[], "../etc")
                .expect_err("versión inválida");
        assert_eq!(error.code(), "invalidVersion");
    }

    // -----------------------------------------------------------------------
    // Escaneo de recibos y desinstalación (fail-closed)
    // -----------------------------------------------------------------------

    #[test]
    fn el_escaneo_de_recibos_es_fail_closed() {
        let dir = TempDir::new("scan");
        let root = dir.path();
        // Raíz inexistente: sin instalaciones y sin avisos (no es basura que
        // esta capa tenga que gestionar).
        let scan = scan_receipts(&root.join("no-existe"));
        assert!(scan.receipts.is_empty());
        assert!(scan.warnings.is_empty());

        // Instalación válida.
        let install = installation_dir(root, "motor-prueba", "1.0.0");
        std::fs::create_dir_all(&install).expect("crear la instalación");
        let receipt = test_receipt("bin/motor.exe", &install.to_string_lossy());
        std::fs::write(
            install.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&receipt).expect("serializar"),
        )
        .expect("escribir el recibo");

        // Recibo de esquema desconocido: aviso declarado, se omite.
        let invalid = installation_dir(root, "motor-prueba", "2.0.0");
        std::fs::create_dir_all(&invalid).expect("crear la instalación");
        let mut corrupt = serde_json::to_value(&receipt).expect("a JSON");
        corrupt["schemaVersion"] = serde_json::json!(99);
        std::fs::write(
            invalid.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&corrupt).expect("serializar"),
        )
        .expect("escribir el recibo");

        // Carpeta de versión SIN recibo: no es una instalación de la app
        // (se omite sin aviso).
        std::fs::create_dir_all(installation_dir(root, "motor-prueba", "3.0.0"))
            .expect("crear la carpeta");

        let scan = scan_receipts(root);
        assert_eq!(scan.receipts.len(), 1, "solo el recibo válido");
        assert_eq!(scan.receipts[0].version, "1.0.0");
        assert_eq!(scan.warnings.len(), 1, "el recibo corrupto se declara");
        assert_eq!(scan.warnings[0].code, "receiptInvalid");
    }

    #[test]
    fn un_recibo_con_ruta_que_no_le_corresponde_se_omite() {
        let dir = TempDir::new("scan-tampered");
        let root = dir.path();
        // Recibo cuya ruta NO es la que le corresponde por ubicación: es
        // corrupto o fue manipulado. El escaneo lo omite (aviso): nunca se
        // actúa sobre él.
        let misplaced = installation_dir(root, "motor-prueba", "1.0.0");
        std::fs::create_dir_all(&misplaced).expect("crear la estructura");
        let tampered = test_receipt("bin/motor.exe", r"C:\donde-no-se-toca");
        std::fs::write(
            misplaced.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&tampered).expect("serializar"),
        )
        .expect("escribir el recibo");
        let scan = scan_receipts(root);
        assert!(scan.receipts.is_empty());
        assert_eq!(scan.warnings.len(), 1);
        assert_eq!(scan.warnings[0].code, "receiptInvalid");
    }

    #[test]
    fn la_desinstalación_solo_alcanza_instalaciones_con_recibo_de_la_app() {
        let dir = TempDir::new("uninstall");
        let root = dir.path();

        // Instalación hecha por la app: se desinstala (carga + recibo).
        let install = installation_dir(root, "motor-prueba", "1.0.0");
        std::fs::create_dir_all(install.join("bin")).expect("crear la estructura");
        std::fs::write(install.join("bin").join("motor.exe"), b"exe").expect("escribir");
        let receipt = test_receipt("bin/motor.exe", &install.to_string_lossy());
        std::fs::write(
            install.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&receipt).expect("serializar"),
        )
        .expect("escribir el recibo");

        let report = uninstall_receipt(root, &receipt.installation_id, 42)
            .expect("la desinstalación procede");
        assert_eq!(report.installation_id, receipt.installation_id);
        assert_eq!(report.version, "1.0.0");
        assert_eq!(report.removed_at_ms, 42);
        assert!(!install.exists(), "la instalación se elimina completa");

        // Identificador desconocido: no existe (nunca se toca otra cosa).
        let error = uninstall_receipt(root, "app-motor-prueba-deadbeefdeadbeef", 42)
            .expect_err("no existe");
        assert_eq!(error.code(), "installationNotFound");

        // Recibo corrupto (ruta que no le corresponde): el escaneo lo omite,
        // la desinstalación no lo alcanza y la carpeta queda intacta (un
        // recibo corrupto no puede dirigir un borrado).
        let tampered = installation_dir(root, "motor-prueba", "2.0.0");
        std::fs::create_dir_all(&tampered).expect("crear la estructura");
        let mut evil = test_receipt("bin/motor.exe", r"C:\donde-no-se-toca");
        evil.installation_id = "app-motor-prueba-cafebabecafebabe".to_string();
        std::fs::write(
            tampered.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&evil).expect("serializar"),
        )
        .expect("escribir el recibo");
        let error = uninstall_receipt(root, &evil.installation_id, 42)
            .expect_err("recibo corrupto no alcanza");
        assert_eq!(error.code(), "installationNotFound");
        assert!(
            tampered.exists(),
            "la carpeta con recibo corrupto queda intacta"
        );
    }

    #[test]
    fn la_desinstalación_pasa_por_la_papelera_y_no_deja_restos() {
        // T1.5A (corrección): la instalación se RENOMBRA a
        // `engines/.trash/<id>` y solo entonces se borra. Al terminar, la
        // papelera queda vacía y la instalación no existe.
        let dir = TempDir::new("uninstall-trash");
        let root = dir.path();
        let install = installation_dir(root, "motor-prueba", "1.0.0");
        std::fs::create_dir_all(install.join("bin")).expect("crear la estructura");
        std::fs::write(install.join("bin").join("motor.exe"), b"exe").expect("escribir");
        let receipt = test_receipt("bin/motor.exe", &install.to_string_lossy());
        std::fs::write(
            install.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&receipt).expect("serializar"),
        )
        .expect("escribir el recibo");

        let report = uninstall_receipt(root, &receipt.installation_id, 7)
            .expect("la desinstalación procede");
        assert_eq!(report.installation_id, receipt.installation_id);
        assert!(!install.exists(), "la instalación ya no existe");
        // La papelera existe (la creó la desinstalación) pero está vacía:
        // el resto se borró tras el rename.
        let trash = root.join(TRASH_DIR_NAME);
        assert!(trash.is_dir());
        assert!(
            std::fs::read_dir(&trash)
                .expect("leer la papelera")
                .next()
                .is_none(),
            "la papelera no deja restos"
        );
    }

    #[test]
    fn la_papelera_con_un_resto_previo_no_se_sobrescribe() {
        // Si `<papelera>/<id>` ya existe (resto de una desinstalación
        // anterior que no pudo completarse), la instalación se renombra a
        // un nombre único: el resto previo queda INTACTO.
        let dir = TempDir::new("uninstall-trash-previo");
        let root = dir.path();
        let install = installation_dir(root, "motor-prueba", "1.0.0");
        std::fs::create_dir_all(&install).expect("crear la estructura");
        let receipt = test_receipt("bin/motor.exe", &install.to_string_lossy());
        std::fs::write(
            install.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&receipt).expect("serializar"),
        )
        .expect("escribir el recibo");

        // Resto previo con el MISMO identificador en la papelera.
        let trash = root.join(TRASH_DIR_NAME);
        let previou = trash.join(&receipt.installation_id);
        std::fs::create_dir_all(&previou).expect("crear el resto previo");
        std::fs::write(previou.join("resto.bin"), b"resto").expect("escribir");

        uninstall_receipt(root, &receipt.installation_id, 7).expect("la desinstalación procede");
        assert!(!install.exists());
        // El resto previo sigue intacto (no se sobrescribe ni se borra).
        assert!(previou.join("resto.bin").is_file());
    }

    #[test]
    fn la_limpieza_de_arranque_retira_solo_restantes_de_staging_y_papelera() {
        // T1.5A (corrección): al arrancar se retira el contenido de
        // `.staging/` y `.trash/` (restos de ejecuciones anteriores) y NADA
        // más: las carpetas en sí se conservan y lo ajeno queda intacto.
        let dir = TempDir::new("startup-cleanup");
        let root = dir.path();
        // Restos de preparación (directorio con contenido + suelto).
        let staging = root.join(STAGING_DIR_NAME);
        let leftover = staging.join("inst-abcd-0-1234");
        std::fs::create_dir_all(leftover.join("payload")).expect("crear el resto");
        std::fs::write(leftover.join("package.zip"), b"a medias").expect("escribir");
        std::fs::write(staging.join("suelto.bin"), b"suelto").expect("escribir");
        // Restos de papelera.
        let trash = root.join(TRASH_DIR_NAME);
        let trash_leftover = trash.join("app-motor-prueba-0123456789abcdef");
        std::fs::create_dir_all(&trash_leftover).expect("crear el resto");
        std::fs::write(trash_leftover.join("motor.exe"), b"exe").expect("escribir");
        // Lo ajeno: una instalación real y un directorio cualquiera.
        let install = installation_dir(root, "motor-prueba", "1.0.0");
        std::fs::create_dir_all(&install).expect("crear la instalación");
        std::fs::write(install.join("motor.exe"), b"exe").expect("escribir");
        std::fs::create_dir_all(root.join("otro")).expect("crear");

        let report = cleanup_startup_leftovers(root);

        // Los restos se retiraron (3 entradas de primer nivel).
        assert_eq!(report.removed.len(), 3, "{:?}", report.removed);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert!(!leftover.exists());
        assert!(!staging.join("suelto.bin").exists());
        assert!(!trash_leftover.exists());
        // Las carpetas `.staging`/`.trash` se conservan (las reutiliza el
        // instalador) y lo ajeno queda INTACTO.
        assert!(staging.is_dir());
        assert!(trash.is_dir());
        assert!(install.join("motor.exe").is_file());
        assert!(root.join("otro").is_dir());

        // Sin restos: informe vacío y sin avisos (idempotente).
        let again = cleanup_startup_leftovers(root);
        assert!(again.removed.is_empty());
        assert!(again.warnings.is_empty());
    }

    #[test]
    fn la_limpieza_de_arranque_no_sigue_enlaces() {
        // T1.5A (corrección): un enlace dentro de `.staging`/`.trash` se
        // borra COMO ENLACE: su destino queda intacto. En Windows crear
        // symlinks exige privilegios (modo desarrollador): si la
        // plataforma los deniega, la prueba verifica el resto de la
        // limpieza (la propiedad «no seguir» la impone la inspección
        // `symlink_metadata` de `remove_path_no_follow`).
        let dir = TempDir::new("startup-cleanup-enlace");
        let root = dir.path();
        // Destino fuera de la papelera (lo que un enlace NO debe alcanzar).
        let target = root.join("destino-intacto");
        std::fs::create_dir_all(&target).expect("crear el destino");
        std::fs::write(target.join("intacto.bin"), b"intacto").expect("escribir");

        let trash = root.join(TRASH_DIR_NAME);
        std::fs::create_dir_all(&trash).expect("crear la papelera");
        let link = trash.join("enlace-al-destino");
        let linked = try_symlink_dir(&target, &link);

        let report = cleanup_startup_leftovers(root);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);

        match linked {
            Ok(()) => {
                // El enlace se retiró…
                assert!(!link.symlink_metadata().is_ok(), "el enlace se retiró");
                assert_eq!(report.removed.len(), 1);
            }
            Err(_) => {
                // Sin privilegios de symlink: la limpieza retiró lo que
                // había (nada más) y el destino sigue intacto.
                assert!(report.removed.is_empty(), "{:?}", report.removed);
            }
        }
        // En ambos casos: el destino NO se tocó nunca.
        assert!(target.join("intacto.bin").is_file());
    }

    #[test]
    fn remove_path_no_follow_borra_un_enlace_sin_tocar_su_destino() {
        // Cobertura directa del helper (lo comparten la limpieza de
        // arranque y la desinstalación): un enlace de FICHERO se borra
        // como enlace; su destino queda intacto. Se omite si la plataforma
        // deniega la creación de symlinks (misma política que la prueba
        // anterior).
        let dir = TempDir::new("remove-no-follow");
        let target = dir.path().join("destino.bin");
        std::fs::write(&target, b"destino").expect("escribir el destino");
        let link = dir.path().join("enlace.bin");
        if try_symlink_file(&target, &link).is_err() {
            return; // Sin privilegios: la propiedad queda cubierta por la inspección.
        }
        remove_path_no_follow(&link).expect("borrar el enlace");
        assert!(!link.symlink_metadata().is_ok());
        assert_eq!(std::fs::read(&target).expect("leer"), b"destino");
    }

    // -----------------------------------------------------------------------
    // Concurrencia, progreso y cancelación (T1.5A, corrección)
    // -----------------------------------------------------------------------

    #[test]
    fn una_sola_instalación_a_la_vez() {
        // T1.5A (corrección): la segunda instalación concurrente se
        // rechaza con `installInProgress` (no se encolan ni sustituyen).
        // Al liberar la plaza (cae el guard), la siguiente procede.
        let manager =
            InstallManager::new(Arc::new(crate::engines::operation::OperationGate::new()));
        let first = manager
            .begin("motor-prueba", "1.0.0", 1_000)
            .expect("la primera instalación reserva la plaza");
        let error = manager
            .begin("otro-motor", "2.0.0", 2_000)
            .expect_err("la concurrente se rechaza");
        assert_eq!(error.code(), "installInProgress");
        // El estado refleja la instalación en curso.
        let status = manager.status();
        assert!(status.in_progress);
        assert_eq!(status.engine_id.as_deref(), Some("motor-prueba"));
        assert_eq!(status.version.as_deref(), Some("1.0.0"));
        assert_eq!(status.started_at_ms, Some(1_000));
        // La cancelación activa el token de la plaza reservada.
        assert!(manager.cancel());
        assert!(first.cancel.load(Ordering::Relaxed));
        // Al caer el guard la plaza se libera: la siguiente procede.
        drop(first);
        assert!(!manager.status().in_progress);
        let _second = manager
            .begin("otro-motor", "2.0.0", 2_000)
            .expect("la plaza liberada admite la siguiente");
        assert_eq!(manager.status().engine_id.as_deref(), Some("otro-motor"));
    }

    #[test]
    fn la_cancelación_sin_instalación_en_curso_no_hace_nada() {
        let manager =
            InstallManager::new(Arc::new(crate::engines::operation::OperationGate::new()));
        assert!(!manager.cancel(), "no había instalación que cancelar");
        assert!(!manager.status().in_progress);
    }

    #[test]
    fn el_estado_incluye_el_último_progreso_conocido() {
        // La instantánea del trabajo la escribe el puente (la misma que
        // consume `engine_install_status` en el remontaje de la interfaz).
        let manager =
            InstallManager::new(Arc::new(crate::engines::operation::OperationGate::new()));
        let guard = manager
            .begin("motor-prueba", "1.0.0", 1_000)
            .expect("plaza");
        let dto = InstallProgressDto {
            phase: InstallPhase::Downloading,
            received_bytes: Some(1024),
            total_bytes: Some(4096),
            packages_collected: None,
            packages_total: None,
        };
        *guard.progress.lock().expect("instantánea") = Some(dto.clone());
        let status = manager.status();
        assert_eq!(status.progress, Some(dto));
    }

    #[test]
    fn el_limitador_de_progreso_admite_como_maximo_cuatro_por_segundo() {
        // Intervalo inyectable pequeño: la primera emisión siempre se
        // admite; la inmediata siguiente se limita; al transcurrir el
        // intervalo, se admite de nuevo.
        let mut throttle = ProgressThrottle::with_interval(Duration::from_millis(40));
        assert!(throttle.allow(), "la primera siempre se emite");
        assert!(!throttle.allow(), "la inmediato siguiente se limita");
        std::thread::sleep(Duration::from_millis(50));
        assert!(throttle.allow(), "transcurrido el intervalo se admite");
        assert!(!throttle.allow());
    }

    #[test]
    fn el_puente_de_progreso_registra_la_instantánea() {
        // Bytes de descarga: la primera notificación siempre se registra
        // (la siguiente inmediata queda limitada por el ritmo).
        let snapshot: Arc<Mutex<Option<InstallProgressDto>>> = Arc::new(Mutex::new(None));
        let bridge = InstallProgressBridge::new(None, Arc::clone(&snapshot));
        bridge.bytes_received(2048, 8192);
        let recorded = snapshot.lock().expect("instantánea").clone();
        assert_eq!(
            recorded,
            Some(InstallProgressDto {
                phase: InstallPhase::Downloading,
                received_bytes: Some(2048),
                total_bytes: Some(8192),
                packages_collected: None,
                packages_total: None,
            })
        );
        // Cambio de fase: se registra siempre (las fases no se limitan).
        bridge.phase(InstallPhase::Extracting);
        assert_eq!(
            snapshot.lock().expect("instantánea").clone(),
            Some(InstallProgressDto {
                phase: InstallPhase::Extracting,
                received_bytes: None,
                total_bytes: None,
                packages_collected: None,
                packages_total: None,
            })
        );
        // T1.5B: el conteo «X de Y» de la fase de paquetes viaja con la fase
        // (solo cuando la salida REAL de pip permite contarlo; lo emite el
        // observador del flujo continuo con `record_with_counts`).
        bridge.record_with_counts(InstallPhase::InstallingPackages, 5, 9);
        assert_eq!(
            snapshot.lock().expect("instantánea").clone(),
            Some(InstallProgressDto {
                phase: InstallPhase::InstallingPackages,
                received_bytes: None,
                total_bytes: None,
                packages_collected: Some(5),
                packages_total: Some(9),
            })
        );
    }

    #[test]
    fn la_comprobación_de_cancelación_es_colaborativa() {
        // Token ausente: no cancela. Token presente y limpio: no cancela.
        // Token activado: `cancelled`.
        assert!(check_cancelled(None).is_ok());
        let clean = AtomicBool::new(false);
        assert!(check_cancelled(Some(&clean)).is_ok());
        let cancelled = AtomicBool::new(true);
        let error = check_cancelled(Some(&cancelled)).expect_err("cancelada");
        assert_eq!(error.code(), "cancelled");
    }

    // -----------------------------------------------------------------------
    // Desinstalación segura: comprobaciones de uso (T1.5A, corrección)
    // -----------------------------------------------------------------------

    fn profile_ref<'a>(
        id: &'a str,
        name: &'a str,
        exe: &'a Path,
        python: Option<&'a Path>,
        model: &'a Path,
    ) -> ProfileRef<'a> {
        ProfileRef {
            id,
            name,
            exe_path: exe,
            python_path: python,
            model_path: model,
        }
    }

    #[test]
    fn path_is_within_compara_por_componentes() {
        let parent = Path::new(r"C:\instalaciones\motor");
        // Dentro (incluido el propio directorio y subcarpetas).
        assert!(path_is_within(
            Path::new(r"C:\instalaciones\motor\1.0.0"),
            parent
        ));
        assert!(path_is_within(parent, parent));
        // Fuera: hermano, prefijo parecido y raíz.
        assert!(!path_is_within(
            Path::new(r"C:\instalaciones\motor2\1.0.0"),
            parent
        ));
        assert!(!path_is_within(Path::new(r"C:\instalaciones"), parent));
        #[cfg(windows)]
        {
            // Windows: las rutas pueden diferir de mayúsculas/minúsculas
            // (diálogos vs recibos): la comparación ignora el caso.
            assert!(path_is_within(
                Path::new(r"c:\INSTALACIONES\motor\1.0.0"),
                parent
            ));
        }
    }

    #[test]
    fn los_bloqueos_de_uso_detectan_supervisor_y_perfiles() {
        let install = Path::new(r"C:\instalaciones\motor\1.0.0");
        // Sin supervisor ni perfiles: desinstalable.
        assert!(find_in_use_blockers(install, None, &[]).is_empty());
        // El supervisor ejecuta un exe de OTRA carpeta: no bloquea.
        assert!(
            find_in_use_blockers(install, Some(Path::new(r"C:\otro\motor.exe")), &[]).is_empty()
        );
        // El supervisor ejecuta un exe de ESTA carpeta: bloquea.
        let blockers = find_in_use_blockers(
            install,
            Some(Path::new(r"C:\instalaciones\motor\1.0.0\bin\motor.exe")),
            &[],
        );
        assert_eq!(blockers.len(), 1);
        assert_eq!(blockers[0].kind, "supervisor");

        // Un perfil guardado apunta a la carpeta (exe, Python o modelo):
        // bloquea y se REPORTA cuál (nombre + id), sin modificarlo.
        let perfil = profile_ref(
            "perfil-1",
            "Mi motor",
            Path::new(r"C:\instalaciones\motor\1.0.0\bin\motor.exe"),
            None,
            Path::new(r"C:\modelos\motor.basalt"),
        );
        let blockers = find_in_use_blockers(install, None, &[perfil]);
        assert_eq!(blockers.len(), 1);
        assert_eq!(blockers[0].kind, "profile");
        assert!(
            blockers[0].detail.carries("Mi motor"),
            "{}",
            blockers[0].detail
        );
        assert!(
            blockers[0].detail.carries("perfil-1"),
            "{}",
            blockers[0].detail
        );

        // Un perfil que solo apunta por el modelo a la carpeta: también.
        let por_modelo = profile_ref(
            "perfil-2",
            "Otro",
            Path::new(r"C:\otro\motor.exe"),
            None,
            Path::new(r"C:\instalaciones\motor\1.0.0\modelos\local.basalt"),
        );
        assert_eq!(find_in_use_blockers(install, None, &[por_modelo]).len(), 1);

        // Perfiles de OTRAS carpetas: no bloquean.
        let ajeno = profile_ref(
            "perfil-3",
            "Ajeno",
            Path::new(r"C:\otro\motor.exe"),
            Some(Path::new(r"C:\python\python.exe")),
            Path::new(r"C:\modelos\otro.basalt"),
        );
        assert!(find_in_use_blockers(install, None, &[ajeno]).is_empty());
    }

    #[test]
    fn el_mensaje_de_uso_lista_todos_los_bloqueos() {
        let install = Path::new(r"C:\instalaciones\motor\1.0.0");
        let perfil = profile_ref(
            "perfil-1",
            "Mi motor",
            Path::new(r"C:\instalaciones\motor\1.0.0\bin\motor.exe"),
            None,
            Path::new(r"C:\modelos\motor.basalt"),
        );
        let blockers = find_in_use_blockers(
            install,
            Some(Path::new(r"C:\instalaciones\motor\1.0.0\bin\motor.exe")),
            &[perfil],
        );
        assert_eq!(blockers.len(), 2);
        let message = in_use_message(&blockers);
        assert!(
            message.has("install.blocker.supervisorExecutable"),
            "{message}"
        );
        assert!(message.carries("Mi motor"), "{message}");
        assert!(message.carries("perfil-1"), "{message}");
    }

    /// Los tres almacenes de perfiles, vacíos, sobre una carpeta de prueba.
    struct Stores {
        basalt: ProfileStore,
        strata: StrataProfileStore,
        llama: LlamaProfileStore,
        dir: TempDir,
    }

    /// Carpeta de la instalación que se quiere quitar.
    const INSTALL_DIR: &str = r"C:\ficticio\engines\motor\1.0.0";
    /// Otra versión del mismo motor.
    const OTHER_DIR: &str = r"C:\ficticio\engines\motor\2.0.0";

    impl Stores {
        fn new(tag: &str) -> Self {
            let dir = TempDir::new(tag);
            Self {
                basalt: ProfileStore::new(dir.path().join("profiles")),
                strata: StrataProfileStore::new(dir.path().join("strata-profiles")),
                llama: LlamaProfileStore::new(dir.path().join("llama-profiles")),
                dir,
            }
        }

        fn save_basalt(&self, id: &str, engine_dir: &str) {
            let profile = serde_json::from_value(serde_json::json!({
                "id": id,
                "name": format!("Perfil {id}"),
                "exePath": format!(r"{engine_dir}\basalt.exe"),
                "pythonPath": null,
                "modelPath": r"D:\modelos\a.basalt",
                "port": 8123,
                "maxContext": 131072,
                "gpu": { "kind": "auto" },
                "gpuMode": null,
                "gpuShare": [],
                "peerReserveMib": 600,
                "kv": "int8",
                "kvResident": 32768,
                "expertCache": { "mode": "auto" },
                "vramReserveMib": 700,
                "ramReserveMib": 8192,
                "residentExperts": true,
                "parallel": 1,
                "slotFullContext": false,
                "pleIo": null
            }))
            .expect("perfil de Basalt");
            self.basalt.create(&profile).expect("guardar");
        }

        fn save_strata(&self, id: &str, install_root: &str) {
            let profile = crate::engines::strata_service::StrataProfile {
                id: id.to_string(),
                name: format!("Perfil {id}"),
                install_root: install_root.to_string(),
                run_config: r"D:\modelos\strata-qwen.json".to_string(),
                family: "qwen".to_string(),
                model: "IQ3_S".to_string(),
                context_tokens: 32_768,
                port: 8080,
                tuning: Default::default(),
            };
            self.strata.create(&profile).expect("guardar");
        }

        fn save_llama(&self, id: &str, engine_dir: &str) {
            let profile = crate::engines::llama::LlamaProfile {
                id: id.to_string(),
                name: format!("Perfil {id}"),
                exe_path: format!(r"{engine_dir}\llama-server.exe"),
                model_path: r"D:\modelos\a.gguf".to_string(),
                port: 8300,
                tuning: Default::default(),
            };
            self.llama.create(&profile).expect("guardar");
        }

        /// Lo que impide quitar [`INSTALL_DIR`], por código de texto.
        /// `running`: perfil del motor en marcha (`None` = motor parado).
        fn blockers(&self, running: Option<&str>) -> Vec<&'static str> {
            self.blockers_with(running, None)
        }

        /// Con ese programa en marcha, diga lo que diga el perfil.
        fn blockers_with(&self, running: Option<&str>, program: Option<&str>) -> Vec<&'static str> {
            let mut status = Supervisor::new(Default::default()).status();
            if let Some(id) = running {
                status.state = SupervisorState::Ready;
                status.run_label = Some(id.to_string());
            }
            usage_blockers(
                Path::new(INSTALL_DIR),
                &status,
                program.map(Path::new),
                &self.basalt,
                &self.strata,
                &self.llama,
            )
            .expect("comprobar el uso")
            .iter()
            .map(|blocker| blocker.detail.code)
            .collect()
        }
    }

    const NOTHING: [&str; 0] = [];
    const BY_PROFILE: &str = "install.blocker.profile";
    const BY_RUNNING_EXE: &str = "install.blocker.supervisorExecutable";
    const BY_LOST_PROFILE: &str = "install.blocker.supervisorProfileGone";

    /// Guardado, en marcha, y las dos cosas con otra versión: lo mismo para
    /// los tres motores.
    fn check_usage(tag: &str, id: &str, save: fn(&Stores, &str, &str)) {
        let elsewhere = Stores::new(tag);
        save(&elsewhere, id, OTHER_DIR);
        assert_eq!(elsewhere.blockers(None), NOTHING);
        assert_eq!(elsewhere.blockers(Some(id)), NOTHING);
        // Un motor en marcha cuyo perfil ya no existe sí impide quitarla.
        assert_eq!(elsewhere.blockers(Some("borrado")), [BY_LOST_PROFILE]);

        let here = Stores::new(tag);
        assert_eq!(here.blockers(None), NOTHING);
        save(&here, id, INSTALL_DIR);
        assert_eq!(here.blockers(None), [BY_PROFILE]);
        assert_eq!(here.blockers(Some(id)), [BY_RUNNING_EXE, BY_PROFILE]);
    }

    #[test]
    fn el_uso_de_una_carpeta_cuenta_los_perfiles_de_basalt() {
        check_usage("uso-basalt", "mi-basalt", Stores::save_basalt);
    }

    #[test]
    fn el_uso_de_una_carpeta_cuenta_los_perfiles_de_strata() {
        check_usage("uso-strata", "mi-strata", Stores::save_strata);
    }

    #[test]
    fn el_uso_de_una_carpeta_cuenta_los_perfiles_de_llama_cpp() {
        check_usage("uso-llama", "llama_mi-modelo", Stores::save_llama);
    }

    /// Mientras se prueba una versión nueva, el perfil aún dice la suya: hacen falta las dos.
    #[test]
    fn una_version_que_se_esta_probando_no_se_quita() {
        let stores = Stores::new("uso-probando");
        stores.save_llama("llama_a", OTHER_DIR);
        let running = Some("llama_a");
        let trying = format!(r"{INSTALL_DIR}\llama-server.exe");
        assert_eq!(
            stores.blockers_with(running, Some(&trying)),
            [BY_RUNNING_EXE]
        );
        let other = format!(r"{OTHER_DIR}\llama-server.exe");
        assert_eq!(stores.blockers_with(running, Some(&other)), NOTHING);

        let own = Stores::new("uso-la-suya");
        own.save_llama("llama_a", INSTALL_DIR);
        assert_eq!(
            own.blockers_with(running, Some(&other)),
            [BY_RUNNING_EXE, BY_PROFILE]
        );
    }

    /// Con un perfil ilegible no se sabe a qué carpeta apunta: no se borra.
    #[test]
    fn un_perfil_ilegible_de_cualquier_motor_impide_comprobar_el_uso() {
        for folder in ["profiles", "strata-profiles", "llama-profiles"] {
            let stores = Stores::new("uso-ilegible");
            let folder_path = stores.dir.path().join(folder);
            std::fs::create_dir_all(&folder_path).expect("crear");
            std::fs::write(folder_path.join("llama_roto.json"), b"{").expect("escribir");
            std::fs::write(folder_path.join("roto.json"), b"{").expect("escribir");
            let error = usage_blockers(
                Path::new(INSTALL_DIR),
                &Supervisor::new(Default::default()).status(),
                None,
                &stores.basalt,
                &stores.strata,
                &stores.llama,
            )
            .expect_err(folder);
            assert!(
                error.text().has("install.reason.usageNotChecked"),
                "{folder}: {error}"
            );
        }
    }

    // -----------------------------------------------------------------------
    // Pipeline completo de instalación (doble de prueba por el MISMO sumidero
    // que el transporte real; ninguna prueba toca la red)
    // -----------------------------------------------------------------------

    /// Doble de prueba: sirve una fixture en memoria por el sumidero real
    /// (escritura + hash + tope son la MISMA implementación que la del
    /// transporte de producción; solo cambia el origen de los bytes).
    struct FixtureTransport {
        payload: Vec<u8>,
        calls: AtomicUsize,
    }

    impl FixtureTransport {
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

    impl AssetDownloadTransport for FixtureTransport {
        fn fetch_asset<'a>(
            &'a self,
            request: AssetDownloadRequest<'a>,
        ) -> BoxFuture<'a, Result<DownloadOutcome, DownloadError>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                // T1.5A (corrección): el doble también respeta el token de
                // cancelación y el observador de progreso (misma tubería
                // que el transporte de producción).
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

    fn build_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).expect("crear el zip de prueba");
        let mut writer = zip::ZipWriter::new(file);
        for (name, content) in entries {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("iniciar la entrada");
            writer.write_all(content).expect("escribir la entrada");
        }
        writer.finish().expect("cerrar el zip");
    }

    /// Contexto de instalación de las pruebas de pipeline: motor sintético,
    /// fuente tipada coincidente con la URL por defecto del fixture.
    fn pipeline_context<'a>(
        root: &'a Path,
        engine_id: &'a EngineId,
        source: &'a EngineSource,
        version: &'a str,
        releases: &'a [CatalogRelease],
        manifest: &'a EngineManifest,
        digest: [u8; 32],
    ) -> InstallContext<'a> {
        let release = releases
            .iter()
            .find(|release| release.version.as_deref() == Some(version))
            .expect("la release existe");
        let asset = &release.assets[0];
        let package = &manifest.packages[0];
        InstallContext {
            engines_root: root,
            engine_id,
            source,
            version,
            release,
            asset,
            package,
            digest,
            // El fixture publica tamaño (el instalador lo exige); el tope es
            // el propio tamaño publicado (muy por debajo del absoluto).
            download_max_bytes: asset.size_bytes.unwrap_or(MAX_ABSOLUTE_DOWNLOAD_BYTES),
            companions: Vec::new(),
            libraries: Vec::new(),
            replace: false,
            // Las pruebas de pipeline no tienen interfaz ni cancelación:
            // sin puente de progreso y sin token.
            progress: None,
            cancel: None,
            now_ms: 1_700_000_000_000,
        }
    }

    fn pipeline_fixtures() -> (EngineId, EngineSource, EngineManifest, CatalogRelease) {
        let engine_id = EngineId::parse("motor-prueba").expect("identificador válido");
        let source = EngineSource::GitHubReleases {
            owner: "jestest".to_string(),
            repo: "motortest".to_string(),
            build_pointer: None,
        };
        let manifest = synthetic_manifest();
        let releases = vec![release(
            "1.0.0",
            vec![asset("motor-v1.0.0-windows-x64.zip", None, None)],
        )];
        (
            engine_id,
            source,
            manifest,
            releases.into_iter().next().expect("hay release"),
        )
    }

    #[tokio::test]
    async fn la_instalación_completa_deja_recibo_y_limpia_la_preparación() {
        let dir = TempDir::new("install-ok");
        let root = dir.path();
        // Package fixture: el entrypoint declarado por el manifiesto.
        let archive = dir.path().join("fixture.zip");
        build_zip(
            &archive,
            &[("bin/motor.exe", b"contenido del ejecutable".as_slice())],
        );
        let payload = std::fs::read(&archive).expect("leer la fixture");
        let digest = sha256_of(&payload);
        let payload_len = payload.len();

        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        let transport = FixtureTransport::new(payload);
        let context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );

        let report = install_package(&transport, &context)
            .await
            .expect("la instalación procede");

        // El destino final contiene la carga + el recibo (viajaron juntos).
        let final_dir = installation_dir(root, "motor-prueba", "1.0.0");
        assert_eq!(report.install_dir, final_dir.to_string_lossy());
        assert_eq!(report.engine_id, "motor-prueba");
        assert_eq!(report.version, "1.0.0");
        assert_eq!(report.asset_name, "motor-v1.0.0-windows-x64.zip");
        assert_eq!(report.digest, format!("sha256:{}", to_hex(&digest)));
        assert_eq!(report.size_bytes, payload_len as u64);
        assert_eq!(report.installed_at_ms, 1_700_000_000_000);
        assert!(report.installation_id.starts_with("app-motor-prueba-"));
        assert_eq!(
            report.exe_path,
            final_dir.join("bin").join("motor.exe").to_string_lossy()
        );

        // La carga extraída y el recibo están en el destino final.
        assert!(final_dir.join("bin").join("motor.exe").is_file());
        assert!(final_dir.join(RECEIPT_FILE_NAME).is_file());
        // La preparación se vació (éxito: ya no contiene nada útil; la raíz
        // `.staging` se conserva —puede haber instalaciones concurrentes—).
        let staging_root = root.join(".staging");
        assert!(
            std::fs::read_dir(&staging_root)
                .expect("leer la preparación")
                .next()
                .is_none(),
            "la preparación no deja residuos"
        );

        // La instalación queda listada por el escaneo de recibos (el
        // descubrimiento la reportará como instalación de la app).
        let scan = scan_receipts(root);
        assert_eq!(scan.receipts.len(), 1);
        assert_eq!(scan.receipts[0].installation_id, report.installation_id);
        assert_eq!(transport.call_count(), 1);

        // Reinstalar la misma versión: se rechaza (no se sobrescribe) y no
        // se descarga nada.
        let error = install_package(&transport, &context)
            .await
            .expect_err("no se sobrescribe");
        assert_eq!(error.code(), "alreadyInstalled");
        assert_eq!(transport.call_count(), 1, "no se descarga nada");
    }

    #[tokio::test]
    async fn un_digest_que_no_coincide_borra_todo_y_declara_el_error() {
        let dir = TempDir::new("install-mismatch");
        let root = dir.path();
        let archive = dir.path().join("fixture.zip");
        build_zip(&archive, &[("bin/motor.exe", b"contenido".as_slice())]);
        let payload = std::fs::read(&archive).expect("leer la fixture");

        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        // El transporte sirve los bytes REALES pero el contexto espera el
        // digest de OTRO paquete: la verificación en streaming debe fallar.
        let wrong_digest = sha256_of(b"otro paquete");
        let transport = FixtureTransport::new(payload);
        let context = pipeline_context(
            root,
            &engine_id,
            &source,
            "1.0.0",
            &releases,
            &manifest,
            wrong_digest,
        );

        let error = install_package(&transport, &context)
            .await
            .expect_err("el digest debe rechazarse");
        assert_eq!(error.code(), "digestMismatch");
        // Garbage collection: la preparación se vació (sin residuos) y el
        // destino final no existe (nunca se tocó).
        let staging_root = root.join(".staging");
        assert!(
            std::fs::read_dir(&staging_root)
                .expect("leer la preparación")
                .next()
                .is_none(),
            "la preparación no deja residuos"
        );
        assert!(!installation_dir(root, "motor-prueba", "1.0.0").exists());
    }

    #[tokio::test]
    async fn una_url_publicada_que_no_cruza_con_la_fuente_se_rechaza() {
        let dir = TempDir::new("install-url");
        let root = dir.path();
        let archive = dir.path().join("fixture.zip");
        build_zip(&archive, &[("bin/motor.exe", b"contenido".as_slice())]);
        let payload = std::fs::read(&archive).expect("leer la fixture");

        let (engine_id, source, manifest, _release) = pipeline_fixtures();
        // URL publicada que NO coincide con la forma esperada a partir de la
        // fuente tipada (otro propietario): un catálogo manipulado no puede
        // dirigir la descarga.
        let tampered = release(
            "1.0.0",
            vec![asset(
                "motor-v1.0.0-windows-x64.zip",
                None,
                Some(
                    "https://github.com/ajeno/motortest/releases/download/v1.0.0/motor-v1.0.0-windows-x64.zip",
                ),
            )],
        );
        let releases = vec![tampered];
        let digest = sha256_of(&payload);
        let transport = FixtureTransport::new(payload);
        let context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );

        let error = install_package(&transport, &context)
            .await
            .expect_err("la URL debe rechazarse");
        assert_eq!(error.code(), "sourceRejected");
        // Ni red ni preparación: el rechazo es previo a cualquier efecto.
        assert_eq!(transport.call_count(), 0);
        assert!(!root.join(".staging").exists());
    }

    #[tokio::test]
    async fn un_paquete_sin_el_entrypoint_declarado_se_descarta() {
        let dir = TempDir::new("install-entrypoint");
        let root = dir.path();
        // El archive NO contiene el entrypoint declarado por el manifiesto
        // (`bin/motor.exe`): fail-closed, se descarta la carga.
        let archive = dir.path().join("fixture.zip");
        build_zip(&archive, &[("otro/lugar.txt", b"nada que ver".as_slice())]);
        let payload = std::fs::read(&archive).expect("leer la fixture");

        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        let digest = sha256_of(&payload);
        let transport = FixtureTransport::new(payload);
        let context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );

        let error = install_package(&transport, &context)
            .await
            .expect_err("el entrypoint debe existir");
        assert_eq!(error.code(), "entrypointMissing");
        // Garbage collection: la preparación se vació (sin residuos) y el
        // destino final queda intacto (ausente).
        let staging_root = root.join(".staging");
        assert!(
            std::fs::read_dir(&staging_root)
                .expect("leer la preparación")
                .next()
                .is_none(),
            "la preparación no deja residuos"
        );
        assert!(!installation_dir(root, "motor-prueba", "1.0.0").exists());
    }

    #[tokio::test]
    async fn un_paquete_con_carpeta_raíz_única_se_achata_y_se_instala() {
        // T1.5A (corrección) — fallo REAL de la validación manual
        // (2026-12-10): los paquetes oficiales de Basalt envuelven su
        // contenido en UNA carpeta raíz con el nombre del paquete.
        // Evidencia: `tar -tf` sobre basalt-v0.7.2-windows-x64.zip (202
        // entradas) y basalt-v0.7.0-windows-x64.zip (200 entradas), ejecutable
        // en `<raíz>/bin/basalt.exe` en AMBOS (la estructura NO cambió entre
        // versiones). El manifiesto declara el entrypoint relativo al
        // contenido: sin achatar el envoltorio, un paquete correcto fallaba
        // con `entrypointMissing`. El zip de esta prueba reproduce la
        // estructura REAL observada.
        let dir = TempDir::new("install-wrapper");
        let root = dir.path();
        let archive = dir.path().join("fixture.zip");
        build_zip(
            &archive,
            &[
                (
                    "motor-v1.0.0-windows-x64/bin/motor.exe",
                    b"contenido del ejecutable".as_slice(),
                ),
                (
                    "motor-v1.0.0-windows-x64/requirements.txt",
                    b"numpy==2.5.3\n".as_slice(),
                ),
                (
                    "motor-v1.0.0-windows-x64/docs/platforms.md",
                    b"# Platforms\n".as_slice(),
                ),
            ],
        );
        let payload = std::fs::read(&archive).expect("leer la fixture");
        let digest = sha256_of(&payload);

        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        let transport = FixtureTransport::new(payload);
        let context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );

        let report = install_package(&transport, &context)
            .await
            .expect("la instalación procede");

        // El contenido queda a PRIMER nivel de la instalación: el entrypoint
        // donde el manifiesto lo declara y la carpeta envoltorio desaparece.
        let final_dir = installation_dir(root, "motor-prueba", "1.0.0");
        assert!(final_dir.join("bin").join("motor.exe").is_file());
        assert!(final_dir.join("requirements.txt").is_file());
        assert!(final_dir.join("docs").join("platforms.md").is_file());
        assert!(
            !final_dir.join("motor-v1.0.0-windows-x64").exists(),
            "la carpeta envoltorio no queda en la instalación"
        );
        assert_eq!(
            report.exe_path,
            final_dir.join("bin").join("motor.exe").to_string_lossy()
        );
        // El recibo viaja con la carga y la instalación es descubrible.
        assert!(final_dir.join(RECEIPT_FILE_NAME).is_file());
        let scan = scan_receipts(root);
        assert_eq!(scan.receipts.len(), 1);
        assert_eq!(scan.receipts[0].installation_id, report.installation_id);
    }

    #[tokio::test]
    async fn una_carpeta_raíz_sin_el_entrypoint_se_rechaza_con_diagnóstico() {
        // T1.5A (corrección): una carpeta única que NO contiene el
        // entrypoint NO se achata (achatarla no ayudaría): el rechazo lleva
        // el diagnóstico de qué se encontró realmente (lo lee el modo
        // avanzado). Fail-closed: se descarta la carga.
        let dir = TempDir::new("install-wrapper-missing");
        let root = dir.path();
        let archive = dir.path().join("fixture.zip");
        build_zip(
            &archive,
            &[("otra-carpeta/lugar.txt", b"nada que ver".as_slice())],
        );
        let payload = std::fs::read(&archive).expect("leer la fixture");
        let digest = sha256_of(&payload);

        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        let transport = FixtureTransport::new(payload);
        let context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );

        let error = install_package(&transport, &context)
            .await
            .expect_err("el entrypoint debe existir");
        assert_eq!(error.code(), "entrypointMissing");
        match &error {
            InstallError::EntrypointMissing { found, .. } => {
                assert_eq!(
                    found,
                    &vec!["otra-carpeta".to_string()],
                    "el diagnóstico lleva el primer nivel real"
                );
            }
            other => panic!("error inesperado: {other}"),
        }
        // El mensaje también lleva el diagnóstico (modo avanzado).
        let message = error.to_string();
        assert!(
            message.contains("otra-carpeta"),
            "el mensaje lleva el diagnóstico: {message}"
        );
        // Garbage collection: sin residuos ni destino final.
        let staging_root = root.join(".staging");
        assert!(
            std::fs::read_dir(&staging_root)
                .expect("leer la preparación")
                .next()
                .is_none(),
            "la preparación no deja residuos"
        );
        assert!(!installation_dir(root, "motor-prueba", "1.0.0").exists());
    }

    /// Sirve cada paquete por el nombre con que acaba su URL.
    struct ByName(Vec<(&'static str, Vec<u8>)>);

    impl AssetDownloadTransport for ByName {
        fn fetch_asset<'a>(
            &'a self,
            request: AssetDownloadRequest<'a>,
        ) -> BoxFuture<'a, Result<DownloadOutcome, DownloadError>> {
            Box::pin(async move {
                let (_, payload) = self
                    .0
                    .iter()
                    .find(|(name, _)| request.url.ends_with(name))
                    .expect("paquete pedido");
                let mut sink = ChunkSink::with_progress(
                    request.dest_path,
                    request.max_bytes,
                    request.progress,
                    request.cancel,
                )?;
                sink.write_chunk(payload)?;
                sink.finish(request.expected_sha256)
            })
        }
    }

    const MAIN: &str = "motor-v1.0.0-windows-x64.zip";
    const LIBS: &str = "libs-v1.0.0-windows-x64.zip";

    /// Instala un paquete con su compañero; `libs` es lo que trae el segundo.
    async fn install_pair(
        root: &Path,
        libs: &[(&str, &[u8])],
        libs_digest: Option<[u8; 32]>,
    ) -> (Result<InstallReport, InstallError>, u64) {
        let zip = |name: &str, entries: &[(&str, &[u8])]| {
            let path = root.join(name);
            build_zip(&path, entries);
            std::fs::read(&path).expect("leer la fixture")
        };
        let main = zip("a.zip", &[("bin/motor.exe", b"motor"), ("ggml.dll", b"g")]);
        let libs = zip("b.zip", libs);
        let total = (main.len() + libs.len()) as u64;
        let published = |name: &str, bytes: &[u8], digest: Option<[u8; 32]>| CatalogAsset {
            size_bytes: Some(bytes.len() as u64),
            ..asset(
                name,
                Some(&format!(
                    "sha256:{}",
                    crate::engines::download::to_hex(&digest.unwrap_or(sha256_of(bytes)))
                )),
                None,
            )
        };
        let (engine_id, source, mut manifest, _) = pipeline_fixtures();
        manifest.packages[0].companions = vec!["libs-v*-windows-x64.zip".to_string()];
        let releases = vec![release(
            "1.0.0",
            vec![
                published(MAIN, &main, None),
                published(LIBS, &libs, libs_digest),
            ],
        )];
        let digest = sha256_of(&main);
        let mut context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );
        let libs_asset = &releases[0].assets[1];
        context.companions = vec![CompanionAsset {
            asset: libs_asset,
            digest: published_digest(libs_asset).expect("digest"),
            max_bytes: libs.len() as u64,
        }];
        let transport = ByName(vec![(MAIN, main), (LIBS, libs)]);
        (install_package(&transport, &context).await, total)
    }

    #[tokio::test]
    async fn un_paquete_con_compañero_se_instala_en_una_sola_carpeta() {
        let dir = TempDir::new("install-companion");
        let (report, _) = install_pair(dir.path(), &[("cudart64_13.dll", b"cuda")], None).await;
        let report = report.expect("se instala");
        let folder = Path::new(&report.install_dir);
        for file in ["bin/motor.exe", "ggml.dll", "cudart64_13.dll"] {
            assert!(folder.join(file).is_file(), "falta {file}");
        }
        // El recibo dice de dónde salió cada parte y se vuelve a leer.
        let scan = scan_receipts(dir.path());
        assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
        assert_eq!(scan.receipts[0].asset_name, MAIN);
        assert_eq!(scan.receipts[0].companions[0].asset_name, LIBS);
        assert!(top_level_names(&dir.path().join(STAGING_DIR_NAME)).is_empty());
    }

    #[tokio::test]
    async fn si_el_compañero_falla_no_se_instala_nada() {
        // Contenido alterado, y un archivo que ya trae el principal.
        let cases: [(&[(&str, &[u8])], Option<[u8; 32]>, &str); 2] = [
            (
                &[("cudart64_13.dll", b"x")],
                Some([7; 32]),
                "digestMismatch",
            ),
            (&[("ggml.dll", b"otro")], None, "packageMismatch"),
        ];
        for (libs, digest, code) in cases {
            let dir = TempDir::new("install-companion-ko");
            let (report, _) = install_pair(dir.path(), libs, digest).await;
            assert_eq!(report.expect_err("se rechaza").code(), code);
            assert!(!installation_dir(dir.path(), "motor-prueba", "1.0.0").exists());
            assert!(top_level_names(&dir.path().join(STAGING_DIR_NAME)).is_empty());
        }
    }

    #[test]
    fn dos_paquetes_informan_como_una_sola_descarga() {
        struct Seen(Mutex<Vec<(u64, u64)>>);
        impl ProgressObserver for Seen {
            fn bytes_received(&self, received: u64, total: u64) {
                self.0.lock().expect("libre").push((received, total));
            }
        }
        let seen = Seen(Mutex::new(Vec::new()));
        for (before, received, own) in [(0, 30, 100), (100, 5, 50)] {
            CombinedProgress {
                inner: &seen,
                before,
                total: 150,
            }
            .bytes_received(received, own);
        }
        assert_eq!(*seen.0.lock().expect("libre"), [(30, 150), (105, 150)]);
    }

    #[tokio::test]
    async fn una_instalación_cancelada_no_publica_nada() {
        // T1.5A (corrección): token de cancelación activado ANTES de la
        // instalación → el bucle de descarga lo recoge entre chunks
        // (`cancelled`), la preparación se limpia y NO se publica nada.
        let dir = TempDir::new("install-cancelled");
        let root = dir.path();
        let archive = dir.path().join("fixture.zip");
        build_zip(&archive, &[("bin/motor.exe", b"contenido".as_slice())]);
        let payload = std::fs::read(&archive).expect("leer la fixture");
        let digest = sha256_of(&payload);

        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        let transport = FixtureTransport::new(payload);
        let mut context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );
        context.cancel = Some(Arc::new(AtomicBool::new(true)));

        let error = install_package(&transport, &context)
            .await
            .expect_err("debe cancelarse");
        assert_eq!(error.code(), "cancelled");
        // Preparación limpiada y destino final ausente: lo cancelado no
        // se publica.
        let staging_root = root.join(".staging");
        assert!(
            std::fs::read_dir(&staging_root)
                .expect("leer la preparación")
                .next()
                .is_none(),
            "la preparación no deja residuos"
        );
        assert!(!installation_dir(root, "motor-prueba", "1.0.0").exists());
    }

    #[tokio::test]
    async fn el_pipeline_registra_la_instantánea_de_progreso() {
        // T1.5A (corrección): con puente (sin canal de interfaz), la
        // instalación registra en la instantánea del manager las fases; la
        // última es «Verificando» (la fase final antes del rename).
        let dir = TempDir::new("install-progress");
        let root = dir.path();
        let archive = dir.path().join("fixture.zip");
        build_zip(&archive, &[("bin/motor.exe", b"contenido".as_slice())]);
        let payload = std::fs::read(&archive).expect("leer la fixture");
        let digest = sha256_of(&payload);

        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        let transport = FixtureTransport::new(payload);
        let mut context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );
        let snapshot: Arc<Mutex<Option<InstallProgressDto>>> = Arc::new(Mutex::new(None));
        let bridge = Arc::new(InstallProgressBridge::new(None, Arc::clone(&snapshot)));
        context.progress = Some(Arc::clone(&bridge));

        install_package(&transport, &context)
            .await
            .expect("la instalación procede");
        let recorded = snapshot.lock().expect("instantánea").clone();
        assert_eq!(
            recorded.map(|dto| dto.phase),
            Some(InstallPhase::Verifying),
            "la instantánea refleja la última fase"
        );
    }

    // -----------------------------------------------------------------------
    // Paso final con sistema de archivos INYECTABLE (T1.5A, corrección del
    // fallo INTERMITENTE): dobles que fallan de forma transitoria N veces y
    // luego funcionan (el escenario del antivirus reteniendo el .exe recién
    // escrito que producía el `entrypointMissing` intermitente).
    // -----------------------------------------------------------------------

    /// Doble del sistema de archivos de la fase final que falla de forma
    /// TRANSITORIA las N primeras veces una ruta concreta (`flaky_metadata_path`)
    /// y luego delega en el sistema de archivos REAL. La ruta fallona simula
    /// al antivirus reteniendo el fichero/directorio recién escrito (el
    /// fallo que producía el `entrypointMissing` intermitente); las demás
    /// rutas delegan siempre en el fs real. `rename_failures`: fallos
    /// transitorios del rename final (`usize::MAX` = falla siempre).
    struct FlakyFinalStageFs {
        metadata_failures: AtomicUsize,
        rename_failures: AtomicUsize,
        flaky_metadata_path: PathBuf,
    }

    impl FlakyFinalStageFs {
        fn new(
            flaky_metadata_path: PathBuf,
            metadata_failures: usize,
            rename_failures: usize,
        ) -> Arc<dyn FinalStageFs> {
            Arc::new(Self {
                metadata_failures: AtomicUsize::new(metadata_failures),
                rename_failures: AtomicUsize::new(rename_failures),
                flaky_metadata_path,
            })
        }

        /// El error que produce el antivirus al retener el archivo recién
        /// escrito (`PermissionDenied`; en Windows los códigos crudos 32/33
        /// son los equivalentes de compartición/bloqueo).
        fn transient_error() -> std::io::Error {
            std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "el proceso no puede acceder al archivo (simulación del antivirus)",
            )
        }

        /// Consume un fallo transitorio pendiente (si lo hay): el contador
        /// NUNCA baja de 0 (sin desbordamientos: agotado = siempre Ok).
        fn take_transient(counter: &AtomicUsize) -> bool {
            if counter.load(Ordering::SeqCst) == 0 {
                return false;
            }
            counter.fetch_sub(1, Ordering::SeqCst);
            true
        }
    }

    impl FinalStageFs for FlakyFinalStageFs {
        fn metadata(&self, path: &Path) -> std::io::Result<std::fs::Metadata> {
            if path == self.flaky_metadata_path && Self::take_transient(&self.metadata_failures) {
                return Err(Self::transient_error());
            }
            std::fs::metadata(path)
        }

        fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
            if Self::take_transient(&self.rename_failures) {
                return Err(Self::transient_error());
            }
            std::fs::rename(from, to)
        }
    }

    /// Plan de instalación sintético para las pruebas del paso final con el
    /// sistema de archivos INYECTABLE: la preparación ya contiene el archive
    /// de fixture (la carga y el destino final se crean bajo la raíz de
    /// prueba). Los demás campos son los del pipeline de fixtures.
    fn final_stage_plan(
        staging: &Path,
        archive_path: &Path,
        payload: &Path,
        final_dir: &Path,
        fs: Arc<dyn FinalStageFs>,
        retry: FsRetryPolicy,
    ) -> InstallPlan {
        InstallPlan {
            engine_id: "motor-prueba".to_string(),
            version: "1.0.0".to_string(),
            digest: sha256_of(b"fixture"),
            downloaded_bytes: 0,
            now_ms: 1_700_000_000_000,
            release_id: 1,
            release_tag: "v1.0.0".to_string(),
            asset_id: 42,
            asset_name: "motor-v1.0.0-windows-x64.zip".to_string(),
            entrypoint: "bin/motor.exe".to_string(),
            archive_kind: ArchiveKind::Zip,
            source_owner: "jestest".to_string(),
            source_repo: "motortest".to_string(),
            staging: staging.to_path_buf(),
            payload: payload.to_path_buf(),
            archive_path: archive_path.to_path_buf(),
            companions: Vec::new(),
            libraries: Vec::new(),
            checks_card: false,
            replace: false,
            final_dir: final_dir.to_path_buf(),
            progress: None,
            cancel: None,
            fs,
            retry,
            // T1.7A: el ejecutor REAL nunca se invoca en estas pruebas (el
            // motor de fixture no es Strata: su instalación no ejecuta
            // programas —regla conservada de T1.5A—).
            task_runner: Arc::new(RealTaskRunner),
        }
    }

    /// Preparación + archive de fixture para las pruebas del paso final: un
    /// zip con UNA entrada (`bin/motor.exe`, el entrypoint declarado). La
    /// carga extraída tiene una sola entrada de primer nivel (`bin/`): el
    /// envoltorio no contiene el entrypoint completo (`bin/bin/motor.exe`
    /// no existe), así que NO se achata y la comprobación da directamente en
    /// `bin/motor.exe`.
    fn final_stage_setup(
        tag: &str,
    ) -> (
        TempDir,
        std::path::PathBuf,
        std::path::PathBuf,
        std::path::PathBuf,
        std::path::PathBuf,
    ) {
        let dir = TempDir::new(tag);
        let root = dir.path().to_path_buf();
        let staging = root.join(".staging").join("inst-inyectable");
        std::fs::create_dir_all(&staging).expect("crear la preparación");
        let archive_path = staging.join("package.zip");
        build_zip(
            &archive_path,
            &[("bin/motor.exe", b"contenido del ejecutable".as_slice())],
        );
        let payload = staging.join("payload");
        std::fs::create_dir_all(&payload).expect("crear la carga");
        let final_dir = root.join("motor-prueba").join("1.0.0");
        (dir, staging, archive_path, payload, final_dir)
    }

    // -----------------------------------------------------------------------
    // Paso final con errores transitorios (T1.5A, corrección del fallo
    // INTERMITENTE): la comprobación del entrypoint y el rename final
    // distinguen «no existe» de «no se pudo comprobar» y reintenta los
    // errores transitorios del sistema de archivos.
    // -----------------------------------------------------------------------

    #[test]
    fn un_fallo_transitorio_de_la_comprobación_del_entrypoint_se_reintenta_y_procede() {
        // El sistema de archivos falla de forma transitoria 3 veces al
        // comprobar el entrypoint (el antivirus retiene el .exe recién
        // escrito) y luego funciona: la instalación PROCEDE. Antes de la
        // corrección, el fallo informaba «no existe» → `entrypointMissing`
        // INTERMITENTE (el defecto real de la validación manual).
        let (_dir, staging, archive_path, payload, final_dir) =
            final_stage_setup("install-flaky-entrypoint");
        // La ruta fallona es EL ENTRYPOINT (lo que retiene el antivirus);
        // el resto de rutas delega en el fs real.
        let entrypoint_path = payload.join("bin").join("motor.exe");
        let fs = FlakyFinalStageFs::new(entrypoint_path, 3, 0);
        let plan = final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&fs),
            FsRetryPolicy::instant(),
        );
        let report = finalize_into_payload(&plan)
            .expect("la instalación procede tras los reintentos del entrypoint");
        assert_eq!(report.version, "1.0.0");
        assert!(final_dir.join("bin").join("motor.exe").is_file());
    }

    #[test]
    fn un_entrypoint_no_comprobable_de_forma_persistente_se_declara_entrypoint_check_failed() {
        // El sistema de archivos falla de forma transitoria SIEMPRE en el
        // entrypoint (los 5 intentos): `entrypointCheckFailed` con el error
        // REAL del sistema y el diagnóstico de primer nivel. NO se afirma
        // que falte (no se puede comprobar): se descarta la carga por
        // seguridad.
        let (_dir, staging, archive_path, payload, final_dir) =
            final_stage_setup("install-entrypoint-persistent");
        let entrypoint_path = payload.join("bin").join("motor.exe");
        let fs = FlakyFinalStageFs::new(entrypoint_path, usize::MAX, 0);
        let plan = final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&fs),
            FsRetryPolicy::instant(),
        );
        let error =
            finalize_into_payload(&plan).expect_err("no se puede comprobar: la carga se descarta");
        assert_eq!(error.code(), "entrypointCheckFailed");
        match &error {
            InstallError::EntrypointCheckFailed { reason, found, .. } => {
                assert!(
                    reason.carries("antivirus"),
                    "el error real del sistema viaja en el rechazo: {reason}"
                );
                assert_eq!(
                    found,
                    &vec!["bin".to_string()],
                    "diagnóstico de primer nivel"
                );
            }
            other => panic!("error inesperado: {other}"),
        }
        // El mensaje también lleva el diagnóstico (modo avanzado) y el
        // motivo real; el destino final NO se toca.
        let message = error.to_string();
        assert!(
            message.contains(r#"{"code":"install.item.name","params":{"name":"bin"}}"#),
            "el mensaje lleva el diagnóstico: {message}"
        );
        assert!(!final_dir.exists(), "el destino final no se toca");
    }

    #[test]
    fn un_error_no_transitorio_de_la_comprobación_no_se_reintenta() {
        // Un error que no es transitorio no tiene sentido reintentarlo: se
        // declara de INMEDIATO con `entrypointCheckFailed` (un solo intento)
        // con el error real del sistema.
        struct PermanentFs {
            attempts: AtomicUsize,
            flaky_path: PathBuf,
        }
        impl FinalStageFs for PermanentFs {
            fn metadata(&self, path: &Path) -> std::io::Result<std::fs::Metadata> {
                // Solo la ruta fallona (el entrypoint) falla de forma
                // PERMANENTE; el resto delega en el fs real.
                if path == self.flaky_path {
                    self.attempts.fetch_add(1, Ordering::SeqCst);
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "la entrada no es válida",
                    ));
                }
                std::fs::metadata(path)
            }
            fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
                std::fs::rename(from, to)
            }
        }
        let (_dir, staging, archive_path, payload, final_dir) =
            final_stage_setup("install-entrypoint-permanent");
        let concrete = Arc::new(PermanentFs {
            attempts: AtomicUsize::new(0),
            flaky_path: payload.join("bin").join("motor.exe"),
        });
        // Coerción unsize en el enlace tipado (el `.clone()` resuelve sobre
        // el receptor concreto y el enlace coerce a objeto de rasgo).
        let fs: Arc<dyn FinalStageFs> = concrete.clone();
        let plan = final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&fs),
            FsRetryPolicy::instant(),
        );
        let error = finalize_into_payload(&plan)
            .expect_err("el error no transitorio se declara de inmediato");
        assert_eq!(error.code(), "entrypointCheckFailed");
        assert_eq!(
            concrete.attempts.load(Ordering::SeqCst),
            1,
            "un error no transitorio NO se reintenta"
        );
        match &error {
            InstallError::EntrypointCheckFailed { reason, .. } => {
                assert!(reason.carries("entrada no es válida"), "{reason}");
            }
            other => panic!("error inesperado: {other}"),
        }
    }

    #[test]
    fn un_fallo_transitorio_del_envoltorio_se_reintenta_y_procede() {
        // T1.5A (corrección del fallo INTERMITENTE): el achataje del
        // envoltorio también comprueba con metadata (no `is_dir()`, que
        // confundía «no se pudo comprobar» con «no es directorio»). Un
        // fallo transitorio del sondeo del envoltorio se reintenta y la
        // instalación PROCEDE.
        let (_dir, staging, archive_path, payload, final_dir) =
            final_stage_setup("install-flaky-wrapper");
        // La ruta fallona es la carpeta envoltorio (única entrada de
        // primer nivel): el sondeo falla una vez y se reintenta.
        let wrapper_path = payload.join("bin");
        let fs = FlakyFinalStageFs::new(wrapper_path, 1, 0);
        let plan = final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&fs),
            FsRetryPolicy::instant(),
        );
        let report = finalize_into_payload(&plan)
            .expect("la instalación procede tras el reintento del envoltorio");
        assert_eq!(report.version, "1.0.0");
        assert!(final_dir.join("bin").join("motor.exe").is_file());
    }

    #[test]
    fn un_rename_final_bloqueado_de_forma_transitoria_se_reintenta_y_procede() {
        // Windows puede bloquear el rename staging → destino de forma
        // transitoria (el antivirus retiene un fichero de la carga recién
        // escrita): se reintenta y la instalación PROCEDE.
        let (_dir, staging, archive_path, payload, final_dir) =
            final_stage_setup("install-flaky-rename");
        // Sin fallos de metadata (la ruta fallona da igual: no se consume):
        // el rename final falla 2 veces de forma transitoria y luego
        // funciona.
        let flaky_path = payload.join("bin").join("motor.exe");
        let fs = FlakyFinalStageFs::new(flaky_path, 0, 2);
        let plan = final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&fs),
            FsRetryPolicy::instant(),
        );
        let report = finalize_into_payload(&plan)
            .expect("la instalación procede tras los reintentos del rename");
        assert_eq!(report.version, "1.0.0");
        assert!(final_dir.join("bin").join("motor.exe").is_file());
    }

    #[test]
    fn un_rename_final_bloqueado_de_forma_persistente_se_declara_con_el_error_real() {
        // El rename falla de forma transitoria SIEMPRE: se agotan los
        // reintentos y se declara el fallo de almacenamiento con el error
        // REAL del sistema. El destino final NO se toca.
        let (_dir, staging, archive_path, payload, final_dir) =
            final_stage_setup("install-rename-persistent");
        // Sin fallos de metadata; el rename final falla SIEMPRE de forma
        // transitoria: se agotan los reintentos y se declara el fallo.
        let flaky_path = payload.join("bin").join("motor.exe");
        let fs = FlakyFinalStageFs::new(flaky_path, 0, usize::MAX);
        let plan = final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&fs),
            FsRetryPolicy::instant(),
        );
        let error = finalize_into_payload(&plan).expect_err("el rename persistente se declara");
        assert_eq!(error.code(), "storageError");
        let message = error.to_string();
        assert!(
            message.contains("antivirus"),
            "el error real del sistema viaja en el rechazo: {message}"
        );
        assert!(!final_dir.exists(), "el destino final no se toca");
    }

    #[test]
    fn el_fallo_de_extracción_conserva_su_código_y_lleva_el_diagnóstico() {
        // T1.5A (punto 5): el fallo de extracción conserva su código estable
        // (la interfaz sigue diferenciando el rechazo) y el mensaje lleva el
        // error real del sistema + las primeras entradas de primer nivel
        // extraídas antes del fallo (diagnóstico del modo avanzado).
        let error = InstallError::ExtractDiagnosed {
            error: Box::new(ExtractError::Io(
                "el sistema respondió: acceso denegado".into(),
            )),
            found: vec!["bin".to_string(), "docs".to_string()],
        };
        assert_eq!(error.code(), "io", "el código estable se conserva");
        let message = error.to_string();
        assert!(message.contains("acceso denegado"), "{message}");
        assert!(message.contains(
                r#"[{"code":"install.item.name","params":{"name":"bin"}},{"code":"install.item.name","params":{"name":"docs"}}]"#
            ), "{message}");
        // Un fallo cancelado conserva SU código (la interfaz lo trata como
        // cancelación, no como fallo).
        let cancelled = InstallError::ExtractDiagnosed {
            error: Box::new(ExtractError::Cancelled),
            found: Vec::new(),
        };
        assert_eq!(cancelled.code(), "cancelled");
    }

    #[tokio::test]
    async fn un_archive_dañado_se_declara_con_el_código_de_extracción_y_diagnóstico() {
        // Pipeline completo: el archive dañado rechaza con su código estable
        // (`invalidArchive`, anidado en la extracción) + diagnóstico de
        // primer nivel (la carga quedó vacía). Garbage collection: sin
        // residuos ni destino final.
        let dir = TempDir::new("install-broken-archive");
        let root = dir.path();
        let archive = dir.path().join("fixture.zip");
        std::fs::write(&archive, b"esto no es un zip").expect("escribir basura");
        let payload_bytes = std::fs::read(&archive).expect("leer la fixture");
        let digest = sha256_of(&payload_bytes);
        let (engine_id, source, manifest, releases) = pipeline_fixtures();
        let releases = vec![releases];
        let transport = FixtureTransport::new(payload_bytes);
        let context = pipeline_context(
            root, &engine_id, &source, "1.0.0", &releases, &manifest, digest,
        );
        let error = install_package(&transport, &context)
            .await
            .expect_err("el archive dañado debe rechazarse");
        assert_eq!(error.code(), "invalidArchive");
        let message = error.to_string();
        assert!(
            message.contains("install.contents.empty"),
            "el diagnóstico de primer nivel viaja en el mensaje: {message}"
        );
        let staging_root = root.join(".staging");
        assert!(
            std::fs::read_dir(&staging_root)
                .expect("leer la preparación")
                .next()
                .is_none(),
            "la preparación no deja residuos"
        );
        assert!(!installation_dir(root, "motor-prueba", "1.0.0").exists());
    }

    #[test]
    fn la_clasificación_de_error_transitorio_es_la_de_windows() {
        // `PermissionDenied` (ACCESS_DENIED) es transitorio; los códigos
        // crudos de compartición/bloqueo de Windows (32 SHARING_VIOLATION,
        // 33 LOCK_VIOLATION) también; `NotFound` y «Other» NO lo son.
        assert!(is_transient_fs_error(&std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "denegado",
        )));
        #[cfg(windows)]
        {
            assert!(is_transient_fs_error(&std::io::Error::from_raw_os_error(
                32
            )));
            assert!(is_transient_fs_error(&std::io::Error::from_raw_os_error(
                33
            )));
        }
        assert!(!is_transient_fs_error(&std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no existe",
        )));
        assert!(!is_transient_fs_error(&std::io::Error::new(
            std::io::ErrorKind::Other,
            "otro",
        )));
    }

    // -----------------------------------------------------------------------
    // Reproducción MANUAL del fallo INTERMITENTE (T1.5A, corrección —
    // validación manual del 2026-12-10): instalar Basalt 0.7.2 desde la app
    // falló DOS veces con `entrypointMissing` (descarga completa, SHA-256
    // correcto, fallo tras «Extrayendo…»); al TERCER intento, sin cambiar
    // nada, se instaló bien: el fallo es INTERMITENTE.
    // -----------------------------------------------------------------------

    /// Reproducción del flujo de instalación REAL de Basalt 0.7.2 (la API
    /// real, no la UI): CINCO iteraciones seguidas de resolución + descarga
    /// verificada + extracción + verificación del entrypoint + recibo +
    /// rename atómico, desinstalando cada iteración antes de la siguiente
    /// (al terminar no queda nada). Anota el resultado de cada iteración
    /// (`println!`, leer con `--nocapture`) y exige que las CINCO instalen:
    /// el fallo intermitente es justo lo que se reproduce (o no) aquí.
    ///
    /// API real: registro y manifiesto incorporados del motor, catálogo
    /// REAL (GitHub; se consulta UNA sola vez —el catálogo no cambia entre
    /// iteraciones: lo intermitente está en la instalación—), hechos
    /// REALES del equipo (sondeo), contexto real de dependencias,
    /// `resolve_install_package`, `install_package` con
    /// `GithubAssetDownloadTransport` (descarga real verificada con
    /// SHA-256) y `uninstall_receipt` para desinstalar. Diferencia
    /// DECLARADA con la app: la raíz de instalaciones es una carpeta
    /// temporal (la app usa la carpeta de datos local, que necesita el
    /// `AppHandle` de Tauri); nada más cambia.
    ///
    /// Ejecución manual documentada:
    /// ```text
    /// cargo test --lib engines::install -- --ignored --nocapture
    /// ```
    #[tokio::test]
    #[ignore = "reproducción manual con red y equipo reales: 5 instalaciones consecutivas de Basalt 0.7.2"]
    async fn reproduccion_manual_del_fallo_intermitente_basalt_072() {
        const VERSION: &str = "0.7.2";
        const ITERATIONS: usize = 5;

        // 1. Motor REAL + manifiesto REAL incorporado (la MISMA vía que
        //    `run_install_job`).
        let id = crate::engines::registry::basalt_id();
        let definition = EngineRegistry::builtin()
            .get(&id)
            .cloned()
            .expect("el registro conoce Basalt");
        assert!(definition.is_functional(), "Basalt es instalable");
        let source = definition
            .source
            .clone()
            .expect("Basalt tiene fuente oficial verificada");
        let manifest = crate::engines::manifest::load_builtin(id.as_str())
            .expect("el manifiesto de Basalt es válido")
            .expect("Basalt tiene manifiesto de paquetes");

        // 2. Catálogo REAL (GitHub): una sola consulta para todas las
        //    iteraciones (límite de peticiones de la API pública).
        let cache = CatalogCache::default();
        let catalog_transport = crate::engines::catalog::GithubReleasesTransport::new();
        let catalog_report = crate::engines::catalog::refresh_engine(
            &cache,
            &catalog_transport,
            &definition,
            &[],
            None,
            now_ms(),
        )
        .await
        .expect("la consulta del catálogo se completa");
        assert!(
            catalog_report.error.is_none(),
            "la consulta real del catálogo debe tener éxito: {:?}",
            catalog_report.error
        );
        let releases = cache.cached_releases(id.as_str());
        assert!(
            releases
                .iter()
                .any(|release| release.version.as_deref() == Some(VERSION)),
            "el catálogo conservado tiene la versión {VERSION}"
        );

        // 3. Hechos REALES del equipo + contexto real de dependencias
        //    (LOS MISMOS insumos que `engine_compatibility` y
        //    `run_install_job`). El sondeo es bloqueante: al pool de
        //    bloqueo (patrón del proyecto).
        let dir = TempDir::new("repro-basalt");
        let root = dir.path().join("engines");
        let facts = {
            use crate::system::probe::SystemProbe as _;
            let data_dir = dir.path().to_path_buf();
            tauri::async_runtime::spawn_blocking(move || {
                crate::system::real::RealSystemProbe.probe(Some(&data_dir))
            })
            .await
            .expect("el sondeo del equipo se completa")
        };
        let (dependencies, _dependency_notes) =
            crate::engines::requirements::machine_dependency_context(&manifest, &facts)
                .await
                .expect("el contexto de dependencias se completa");

        // 4. Resolución REAL del paquete (compatibilidad revalidada +
        //    digest publicado + tamaño publicado).
        let resolution =
            resolve_install_package(&releases, &manifest, &facts, &dependencies, VERSION)
                .unwrap_or_else(|error| {
                    panic!(
                        "la resolución real de Basalt {VERSION} en este equipo debe proceder: {}",
                        error
                    )
                });

        // 5. CINCO instalaciones consecutivas REALES: cada iteración
        //    desinstala antes de la siguiente (al terminar, nada queda).
        let mut failures = 0usize;
        for iteration in 1..=ITERATIONS {
            let context = InstallContext {
                engines_root: &root,
                engine_id: &id,
                source: &source,
                version: VERSION,
                release: resolution.release,
                asset: resolution.asset,
                package: resolution.package,
                digest: resolution.digest,
                download_max_bytes: resolution.download_max_bytes,
                companions: resolution.companions.clone(),
                libraries: resolution.libraries.clone(),
                replace: false,
                progress: None,
                cancel: None,
                now_ms: now_ms(),
            };
            let result = install_package(
                &crate::engines::download::GithubAssetDownloadTransport::new(),
                &context,
            )
            .await;
            match result {
                Ok(report) => {
                    println!(
                        "iteración {iteration}/{ITERATIONS}: instalado en {} (entrypoint: {})",
                        report.install_dir, report.exe_path
                    );
                    // Desinstalación REAL (la MISMA vía estructural que
                    // `engine_uninstall`, sin las comprobaciones de uso
                    // que necesitan el estado de Tauri).
                    let removed = uninstall_receipt(&root, &report.installation_id, now_ms())
                        .expect("la desinstalación de la iteración procede");
                    println!(
                        "iteración {iteration}/{ITERATIONS}: desinstalado {}",
                        removed.install_dir
                    );
                }
                Err(error) => {
                    failures += 1;
                    println!(
                        "iteración {iteration}/{ITERATIONS}: FALLÓ con `{}`: {}",
                        error.code(),
                        error
                    );
                }
            }
        }

        // Al terminar, no queda NADA: sin instalación, sin residuos de
        // preparación y sin papelera.
        assert!(
            !root.join(id.as_str()).join(VERSION).exists(),
            "al terminar no queda ninguna instalación"
        );
        println!(
            "resumen: {failures} de {ITERATIONS} iteraciones fallaron (fallo intermitente si > 0)"
        );
        assert_eq!(
            failures, 0,
            "las {ITERATIONS} instalaciones consecutivas REALES deben proceder \
             (el fallo intermitente es el defecto que se reproduce)"
        );
    }

    // -----------------------------------------------------------------------
    // Golden files de los contratos de instalación (T1.5A, corrección)
    // -----------------------------------------------------------------------

    #[test]
    fn los_contratos_de_instalación_dejan_goldens_para_la_interfaz() {
        // T1.5A (corrección): los contratos de instalación que consume la
        // interfaz —RESULTADO (informe), ERRORES (rechazos con código
        // estable), PROGRESO (una actualización por fase) y ESTADO (activa
        // + inactiva)— se serializan con la SERIALIZACIÓN REAL (la misma que
        // produce el IPC) y se COMPARAN contra sus golden files (la
        // regresión TS `src/lib/__tests__/engineInstaller.golden.test.ts`
        // los valida con las guardas TS). Regeneración deliberada solo con
        // `LAWA_UPDATE_GOLDEN=1`.
        //
        // Los valores son deterministas (fixtures fijos): el golden fija la
        // FORMA del contrato (claves camelCase, tipos, códigos estables), no
        // valores de una máquina real.
        let digest_hex = to_hex(&sha256_of(b"paquete"));

        // 1. RESULTADO: informe de instalación completada. T1.5B: el campo
        //    `preparation` es ADITIVO (flujo continuo): aquí el golden fija
        //    la forma SIN preparación (`null`: el contrato acepta un informe
        //    de instalación sin resultado de preparación —p. ej. un motor sin
        //    dependencias appManaged—).
        let report = InstallReport {
            engine_id: "basalt".to_string(),
            version: "0.7.2".to_string(),
            installation_id: "app-basalt-0123456789abcdef".to_string(),
            install_dir: r"C:\ficticio\instalaciones\engines\basalt\0.7.2".to_string(),
            exe_path: r"C:\ficticio\instalaciones\engines\basalt\0.7.2\bin\basalt.exe".to_string(),
            asset_id: 853_518_959,
            asset_name: "basalt-v0.7.2-windows-x64.zip".to_string(),
            release_tag: "v0.7.2".to_string(),
            digest: format!("sha256:{digest_hex}"),
            size_bytes: 80_145_993,
            installed_at_ms: 1_700_000_000_000,
            preparation: None,
        };
        crate::engines::golden::assert_golden("engine_install_report", &report);

        // 2. ERRORES: rechazos representativos con código estable (digest
        //    ausente, tamaño de descarga excedido —código anidado de la
        //    descarga—, cancelación, entrypoint ausente —T1.5A corrección:
        //    el mensaje lleva el diagnóstico de qué se encontró—, entrypoint
        //    NO COMPROBABLE —T1.5A corrección del fallo INTERMITENTE: el
        //    mensaje lleva el error real del sistema— y fallo de extracción
        //    con diagnóstico —conserva su código anidado—).
        let errors = vec![
            InstallCommandError::from(InstallError::DigestMissing),
            InstallCommandError::from(InstallError::Download(DownloadError::TooLarge)),
            InstallCommandError::from(InstallError::Cancelled),
            InstallCommandError::from(InstallError::EntrypointMissing {
                entrypoint: "bin/basalt.exe".to_string(),
                found: vec!["bin".to_string(), "serve".to_string()],
            }),
            InstallCommandError::from(InstallError::EntrypointCheckFailed {
                entrypoint: "bin/basalt.exe".to_string(),
                reason: "el proceso no puede acceder al archivo (simulación del antivirus)".into(),
                found: vec!["bin".to_string(), "serve".to_string()],
            }),
            InstallCommandError::from(InstallError::ExtractDiagnosed {
                error: Box::new(ExtractError::Io(
                    "el sistema respondió: acceso denegado".into(),
                )),
                found: vec!["bin".to_string()],
            }),
            // T1.7A — verificación post-extracción del segundo motor
            // (Strata): el contrato `install.ps1` es explícito — si la
            // verificación falla, NO se instaló nada—.
            InstallCommandError::from(InstallError::StrataFeedCheckFailed {
                exit_code: 5,
                detail: "código de salida 5 · stderr: ficticio".into(),
            }),
            InstallCommandError::from(InstallError::StrataFeedCheckIncomplete {
                reason: "el plazo de la verificación se agotó".into(),
            }),
        ];
        crate::engines::golden::assert_golden("engine_install_error", &errors);

        // 3. PROGRESO: una actualización por fase (bytes solo durante la
        //    descarga; las otras fases son solo texto). T1.5B: el contrato
        //    incluye las fases del flujo continuo de preparación con los
        //    códigos del módulo de preparación
        //    (creatingEnvironment/installingPackages/verifyingEnvironment) y
        //    el conteo «X de Y» REAL de pip en la fase de paquetes: la
        //    preparación es fase más de la MISMA operación.
        let progress = vec![
            InstallProgressDto {
                phase: InstallPhase::Downloading,
                received_bytes: Some(45 * 1024 * 1024),
                total_bytes: Some(76 * 1024 * 1024),
                packages_collected: None,
                packages_total: None,
            },
            InstallProgressDto {
                phase: InstallPhase::Extracting,
                received_bytes: None,
                total_bytes: None,
                packages_collected: None,
                packages_total: None,
            },
            InstallProgressDto {
                phase: InstallPhase::Verifying,
                received_bytes: None,
                total_bytes: None,
                packages_collected: None,
                packages_total: None,
            },
            InstallProgressDto {
                phase: InstallPhase::CreatingEnvironment,
                received_bytes: None,
                total_bytes: None,
                packages_collected: None,
                packages_total: None,
            },
            InstallProgressDto {
                phase: InstallPhase::InstallingPackages,
                received_bytes: None,
                total_bytes: None,
                packages_collected: Some(5),
                packages_total: Some(9),
            },
            InstallProgressDto {
                phase: InstallPhase::VerifyingEnvironment,
                received_bytes: None,
                total_bytes: None,
                packages_collected: None,
                packages_total: None,
            },
        ];
        crate::engines::golden::assert_golden("engine_install_progress", &progress);

        // 4. ESTADO: instalación activa (con progreso) + inactiva.
        let statuses = vec![
            InstallStatusDto {
                in_progress: true,
                engine_id: Some("basalt".to_string()),
                version: Some("0.7.2".to_string()),
                started_at_ms: Some(1_700_000_000_000),
                progress: Some(progress[0].clone()),
            },
            InstallStatusDto {
                in_progress: false,
                engine_id: None,
                version: None,
                started_at_ms: None,
                progress: None,
            },
        ];
        crate::engines::golden::assert_golden("engine_install_status", &statuses);
    }

    // -----------------------------------------------------------------------
    // Regla «sin ejecutar nada» (revisión estática de los módulos de T1.5A)
    // -----------------------------------------------------------------------

    #[test]
    fn los_modulos_de_instalación_no_lanzan_programas() {
        // Revisión estática (T1.5A, corrección): los módulos de instalación
        // (descarga, extracción e instalación) no contienen llamadas de
        // lanzamiento de programas — la MISMA regla que T1.4C fijó para sus
        // módulos con prueba estática—. Las agujas se ensamblan desde
        // fragmentos para que el fuente de ESTA prueba no las contenga de
        // forma literal (si las contuviera, la propia revisión fallaría).
        // T1.7A: la regla se conserva —la verificación post-extracción de
        // Strata NO lanza programas directamente: pasa por la frontera
        // inyectable `TaskRunner` (la misma de la preparación de T1.5B)—.
        let process = "process";
        let command = "Command";
        let new = "new";
        let process_command = [process, command].join("::");
        let command_new = [command, "::", new].join("");
        for (name, source) in [
            ("engines/download.rs", include_str!("download.rs")),
            ("engines/extract.rs", include_str!("extract.rs")),
            ("engines/install.rs", include_str!("install.rs")),
        ] {
            assert!(
                !source.contains(&process_command),
                "{name} contiene un lanzamiento de programas ({process_command})"
            );
            assert!(
                !source.contains(&command_new),
                "{name} contiene un lanzamiento de programas ({command_new})"
            );
        }
    }

    // -----------------------------------------------------------------------
    // Strata (T1.7A): verificación post-extracción (comando documentado bajo
    // supervisor; reproducida de `install.ps1`). Las pruebas guionizan el
    // resultado en la frontera `TaskRunner`: NUNCA se lanza el Terminal real.
    // -----------------------------------------------------------------------

    /// Lanzamiento exacto registrado por el doble (contrato con la capa de
    /// procesos: programa, argumentos, entorno, directorio y plazos).
    #[derive(Debug, Clone)]
    struct CapturedLaunch {
        program: std::path::PathBuf,
        args: Vec<String>,
        working_dir: Option<std::path::PathBuf>,
        env: Option<Vec<(String, String)>>,
        hide_window: bool,
        timeout: Option<Duration>,
        inactivity_timeout: Option<Duration>,
    }

    /// Doble guionizado de la frontera de ejecución (mismo patrón que el de
    /// [`super::prepare`]): registra el lanzamiento EXACTO y devuelve el
    /// resultado guionizado.
    struct ScriptedTaskRunner {
        result: TaskResult,
        captured: Mutex<Option<CapturedLaunch>>,
    }

    impl ScriptedTaskRunner {
        fn new(result: TaskResult) -> Arc<Self> {
            Arc::new(Self {
                result,
                captured: Mutex::new(None),
            })
        }

        fn launch(&self) -> Option<CapturedLaunch> {
            self.captured.lock().expect("mutex sano").clone()
        }
    }

    impl TaskRunner for ScriptedTaskRunner {
        fn run(
            &self,
            request: TaskRequest,
        ) -> Result<TaskResult, crate::processes::error::ProcessError> {
            *self.captured.lock().expect("mutex sano") = Some(CapturedLaunch {
                program: request.options.program.clone(),
                args: request.options.args.clone(),
                working_dir: request.options.working_dir.clone(),
                env: request.options.env.clone(),
                hide_window: request.options.hide_window,
                timeout: request.timeout,
                inactivity_timeout: request.inactivity_timeout,
            });
            Ok(self.result.clone())
        }
    }

    /// Resultado de tarea guionizado (código de salida + stdout).
    fn strata_task_result(exit_code: Option<u32>, stdout: &str) -> TaskResult {
        TaskResult {
            exit_code,
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: stdout.to_string(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    /// Preparación + archive de fixture con la disposición documentada del
    /// Terminal de Strata (lanzador + runtime incluido + script de entrada).
    fn strata_final_stage_setup(
        tag: &str,
        with_runtime: bool,
    ) -> (
        TempDir,
        std::path::PathBuf,
        std::path::PathBuf,
        std::path::PathBuf,
        std::path::PathBuf,
    ) {
        let dir = TempDir::new(tag);
        let root = dir.path().to_path_buf();
        let staging = root.join(".staging").join("strata-inyectable");
        std::fs::create_dir_all(&staging).expect("crear la preparación");
        let archive_path = staging.join("package.zip");
        let mut entries: Vec<(&str, &[u8])> = vec![
            ("bin/strata.cmd", b"@echo off\r\n".as_slice()),
            ("strata.py", b"# fixture del script de entrada".as_slice()),
        ];
        if with_runtime {
            entries.push((
                "python/python.exe",
                b"runtime incluido (fixture)".as_slice(),
            ));
        }
        build_zip(&archive_path, &entries);
        let payload = staging.join("payload");
        std::fs::create_dir_all(&payload).expect("crear la carga");
        let final_dir = root.join("strata").join("0.2.29");
        (dir, staging, archive_path, payload, final_dir)
    }

    /// Plan de instalación de Strata (release v0.2.29, fuente tipada
    /// Niko1221/Strata) sobre la preparación de fixture.
    fn strata_final_stage_plan(
        staging: &Path,
        archive_path: &Path,
        payload: &Path,
        final_dir: &Path,
        task_runner: Arc<ScriptedTaskRunner>,
        release_tag: &str,
    ) -> InstallPlan {
        InstallPlan {
            engine_id: strata::ENGINE_ID.to_string(),
            version: "0.2.29".to_string(),
            digest: sha256_of(b"fixture"),
            downloaded_bytes: 0,
            now_ms: 1_700_000_000_000,
            release_id: 471,
            release_tag: release_tag.to_string(),
            asset_id: 42,
            asset_name: "strata-control-0.1.78-windows-x86_64.zip".to_string(),
            entrypoint: strata::ENTRYPOINT_WINDOWS.to_string(),
            archive_kind: ArchiveKind::Zip,
            source_owner: "Niko1221".to_string(),
            source_repo: "Strata".to_string(),
            staging: staging.to_path_buf(),
            payload: payload.to_path_buf(),
            archive_path: archive_path.to_path_buf(),
            companions: Vec::new(),
            libraries: Vec::new(),
            checks_card: false,
            replace: false,
            final_dir: final_dir.to_path_buf(),
            progress: None,
            cancel: None,
            fs: Arc::new(RealFinalStageFs),
            retry: FsRetryPolicy::default(),
            task_runner,
        }
    }

    #[test]
    fn la_verificación_de_strata_usa_el_comando_documentado_bajo_supervisor() {
        // Éxito (código 0): la instalación se completa y el lanzamiento
        // registrado es EL documentado (install.ps1): runtime incluido +
        // script de entrada + `update --check --no-engine --feed <carpeta de
        // la release>`, ventana oculta, entorno saneado con el UTF-8 del
        // lanzador y plazos acotados.
        let (_dir, staging, archive_path, payload, final_dir) =
            strata_final_stage_setup("strata-check-ok", true);
        let runner = ScriptedTaskRunner::new(strata_task_result(Some(0), "Signature ok.\r\n"));
        let plan = strata_final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&runner),
            "v0.2.29",
        );
        let report = finalize_install(plan).expect("la verificación pasa: se instala");
        assert_eq!(report.engine_id, "strata");
        assert_eq!(report.version, "0.2.29");
        assert_eq!(report.release_tag, "v0.2.29");
        // La instalación se publicó (recibo dentro).
        assert!(final_dir.is_dir());
        assert!(final_dir.join(super::RECEIPT_FILE_NAME).is_file());
        // El lanzamiento registrado: contrato exacto.
        let launch = runner.launch().expect("el doble registró el lanzamiento");
        assert_eq!(launch.program, payload.join("python").join("python.exe"));
        assert_eq!(
            launch.args,
            vec![
                payload.join("strata.py").to_string_lossy().into_owned(),
                "update".to_string(),
                "--check".to_string(),
                "--no-engine".to_string(),
                "--feed".to_string(),
                "https://github.com/Niko1221/Strata/releases/download/v0.2.29".to_string(),
            ]
        );
        assert_eq!(launch.working_dir.as_deref(), Some(payload.as_path()));
        assert!(launch.hide_window);
        assert_eq!(
            launch.timeout,
            Some(Duration::from_secs(strata::FEED_CHECK_TIMEOUT_SECS))
        );
        assert_eq!(
            launch.inactivity_timeout,
            Some(Duration::from_secs(strata::FEED_CHECK_INACTIVITY_SECS))
        );
        // Entorno saneado: el UTF-8 del lanzador documentado + el
        // aislamiento de la venv... del runtime incluido (PYTHONNOUSERSITE).
        let env = launch.env.expect("entorno saneado");
        assert!(env.contains(&("PYTHONUTF8".to_string(), "1".to_string())));
        assert!(env.contains(&("PYTHONNOUSERSITE".to_string(), "1".to_string())));
    }

    #[test]
    fn un_rechazo_de_la_verificación_detiene_la_instalación() {
        // Contrato de install.ps1: verificación fallida → NO se instala nada
        // (código 5 documentado: firma/integridad/clave no confiable). El
        // mensaje es llano y declara que no se instaló nada; la preparación
        // se retira y el destino final no existe.
        let (_dir, staging, archive_path, payload, final_dir) =
            strata_final_stage_setup("strata-check-rechazado", true);
        let runner = ScriptedTaskRunner::new(strata_task_result(
            Some(5),
            "el canal no pasó la verificación\r\n",
        ));
        let plan = strata_final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&runner),
            "v0.2.29",
        );
        let error = finalize_install(plan).expect_err("la verificación rechaza");
        assert!(matches!(
            error,
            InstallError::StrataFeedCheckFailed { exit_code: 5, .. }
        ));
        assert_eq!(error.code(), "strataFeedCheckFailed");
        let message = error.to_string();
        assert!(message.contains("strata.feed.rejected"), "{message}");
        // Nada publicado y la preparación retirada.
        assert!(!final_dir.exists());
        assert!(!staging.exists());
    }

    #[test]
    fn la_cancelación_de_la_verificación_conserva_su_codigo() {
        // La cancelación de la instalación se recoge también durante la
        // verificación: conserva SU código (`cancelled`), no se confunde con
        // un rechazo del canal.
        let (_dir, staging, archive_path, payload, final_dir) =
            strata_final_stage_setup("strata-check-cancelada", true);
        let mut result = strata_task_result(Some(0), "");
        result.cancelled = true;
        let runner = ScriptedTaskRunner::new(result);
        let plan = strata_final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&runner),
            "v0.2.29",
        );
        let error = finalize_install(plan).expect_err("cancelada");
        assert!(matches!(error, InstallError::Cancelled));
        assert!(!final_dir.exists());
    }

    #[test]
    fn un_paquete_sin_runtime_incluido_no_se_instala_ni_ejecuta_nada() {
        // El Terminal documentado trae su runtime incluido
        // (python/python.exe + strata.py): sin él el paquete no tiene la
        // forma documentada → rechazo ANTES de ejecutar nada.
        let (_dir, staging, archive_path, payload, final_dir) =
            strata_final_stage_setup("strata-sin-runtime", false);
        let runner = ScriptedTaskRunner::new(strata_task_result(Some(0), ""));
        let plan = strata_final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&runner),
            "v0.2.29",
        );
        let error = finalize_install(plan).expect_err("sin runtime no se instala");
        assert!(matches!(error, InstallError::PackageMismatch(_)));
        // NO se ejecutó nada (el doble no registró lanzamiento).
        assert!(runner.launch().is_none());
        assert!(!final_dir.exists());
    }

    #[test]
    fn una_release_con_tag_inválido_no_verifica_ni_instala() {
        // Fail-closed: con un tag no válida no se construye la dirección del
        // canal (no se inventa URL alguna) y la instalación se detiene.
        let (_dir, staging, archive_path, payload, final_dir) =
            strata_final_stage_setup("strata-tag-invalido", true);
        let runner = ScriptedTaskRunner::new(strata_task_result(Some(0), ""));
        let plan = strata_final_stage_plan(
            &staging,
            &archive_path,
            &payload,
            &final_dir,
            Arc::clone(&runner),
            "v0.2/29",
        );
        let error = finalize_install(plan).expect_err("tag inválido");
        assert!(matches!(error, InstallError::Storage(_)));
        assert!(runner.launch().is_none());
        assert!(!final_dir.exists());
    }

    // -----------------------------------------------------------------------
    // Cambiar el motor por el de la tarjeta del equipo (T11)
    // -----------------------------------------------------------------------

    /// Un llama.cpp para NVIDIA ya instalado y el de AMD recién bajado. `says` es lo que
    /// contesta el nuevo cuando se le pregunta qué tarjetas ve.
    fn swap_plan(dir: &TempDir, says: &str) -> (InstallPlan, Arc<ScriptedTaskRunner>) {
        let root = dir.path();
        let final_dir = root.join("llama-cpp").join("1.2.0");
        std::fs::create_dir_all(&final_dir).expect("carpeta");
        std::fs::write(final_dir.join("ggml-cuda.dll"), b"de antes").expect("motor de antes");
        let staging = root.join(".staging").join("cambio");
        std::fs::create_dir_all(&staging).expect("preparación");
        let archive_path = staging.join("package.zip");
        build_zip(
            &archive_path,
            &[
                ("llama-server.exe", b"servidor".as_slice()),
                ("ggml-hip.dll", b"para AMD".as_slice()),
            ],
        );
        let library_path = staging.join("package-1.whl");
        build_zip(
            &library_path,
            &[
                ("_rocm/bin/hipblas.dll", b"biblioteca".as_slice()),
                ("_rocm/bin/MIOpen.dll", b"no hace falta".as_slice()),
            ],
        );
        let library = PinnedLibrary {
            url: "https://stable.repo.amd.com/rocm/x/bibliotecas-10.0.0.whl".to_string(),
            sha256: "0".repeat(64),
            size_bytes: 1,
            architecture: None,
            from: "_rocm".to_string(),
            into: "rocm".to_string(),
            only: vec!["bin/hipblas.dll".to_string()],
        };
        let receipt = ReceiptCompanion {
            asset_id: 0,
            asset_name: library.name().to_string(),
            digest: format!("sha256:{}", library.sha256),
            size_bytes: 1,
        };
        let runner = ScriptedTaskRunner::new(strata_task_result(Some(0), says));
        let plan = InstallPlan {
            engine_id: "llama-cpp".to_string(),
            version: "1.2.0".to_string(),
            asset_name: "llama-b13368-bin-win-rocm-10.0-x64.zip".to_string(),
            entrypoint: "llama-server.exe".to_string(),
            source_owner: "ggml-org".to_string(),
            source_repo: "llama.cpp".to_string(),
            libraries: vec![(library_path, receipt, library)],
            checks_card: true,
            replace: true,
            ..strata_final_stage_plan(
                &staging,
                &archive_path,
                &staging.join("payload"),
                &final_dir,
                Arc::clone(&runner),
                "b13368",
            )
        };
        (plan, runner)
    }

    const SEES_RADEON: &str =
        "Available devices:\n  ROCm0: AMD Radeon RX 6650 XT (8176 MiB, 8034 MiB free)\n";

    #[test]
    fn al_cambiar_de_motor_la_carpeta_es_la_misma_y_el_anterior_se_va() {
        let dir = TempDir::new("cambio");
        let (plan, runner) = swap_plan(&dir, SEES_RADEON);
        let (home, payload) = (plan.final_dir.clone(), plan.payload.clone());
        let report = finalize_install(plan).expect("se cambia");
        // Misma ruta: los perfiles que apuntan ahí siguen valiendo.
        assert_eq!(Path::new(&report.exe_path), home.join("llama-server.exe"));
        assert!(home.join("ggml-hip.dll").is_file());
        assert!(!home.join("ggml-cuda.dll").exists());
        // De las bibliotecas, solo lo que hace falta; y constan en el recibo.
        assert!(home.join("rocm/bin/hipblas.dll").is_file());
        assert!(!home.join("rocm/bin/MIOpen.dll").exists());
        let scan = scan_receipts(dir.path());
        assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
        assert_eq!(scan.receipts.len(), 1);
        assert_eq!(
            scan.receipts[0].companions[0].asset_name,
            "bibliotecas-10.0.0.whl"
        );
        // No queda nada del anterior ni de la preparación.
        let trash = std::fs::read_dir(dir.path().join(TRASH_DIR_NAME)).expect("papelera");
        assert_eq!(trash.count(), 0);
        assert!(!dir.path().join(".staging/cambio").exists());
        // Se le preguntó al motor nuevo, con las bibliotecas a mano.
        let asked = runner.launch().expect("se le pregunta");
        assert_eq!(asked.program, payload.join("llama-server.exe"));
        assert_eq!(asked.args, ["--list-devices"]);
        let env = asked.env.expect("entorno");
        let (_, path) = env
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
            .expect("PATH");
        assert!(Path::new(path.split(';').next().unwrap()).ends_with("rocm/bin"));
    }

    /// Sin ellas no arrancaría, y se diría que no ve la tarjeta (T16).
    #[test]
    #[cfg(windows)]
    fn antes_de_preguntarle_se_le_dejan_las_bibliotecas_de_visual_cpp() {
        let _bench = crate::engines::vc_runtime::tests::Bench::new(None);
        let dir = TempDir::new("cambio-bibliotecas");
        let (plan, _) = swap_plan(&dir, SEES_RADEON);
        let home = plan.final_dir.clone();
        finalize_install(plan).expect("se cambia");
        assert!(home.join("vcruntime140_1.dll").is_file());
    }

    #[test]
    fn si_el_motor_nuevo_no_ve_la_tarjeta_se_queda_el_que_habia() {
        for says in [
            "Available devices:\n  (none)\n",
            "Available devices:\n  ROCm0: AMD Radeon RX 6650 XT (0 MiB, 0 MiB free)\n",
            "",
        ] {
            let dir = TempDir::new("cambio-sin-tarjeta");
            let (plan, _) = swap_plan(&dir, says);
            let home = plan.final_dir.clone();
            let error = finalize_install(plan).expect_err("no se cambia");
            assert_eq!(error.code(), "cardNotSeen");
            assert_eq!(
                std::fs::read(home.join("ggml-cuda.dll")).unwrap(),
                b"de antes"
            );
            assert!(!home.join("ggml-hip.dll").exists());
            assert!(!dir.path().join(".staging/cambio").exists());
        }
    }

    #[test]
    fn si_el_cambio_falla_a_medias_vuelve_el_que_habia() {
        /// No deja poner nada nuevo en su sitio, pero sí devolver lo que había.
        struct NoNewEngine;
        impl FinalStageFs for NoNewEngine {
            fn metadata(&self, path: &Path) -> std::io::Result<std::fs::Metadata> {
                std::fs::metadata(path)
            }
            fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
                if from.ends_with("payload") {
                    return Err(std::io::ErrorKind::InvalidInput.into());
                }
                std::fs::rename(from, to)
            }
        }
        let dir = TempDir::new("cambio-a-medias");
        let (plan, _) = swap_plan(&dir, SEES_RADEON);
        let home = plan.final_dir.clone();
        let plan = InstallPlan {
            fs: Arc::new(NoNewEngine),
            ..plan
        };
        finalize_install(plan).expect_err("no se puede");
        assert_eq!(
            std::fs::read(home.join("ggml-cuda.dll")).unwrap(),
            b"de antes"
        );
    }

    #[test]
    fn sin_pedirlo_lo_instalado_no_se_cambia() {
        let dir = TempDir::new("cambio-sin-pedir");
        let (plan, _) = swap_plan(&dir, SEES_RADEON);
        let home = plan.final_dir.clone();
        let plan = InstallPlan {
            replace: false,
            ..plan
        };
        let error = finalize_install(plan).expect_err("ya hay uno");
        assert_eq!(error.code(), "alreadyInstalled");
        assert_eq!(
            std::fs::read(home.join("ggml-cuda.dll")).unwrap(),
            b"de antes"
        );
    }

    #[test]
    fn a_cada_radeon_se_le_bajan_sus_bibliotecas_y_no_las_de_otra() {
        let manifest = super::super::manifest::load_builtin("llama-cpp")
            .expect("carga")
            .expect("tiene manifiesto");
        let package = manifest
            .packages
            .iter()
            .find(|package| !package.libraries.is_empty())
            .expect("el de AMD");
        let names = |architectures: &[&str]| -> Vec<String> {
            let architectures: Vec<String> =
                architectures.iter().map(|name| name.to_string()).collect();
            let found = package.libraries_for(&architectures);
            found
                .iter()
                .map(|library| library.name().to_string())
                .collect()
        };
        let common = "rocm_sdk_libraries-10.0.0-py3-none-win_amd64.whl";
        assert_eq!(
            names(&["gfx1032"]),
            [
                common,
                "rocm_sdk_device_gfx1032-10.0.0-py3-none-win_amd64.whl"
            ]
        );
        // Con dos tarjetas distintas, las de las dos.
        assert_eq!(names(&["gfx1201", "gfx1032"]).len(), 3);
        // Y el resto de paquetes no lleva ninguna.
        assert_eq!(
            manifest
                .packages
                .iter()
                .filter(|p| !p.libraries.is_empty())
                .count(),
            1
        );
    }
}
