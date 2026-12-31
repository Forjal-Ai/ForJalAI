//! Descubrimiento de instalaciones locales de motores (T1.2).
//!
//! Búsqueda de **solo lectura** de ejecutables de motores ya instalados en la
//! máquina, sobre el contrato [`EngineInstallation`] de T1.1 (registro de
//! motores): no existe un gestor paralelo. Las fuentes que se consultan son:
//!
//! - **Instalaciones creadas por la app** (T1.5A,
//!   [`super::install`]): los recibos de `<carpeta de datos local>/engines/`
//!   se reportan con la versión verificada en la instalación (paquete con
//!   digest sha256 verificado por el instalador: base REAL,
//!   [`VersionBasis::Known`]) y con el identificador del recibo (el que
//!   consume la desinstalación). Se reportan PRIMERO: la deduplicación por
//!   identidad de ruta conserva la primera aparición.
//! - **Perfiles guardados** ([`super::store::ProfileStore`]): las rutas de
//!   ejecutable que el propio usuario configuró. Se reportan tal cual —también
//!   si ya no existen (la disponibilidad se declara, no se oculta)—. Las rutas
//!   fuera del ámbito autorizado (red, unidad remota o enlaces que permitirían
//!   salir de él) NO se consultan: se declaran como no comprobadas.
//! - **Directorios conocidos de instalación**: lista acotada derivada del
//!   entorno (`LOCALAPPDATA`, `PROGRAMFILES`, `PROGRAMFILES(X86)`). Ninguna
//!   ruta concreta del equipo (p. ej. `C:\IA-Local\Engines`) es requisito
//!   universal: lo que no esté en estas fuentes se encuentra aportando la
//!   carpeta en el diálogo seguro.
//! - **PATH del sistema**: solo el directorio inmediato de cada entrada
//!   (nunca se desciende dentro del PATH). La comprobación es directa sobre
//!   los nombres de ejecutables conocidos: nunca se enumera el directorio
//!   (evita recorrer carpetas con miles de archivos ajenos, p. ej. System32).
//! - **Directorios personalizados** elegidos por el usuario mediante el
//!   diálogo seguro existente (`tauri-plugin-dialog`, permiso
//!   `dialog:allow-open`): la interfaz recibe la ruta elegida y el backend la
//!   valida (absoluta, no de red, acotada) antes de escanearla.
//!
//! # Qué afirma y qué no
//!
//! - Localizar un archivo llamado `basalt.exe` NO demuestra su identidad,
//!   autenticidad ni compatibilidad: la instalación se reporta con
//!   [`EngineInstallation::verification`] (estado del archivo) y
//!   `compatibility` [`CapabilitySupport::Unknown`] (verificarla exigiría
//!   ejecutar el motor, prohibido en esta fase).
//! - **Nunca se ejecuta ningún binario**: la verificación es de metadatos
//!   ([`EngineInstallation::verify`]) y el listado acotado de directorios.
//! - La versión de una instalación localizada por barrido solo puede ser
//!   **candidata inferida** del nombre de un directorio
//!   (`VersionBasis::Inferred`); nunca se considera prueba definitiva. Sin
//!   candidato, `VersionBasis::Unknown`. La excepción son las instalaciones
//!   creadas por la app (T1.5A): su recibo registra la versión de un paquete
//!   con digest sha256 VERIFICADO por el instalador (verificación real de los
//!   bytes descargados), por lo que se reportan con `VersionBasis::Known`.
//! - Solo se escanean motores [`super::registry::EngineIntegration::Functional`]
//!   del registro ([`EngineRegistry`]): los planificados no están disponibles
//!   para ejecutar ni instalar y no se anuncian.
//! - Los procesos detectados NO se inician, detienen ni adoptan: el ciclo de
//!   vida es exclusivo del supervisor (capa `processes`).
//!
//! # Identidad y deduplicación
//!
//! La identidad de una ruta es la de Windows y es estable entre búsquedas: si
//! la ruta existe, la identidad es la ruta canónica (resuelta con
//! `canonicalize`, que atraviesa enlaces) sin el prefijo de dispositivo de
//! Windows; si no existe, una forma léxica equivalente (separadores
//! unificados, minúsculas, componentes `.`/`..` resueltos, sin puntos ni
//! espacios finales). Las dos formas coinciden para la misma ubicación, de
//! modo que un ejecutable que desaparece y vuelve a estar disponible conserva
//! su identificador. Dos rutas equivalentes producen UNA instalación (gana la
//! primera en orden de procedencia: instalaciones de la app, perfiles,
//! directorios del usuario, conocidos, PATH). El identificador de una
//! instalación localizada por barrido se deriva de esa identidad
//! (`det-<motor>-<hash FNV-1a 64>`); las instalaciones creadas por la app
//! conservan el identificador de su recibo (`app-<motor>-<hash>`).
//!
//! # Ámbito autorizado
//!
//! El descubrimiento NO consulta recursos remotos ni atraviesa enlaces que
//! permitan salir del ámbito local autorizado. La política vive en el módulo
//! compartido [`super::scope`] (extraído aquí en T1.4C para que la
//! comprobación de dependencias la reutilice sin duplicarla) y se aplica, con
//! el mismo criterio, a las raíces de escaneo, sus componentes y las rutas de
//! perfil (que se declaran no comprobadas sin consultarlas):
//!
//! - Rutas relativas: fuera de alcance (no hay ámbito local demostrable).
//! - Rutas UNC (recursos de red): fuera de alcance; no se accede a ellas.
//! - Unidades remotas (`GetDriveTypeW` = `DRIVE_REMOTE`) y de tipo no
//!   demostrablemente local: fuera de alcance; la consulta del tipo de unidad
//!   es local (no hay E/S de red).
//! - Puntos de reanálisis (junctions, enlaces simbólicos y cualquier otro
//!   tipo de reparse point) en cualquier componente: nunca se desciende a
//!   través de ellos y una ruta que los atraviesa se declara fuera del
//!   ámbito sin comprobarse. Los componentes se recorren **de la raíz hacia
//!   el destino**: consultar un descendiente primero haría que Windows
//!   atravesara la junction intermedia antes de detectarla; al detectar un
//!   enlace (o un ancestro no comprobable de forma segura) toda consulta
//!   posterior se detiene.
//! - Ejecutables candidatos que son puntos de reanálisis (no solo enlaces
//!   simbólicos): se omiten y se declaran.
//!
//! **Límite de concurrencia del sistema de archivos (declarado)**: la
//! comprobación previa NO constituye una garantía atómica frente a
//! sustituciones simultáneas de rutas. Entre la comprobación y la consulta
//! posterior, un proceso externo podría sustituir un componente de la ruta
//! (aparecer o desaparecer una junction). El descubrimiento declara lo que
//! observó en el momento de la comprobación; no impide que una sustitución
//! concurrente cambie lo que las consultas posteriores ven.
//!
//! # Límites (acotamiento deliberado)
//!
//! Profundidad, número de directorios visitados, entradas leídas por raíz,
//! entradas del PATH, directorios del usuario y candidatos totales están
//! acotados por las constantes de este módulo. Superar un límite de raíz se
//! declara como aviso (`scanLimitReached`).
//!
//! # Aviso sobre colisiones de identificador
//!
//! El identificador deriva de un hash FNV-1a de 64 bits sobre la identidad de
//! la ruta. En el espacio acotado de este descubrimiento (≤
//! [`MAX_INSTALLATIONS`] candidatos) la colisión es despreciable; no se
//! implementa resolución de colisiones porque no existe una segunda fuente
//! real que la produzca (evitar sobreingeniería). Si algún día el espacio de
//! búsquedas crece, la política se revisará aquí.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::State;

use super::registry::{
    CapabilitySupport, DiscoverySource, EngineId, EngineInstallation, EngineRegistry, Platform,
    VersionBasis,
};
// Política de ámbito compartido (extraída de este módulo en T1.4C para que la
// comprobación de dependencias aplique la MISMA política sin duplicarla).
use super::scope::{is_reparse_point, is_unc, scope_block};
use super::store::ProfileStore;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Límites de búsqueda (constantes documentadas y aplicadas)
// ---------------------------------------------------------------------------

/// Niveles de directorios bajo una raíz que se examinan (la raíz es nivel 0;
/// un ejecutable dentro de un directorio de nivel ≤ esto se localiza).
const MAX_SCAN_DEPTH: usize = 3;
/// Directorios visitados por raíz (la raíz cuenta como una visita).
const MAX_DIRS_PER_ROOT: usize = 256;
/// Entradas leídas por raíz (corte determinista tras ordenar por nombre).
const MAX_ENTRIES_PER_ROOT: usize = 1024;
/// Entradas del PATH procesadas por búsqueda.
const MAX_PATH_DIRECTORIES: usize = 128;
/// Directorios personalizados aceptados por búsqueda.
const MAX_USER_DIRECTORIES: usize = 16;
/// Candidatos totales por búsqueda (al superarse el informe se marca
/// `truncated`).
const MAX_INSTALLATIONS: usize = 64;
/// Nombres de directorios ancestros consultados para una versión candidata.
const MAX_VERSION_ANCESTORS: usize = 6;

// ---------------------------------------------------------------------------
// Tipos del informe
// ---------------------------------------------------------------------------

/// Aviso parcial del descubrimiento: un problema acotado que NO descarta los
/// candidatos encontrados. Viaja dentro del informe (el comando nunca falla
/// por problemas parciales).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryWarning {
    /// Fuente a la que pertenece el problema.
    pub source: DiscoverySource,
    /// Directorio o ruta donde ocurrió, cuando es atribuible.
    pub path: Option<String>,
    /// Código estable para que la interfaz diferencie el problema
    /// (`profileStoreUnavailable`, `exeNameNotRecognized`,
    /// `invalidUserDirectory`, `tooManyUserDirectories`,
    /// `networkDirectorySkipped`, `outsideScope`, `fileCheckFailed`,
    /// `directoryUnreadable`, `scanLimitReached`, `pathLimitReached`,
    /// `receiptUnreadable`, `receiptInvalid`, `receiptLimitReached`,
    /// `engineNotRegistered`).
    pub code: String,
    /// Mensaje legible en español.
    pub message: UiText,
}

/// Informe completo del descubrimiento: candidatos + avisos parciales.
/// `truncated` declara que se alcanzó el límite de candidatos.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryReport {
    /// Instalaciones detectadas (contrato [`EngineInstallation`]).
    pub installations: Vec<EngineInstallation>,
    /// Avisos parciales (no descartan candidatos).
    pub warnings: Vec<DiscoveryWarning>,
    /// Momento del cierre del escaneo (epoch en milisegundos).
    pub scanned_at_ms: u64,
    /// `true` si se alcanzó [`MAX_INSTALLATIONS`]: el listado puede estar
    /// incompleto (se declara, nunca se oculta).
    pub truncated: bool,
}

/// Entradas del escaneo, aportadas por el llamador (el comando IPC las
/// ensambla desde el almacén de perfiles y el entorno; las pruebas las
/// construyen directamente y no dependen del equipo).
#[derive(Debug, Clone, Default)]
pub struct ScanInputs {
    /// Rutas de ejecutable de los perfiles guardados.
    pub profile_exe_paths: Vec<PathBuf>,
    /// Raíces de directorios conocidos de instalación.
    pub known_directories: Vec<PathBuf>,
    /// Directorios del PATH del sistema.
    pub path_directories: Vec<PathBuf>,
    /// Directorios personalizados elegidos por el usuario.
    pub user_directories: Vec<PathBuf>,
    /// Raíz de las instalaciones creadas por la app
    /// (`<carpeta de datos local>/engines`, T1.5A): sus recibos se reportan
    /// como instalaciones hechas por la app (versión con base real,
    /// identificador del recibo). `None` = sin carpeta de datos local: no hay
    /// instalaciones de la app que reportar.
    pub app_installation_root: Option<PathBuf>,
}

/// Candidato bruto antes de deduplicar: motor, ruta tal cual se localizó y
/// procedencia.
struct Candidate {
    engine_id: EngineId,
    exe_path: PathBuf,
    source: DiscoverySource,
    /// Versión con base REAL declarada por quien registró la instalación
    /// (la instalación de la app: su recibo aporta la versión de un paquete
    /// con digest verificado); `None` = sin versión declarada (se intentará
    /// la inferencia del nombre de directorios ancestros después).
    known_version: Option<String>,
    /// Identificador estable asignado por quien registró la instalación
    /// (la instalación de la app: el del recibo, que es la que consume la
    /// desinstalación); `None` = se deriva de la identidad de ruta (`det-…`).
    registered_id: Option<String>,
}

// ---------------------------------------------------------------------------
// Núcleo del escaneo
// ---------------------------------------------------------------------------

/// Ejecuta el descubrimiento completo (síncrono y acotado; el comando IPC lo
/// lanza fuera del hilo principal).
pub fn scan(inputs: &ScanInputs) -> DiscoveryReport {
    let scanned_at_ms = now_ms();
    let registry = EngineRegistry::builtin();
    // Solo motores funcionales: los planificados no se anuncian como
    // instalables. El nombre del ejecutable se deriva del identificador del
    // motor (`<id>.exe`), convención del ejecutable integrado de Basalt.
    // Un motor sin fuente de catálogo no se instala desde ForJalAI: se usa
    // eligiendo su ejecutable en el perfil.
    let mut targets: Vec<(String, EngineId)> = registry
        .functional()
        .filter(|definition| definition.source.is_some())
        .map(|definition| {
            (
                format!("{}.exe", definition.id.as_str()),
                definition.id.clone(),
            )
        })
        .collect();
    // T1.7A: lanzadores con OTRA extensión que `.exe` declarados por los
    // manifiestos de los motores funcionales (Strata: `bin/strata.cmd` — el
    // Terminal de Windows se lanza con un lote; la aplicación oficial sí
    // cubre la convención `<id>.exe` sin mayúsculas/minúsculas). Solo
    // paquetes de la plataforma actual; fail-closed: un motor sin manifiesto
    // válido no aporta nombres.
    for (engine_id_str, names) in super::dependencies::functional_launcher_names(&registry) {
        let engine_id = EngineId::parse(&engine_id_str).expect("identificador del registro");
        for name in names {
            if !targets
                .iter()
                .any(|(existing, _)| existing.eq_ignore_ascii_case(&name))
            {
                targets.push((name, engine_id.clone()));
            }
        }
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut warnings: Vec<DiscoveryWarning> = Vec::new();

    // 1. Instalaciones creadas por la app (T1.5A): los recibos de
    //    `<raíz>/<motor>/<versión>` se reportan PRIMERO (la deduplicación por
    //    identidad de ruta conserva la primera aparición: una instalación de
    //    la app nunca pierde ante un perfil o un barrido que apunten al mismo
    //    ejecutable). La versión tiene base REAL (el recibo registra la
    //    versión de un paquete con digest sha256 verificado por el
    //    instalador) y el identificador es el del recibo (el que consume la
    //    desinstalación). Los problemas del escaneo de recibos viajan como
    //    avisos parciales (nunca descartan candidatos).
    if let Some(root) = &inputs.app_installation_root {
        let receipt_scan = super::install::scan_receipts(root);
        for warning in receipt_scan.warnings {
            warnings.push(DiscoveryWarning {
                source: DiscoverySource::AppInstallation,
                path: warning.path,
                code: warning.code,
                message: warning.message,
            });
        }
        for receipt in receipt_scan.receipts {
            // Motor conocido Y funcional del registro: un recibo de un motor
            // que el registro no anuncia como instalable no se reporta (se
            // declara: nunca se anuncia en silencio).
            let engine_id = match EngineId::parse(&receipt.engine_id) {
                Ok(engine_id) => engine_id,
                Err(_) => {
                    warnings.push(DiscoveryWarning {
                        source: DiscoverySource::AppInstallation,
                        path: Some(receipt.install_dir.clone()),
                        code: "engineNotRegistered".to_string(),
                        message: UiText::new("discovery.warning.receiptInvalidEngine")
                            .text("path", receipt.install_dir.to_string()),
                    });
                    continue;
                }
            };
            if !registry
                .get(&engine_id)
                .is_some_and(|definition| definition.is_functional())
            {
                warnings.push(DiscoveryWarning {
                    source: DiscoverySource::AppInstallation,
                    path: Some(receipt.install_dir.clone()),
                    code: "engineNotRegistered".to_string(),
                    message: UiText::new("discovery.warning.receiptNotInstallable")
                        .text("path", receipt.install_dir.to_string()),
                });
                continue;
            }
            // El entrypoint del recibo ya se validó como ruta relativa
            // segura al escanearlo (fail-closed); la ruta se comprueba además
            // contra el ámbito autorizado (defensa en profundidad).
            let Some(exe_path) = receipt.exe_path() else {
                continue;
            };
            if let Some(block) = scope_block(&exe_path, true) {
                warnings.push(DiscoveryWarning {
                    source: DiscoverySource::AppInstallation,
                    path: Some(exe_path.to_string_lossy().into_owned()),
                    code: "outsideScope".to_string(),
                    message: UiText::new("discovery.warning.installationOutsideScope")
                        .text("path", exe_path.to_string_lossy().to_string())
                        .ui("reason", block.ui_reason()),
                });
                continue;
            }
            candidates.push(Candidate {
                engine_id,
                exe_path,
                source: DiscoverySource::AppInstallation,
                known_version: Some(receipt.version.clone()),
                registered_id: Some(receipt.installation_id.clone()),
            });
        }
    }

    // 2. Perfiles guardados: rutas del propio usuario, reportadas tal cual
    //    (aunque el ejecutable ya no exista). La identidad del motor se
    //    atribuye por el nombre del archivo; si no casa con ningún motor
    //    funcional se declara y se omite (no se inventa identidad). Las rutas
    //    fuera del ámbito autorizado NO se consultan (ni red, ni unidad
    //    remota, ni enlaces que permitirían salir): se declaran como no
    //    comprobadas.
    for exe_path in &inputs.profile_exe_paths {
        if exe_path.as_os_str().is_empty() {
            continue;
        }
        if let Some(block) = scope_block(exe_path, true) {
            warnings.push(DiscoveryWarning {
                source: DiscoverySource::Profile,
                path: Some(exe_path.to_string_lossy().into_owned()),
                code: "outsideScope".to_string(),
                message: UiText::new("discovery.warning.profileOutsideScope")
                    .text("path", exe_path.to_string_lossy().to_string())
                    .ui("reason", block.ui_reason()),
            });
            continue;
        }
        let engine = exe_path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| {
                targets
                    .iter()
                    .find(|(exe_name, _)| name.eq_ignore_ascii_case(exe_name))
                    .map(|(_, engine_id)| engine_id.clone())
            });
        match engine {
            Some(engine_id) => candidates.push(Candidate {
                engine_id,
                exe_path: exe_path.clone(),
                source: DiscoverySource::Profile,
                known_version: None,
                registered_id: None,
            }),
            None => warnings.push(DiscoveryWarning {
                source: DiscoverySource::Profile,
                path: Some(exe_path.to_string_lossy().into_owned()),
                code: "exeNameNotRecognized".to_string(),
                message: UiText::new("discovery.warning.profileNotAnEngine")
                    .text("path", exe_path.to_string_lossy().to_string()),
            }),
        }
    }

    // 3. Raíces de directorio, en orden de procedencia (la deduplicación
    //    conserva la primera aparición: instalaciones de la app > perfiles >
    //    usuario > conocidos > PATH).
    //    El PATH solo aporta el directorio inmediato de cada entrada y se
    //    comprueba de forma directa sobre los nombres de ejecutables
    //    conocidos (nunca se enumera el directorio); el resto de raíces se
    //    examina con la profundidad acotada del módulo. Toda raíz se comprueba
    //    contra el ámbito autorizado antes de escanearla.
    let roots: Vec<(&Path, DiscoverySource, bool)> = inputs
        .user_directories
        .iter()
        .map(|dir| (dir.as_path(), DiscoverySource::UserDirectory, false))
        .chain(
            inputs
                .known_directories
                .iter()
                .map(|dir| (dir.as_path(), DiscoverySource::KnownDirectory, false)),
        )
        .chain(
            inputs
                .path_directories
                .iter()
                .map(|dir| (dir.as_path(), DiscoverySource::SystemPath, true)),
        )
        .collect();
    for (root, source, direct_names) in roots {
        if let Some(block) = scope_block(root, true) {
            warnings.push(DiscoveryWarning {
                source,
                path: Some(root.to_string_lossy().into_owned()),
                code: "outsideScope".to_string(),
                message: UiText::new("discovery.warning.folderOutsideScope")
                    .text("path", root.to_string_lossy().to_string())
                    .ui("reason", block.ui_reason()),
            });
            continue;
        }
        if direct_names {
            scan_path_root(root, source, &targets, &mut candidates, &mut warnings);
        } else {
            scan_root(
                root,
                source,
                MAX_SCAN_DEPTH,
                &targets,
                &mut candidates,
                &mut warnings,
            );
        }
    }

    // 4. Deduplicación por identidad de ruta de Windows + límite de candidatos.
    let mut installations: Vec<EngineInstallation> = Vec::new();
    let mut seen_identities: HashSet<String> = HashSet::new();
    let mut truncated = false;
    for candidate in candidates {
        if installations.len() >= MAX_INSTALLATIONS {
            truncated = true;
            break;
        }
        let identity = identity_key(&candidate.exe_path);
        if !seen_identities.insert(identity.clone()) {
            // Ruta equivalente ya reportada: gana la primera procedencia.
            continue;
        }
        // Identificador: el asignado por quien registró la instalación (la
        // instalación de la app: el del recibo, que es la que consume la
        // desinstalación) o, si no lo hay, el derivado de la identidad de
        // ruta (`det-…`).
        let id = candidate
            .registered_id
            .clone()
            .unwrap_or_else(|| installation_id(&candidate.engine_id, &identity));
        let mut installation = EngineInstallation::new(
            &id,
            candidate.engine_id,
            candidate.exe_path.clone(),
            candidate.source,
        )
        // Ambos identificadores cumplen la política: el derivado
        // (prefijo + identificador de motor validado + hash hexadecimal) y
        // el del recibo (validado fail-closed al escanearlo).
        .expect("el identificador de la instalación cumple la política");
        // Verificación de solo lectura del archivo (nunca se ejecuta nada).
        installation.verification = installation.verify();
        // La instalación reside en la máquina local, que ejecuta esta
        // aplicación Windows: la plataforma es la de esta máquina.
        installation.platform = Some(Platform::Windows);
        // Compatibilidad: verificarla exigiría ejecutar el motor (prohibido
        // en el descubrimiento): se declara desconocida, nunca afirmada.
        installation.compatibility = CapabilitySupport::Unknown;
        // Versión: la declarada por quien registró la instalación (la
        // instalación de la app: el recibo registra la versión de un paquete
        // con digest sha256 verificado por el instalador —verificación real,
        // base Known—) tiene prioridad. Sin ella, candidato inferido del
        // nombre de un directorio ancestor: nunca prueba definitiva.
        match candidate.known_version {
            Some(version) => {
                installation.version = Some(version);
                installation.version_basis = VersionBasis::Known;
            }
            None => {
                if let Some(version) = version_candidate(&installation.exe_path) {
                    installation.version = Some(version);
                    installation.version_basis = VersionBasis::Inferred;
                }
            }
        }
        installations.push(installation);
    }

    DiscoveryReport {
        installations,
        warnings,
        scanned_at_ms,
        truncated,
    }
}

/// Escanea una raíz con los límites del módulo. `max_depth` acota los niveles
/// de subdirectorios que se examinan (0 = solo la raíz). Nunca panics: los
/// problemas del sistema de archivos se declaran como avisos parciales.
fn scan_root(
    root: &Path,
    source: DiscoverySource,
    max_depth: usize,
    targets: &[(String, EngineId)],
    candidates: &mut Vec<Candidate>,
    warnings: &mut Vec<DiscoveryWarning>,
) {
    // Recursos de red fuera de alcance: nunca se escanean (evitar escaneos
    // indiscriminados de discos y recursos de red).
    if is_unc(root) {
        return;
    }
    let mut visited_directories = 0usize;
    let mut entries_read = 0usize;
    let mut limit_hit = false;
    // Pila de (directorio, profundidad). Las entradas se ordenan por nombre
    // antes de apilarse: el corte por límite es determinista.
    let mut pending: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((directory, depth)) = pending.pop() {
        if visited_directories >= MAX_DIRS_PER_ROOT {
            limit_hit = true;
            break;
        }
        visited_directories += 1;
        let read_dir = match std::fs::read_dir(&directory) {
            Ok(read_dir) => read_dir,
            // Un directorio que no existe no es un error (sencillamente no
            // está); cualquier otro fallo se declara como aviso parcial.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                warnings.push(DiscoveryWarning {
                    source,
                    path: Some(directory.to_string_lossy().into_owned()),
                    code: "directoryUnreadable".to_string(),
                    message: UiText::new("discovery.warning.directoryNotRead")
                        .text("path", directory.to_string_lossy().to_string())
                        .text("error", error.to_string()),
                });
                continue;
            }
        };
        let mut entries: Vec<std::fs::DirEntry> = Vec::new();
        for entry in read_dir {
            if entries_read >= MAX_ENTRIES_PER_ROOT {
                limit_hit = true;
                break;
            }
            entries_read += 1;
            if let Ok(entry) = entry {
                entries.push(entry);
            }
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some((_, engine_id)) = targets
                .iter()
                .find(|(exe_name, _)| name.eq_ignore_ascii_case(exe_name))
            {
                // Un ejecutable candidato que sea un punto de reanálisis
                // (enlace simbólico, junction o cualquier otro reparse point)
                // apuntaría fuera del ámbito recorrido: se comprueban TODOS
                // los puntos de reanálisis, no solo los enlaces simbólicos.
                // Se omite y se declara.
                if std::fs::symlink_metadata(entry.path())
                    .is_ok_and(|metadata| is_reparse_point(&metadata))
                {
                    warnings.push(DiscoveryWarning {
                        source,
                        path: Some(entry.path().to_string_lossy().into_owned()),
                        code: "outsideScope".to_string(),
                        message: UiText::new("discovery.warning.executableLink")
                            .text("path", entry.path().to_string_lossy().to_string()),
                    });
                    continue;
                }
                // Candidato ejecutable: solo cuenta un archivo real (un
                // directorio con nombre de ejecutable no lo es).
                if std::fs::metadata(entry.path()).is_ok_and(|metadata| metadata.is_file()) {
                    candidates.push(Candidate {
                        engine_id: engine_id.clone(),
                        exe_path: entry.path(),
                        source,
                        known_version: None,
                        registered_id: None,
                    });
                }
                continue;
            }
            // Descender en subdirectorios, SALVO a través de puntos de
            // reanálisis (reparse points: junctions y enlaces simbólicos):
            // pueden cerrar ciclos o salir del alcance.
            if depth < max_depth {
                if let Ok(metadata) = std::fs::symlink_metadata(entry.path()) {
                    if metadata.is_dir() && !is_reparse_point(&metadata) {
                        pending.push((entry.path(), depth + 1));
                    }
                }
            }
        }
        if limit_hit {
            break;
        }
    }
    if limit_hit {
        warnings.push(DiscoveryWarning {
            source,
            path: Some(root.to_string_lossy().into_owned()),
            code: "scanLimitReached".to_string(),
            message: UiText::new("discovery.warning.scanLimit")
                .text("path", root.to_string_lossy().to_string()),
        });
    }
}

/// Escanea una entrada del PATH de forma directa: se comprueban los nombres de
/// los ejecutables conocidos (`<id>.exe`) sin enumerar el directorio. Evita
/// recorridos innecesarios en carpetas del sistema con miles de archivos
/// ajenos (p. ej. System32): solo se hace `metadata` de los nombres buscados.
fn scan_path_root(
    root: &Path,
    source: DiscoverySource,
    targets: &[(String, EngineId)],
    candidates: &mut Vec<Candidate>,
    warnings: &mut Vec<DiscoveryWarning>,
) {
    for (exe_name, engine_id) in targets {
        let candidate_path = root.join(exe_name);
        match std::fs::symlink_metadata(&candidate_path) {
            // Archivo real (no punto de reanálisis): candidato. El nombre se
            // comprueba tal cual: el sistema resuelve el casing en Windows.
            Ok(metadata) if metadata.is_file() && !is_reparse_point(&metadata) => {
                candidates.push(Candidate {
                    engine_id: engine_id.clone(),
                    exe_path: candidate_path,
                    source,
                    known_version: None,
                    registered_id: None,
                });
            }
            // Punto de reanálisis o tipo inesperado con nombre de ejecutable:
            // fuera del ámbito; se declara.
            Ok(_) => warnings.push(DiscoveryWarning {
                source,
                path: Some(candidate_path.to_string_lossy().into_owned()),
                code: "outsideScope".to_string(),
                message: UiText::new("discovery.warning.notSimpleFile")
                    .text("path", candidate_path.to_string_lossy().to_string()),
            }),
            // No existe: sin candidato (el silencioso es el caso normal).
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            // Cualquier otro fallo de comprobación se declara: no se oculta.
            Err(error) => warnings.push(DiscoveryWarning {
                source,
                path: Some(candidate_path.to_string_lossy().into_owned()),
                code: "fileCheckFailed".to_string(),
                message: UiText::new("discovery.warning.fileNotChecked")
                    .text("path", candidate_path.to_string_lossy().to_string())
                    .text("error", error.to_string()),
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Identidad de rutas, identificadores y versiones
// ---------------------------------------------------------------------------

/// Identidad de una ruta para deduplicar (Windows), estable entre búsquedas:
/// la ruta canónica si existe (atraviesa enlaces y junctions) o una forma
/// léxica equivalente si no. Ambas formas se normalizan a la misma
/// representación (sin prefijo de dispositivo de Windows, en minúsculas), de
/// modo que una ubicación que desaparece y vuelve a estar disponible conserva
/// su identidad y su identificador.
///
/// `pub(crate)` (T1.5A): el instalador la reutiliza para derivar la identidad
/// de una instalación hecha por la app con la MISMA semántica que el
/// descubrimiento (una sola fuente de verdad de identidad de ruta).
pub(crate) fn identity_key(path: &Path) -> String {
    match std::fs::canonicalize(path) {
        Ok(canonical) => normalize_identity(&canonical.to_string_lossy()),
        Err(_) => lexical_identity(path),
    }
}

/// Normaliza una representación de ruta a la forma común de identidad: se
/// elimina el prefijo de dispositivo de Windows (`\\?\`, `\\.\` y el marcador
/// UNC `\\?\UNC\`) y se aplica en minúsculas (Windows no distingue
/// mayúsculas). Así la forma canónica de una ruta existente coincide con la
/// forma léxica de la misma ruta cuando no existe.
fn normalize_identity(text: &str) -> String {
    let stripped = if let Some(rest) = text.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{rest}")
    } else if let Some(rest) = text.strip_prefix("\\\\?\\") {
        rest.to_string()
    } else if let Some(rest) = text.strip_prefix("\\\\.\\") {
        rest.to_string()
    } else {
        text.to_string()
    };
    stripped.to_lowercase()
}

/// Aproximación léxica de la identidad de una ruta que no puede
/// canonicilizarse: separadores unificados, componentes `.` omitidas y `..`
/// resueltas, minúsculas y sin puntos ni espacios finales por componente
/// (Windows los descarta). El marcador de ruta UNC se conserva. Equivale a la
/// forma normalizada de la ruta canónica de la misma ubicación.
fn lexical_identity(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let is_unc = text.starts_with("\\\\");
    let mut components: Vec<String> = Vec::new();
    for part in text.split('\\') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            components.pop();
            continue;
        }
        components.push(part.trim_end_matches(['.', ' ']).to_lowercase());
    }
    let joined = components.join("\\");
    if is_unc {
        // El marcador UNC de dos barras se conserva (forma normalizada de
        // `\\?\UNC\...`).
        format!("\\\\{joined}")
    } else {
        joined
    }
}

/// Identificador estable de una instalación detectada: deriva de la identidad
/// de la ruta (no de la ubicación literal), de modo que una ubicación que no
/// cambia conserva su identificador entre búsquedas. Hash FNV-1a de 64 bits
/// (algoritmo estable y sin dependencias; ver el límite de colisiones del
/// cabecero del módulo).
fn installation_id(engine_id: &EngineId, identity: &str) -> String {
    format!(
        "det-{}-{:016x}",
        engine_id.as_str(),
        fnv1a64(identity.as_bytes())
    )
}

/// Hash FNV-1a de 64 bits sobre los bytes dados.
///
/// `pub(crate)` (T1.5A): el instalador deriva con él el identificador de una
/// instalación hecha por la app (misma función que la identidad de ruta del
/// descubrimiento: una sola fuente de verdad).
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Candidato de versión inferido de los nombres de los directorios
/// ancestros del ejecutable (el más cercano primero). `None` = sin candidato:
/// la versión se desconoce y NO se inventa.
fn version_candidate(exe_path: &Path) -> Option<String> {
    let mut current = exe_path.parent();
    for _ in 0..MAX_VERSION_ANCESTORS {
        let Some(directory) = current else { break };
        if let Some(name) = directory.file_name().and_then(|name| name.to_str()) {
            if let Some(version) = version_from_directory_name(name) {
                return Some(version);
            }
        }
        current = directory.parent();
    }
    None
}

/// Extrae un candidato de versión de un nombre de directorio (p. ej.
/// `basalt-v0.5.7-windows-x64` → `0.5.7`). Reglas deliberadamente
/// conservadoras:
/// - El token es `dígitos(.dígitos)+`, con `v`/`V` opcional delante (que no
///   forma parte de la versión).
/// - Debe estar Delimitado por no alfanuméricos (o los bordes del nombre):
///   `motor20.5` o `build-x64` NO producen versión.
/// - Tras el token tampoco puede seguir un alfanumérico (`0.5.7x` no).
/// Es un CANDIDATO: nunca prueba definitiva de la versión instalada.
fn version_from_directory_name(name: &str) -> Option<String> {
    let bytes = name.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        // Inicio de token: dígitos, o `v`/`V` seguido de dígitos.
        let (token_start, digits_start) = if bytes[index].is_ascii_digit() {
            (index, index)
        } else if (bytes[index] == b'v' || bytes[index] == b'V')
            && index + 1 < bytes.len()
            && bytes[index + 1].is_ascii_digit()
        {
            (index, index + 1)
        } else {
            index += 1;
            continue;
        };
        let delimited_before = token_start == 0 || !bytes[token_start - 1].is_ascii_alphanumeric();
        // Parseo: dígitos(.dígitos)+.
        let mut cursor = digits_start;
        while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        let mut saw_dot = false;
        while cursor + 1 < bytes.len()
            && bytes[cursor] == b'.'
            && bytes[cursor + 1].is_ascii_digit()
        {
            cursor += 1;
            while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
                cursor += 1;
            }
            saw_dot = true;
        }
        let delimited_after = cursor == bytes.len() || !bytes[cursor].is_ascii_alphanumeric();
        if delimited_before && delimited_after && saw_dot {
            return Some(name[digits_start..cursor].to_string());
        }
        index = cursor.max(index + 1);
    }
    None
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Fuentes del entorno (inyectables para pruebas)
// ---------------------------------------------------------------------------

/// Variables de entorno de las que se derivan los directorios conocidos de
/// instalación. Ninguna ruta concreta del equipo es requisito universal.
const KNOWN_DIRECTORY_VARIABLES: [&str; 3] = ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)"];

/// Directorios conocidos a partir de un lector de variables inyectable (las
/// pruebas sustituyen el entorno; producción usa [`std::env::var`]).
///
/// Además de las raíces de las variables de entorno, se añaden las raíces
/// documentadas de instalaciones externas de Strata (T1.7A:
/// `%LOCALAPPDATA%\Strata\terminal`, las carpetas por versión del Terminal —
/// el barrido genérico desde `LOCALAPPDATA` no alcanza su profundidad—).
/// SOLO LECTURA: el descubrimiento nunca modifica esas carpetas (son datos
/// de Strata, ajenos a la app).
fn known_directories_from(get: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();
    for variable in KNOWN_DIRECTORY_VARIABLES {
        let Some(value) = get(variable) else { continue };
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_absolute() || is_unc(&path) {
            continue;
        }
        if !directories.contains(&path) {
            directories.push(path);
        }
    }
    // Raíces documentadas de Strata (mismos filtros que las de entorno).
    for root in super::strata::external_roots(&get) {
        if !root.is_absolute() || is_unc(&root) {
            continue;
        }
        if !directories.contains(&root) {
            directories.push(root);
        }
    }
    directories
}

/// Entradas del PATH a escanear (solo el directorio inmediato de cada una) +
/// `true` si se superó el límite indicado. Las entradas relativas y las de red
/// quedan fuera de alcance (se omiten en silencio). Lo usa también la
/// comprobación de dependencias (T1.4C) con su propio límite.
pub(crate) fn parse_path_entries(path_value: &str, max_entries: usize) -> (Vec<PathBuf>, bool) {
    let mut directories = Vec::new();
    let mut processed = 0usize;
    let mut limit_hit = false;
    for entry in path_value.split(';') {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        processed += 1;
        if processed > max_entries {
            limit_hit = true;
            break;
        }
        let path = PathBuf::from(trimmed);
        if path.is_absolute() && !is_unc(&path) {
            directories.push(path);
        }
    }
    (directories, limit_hit)
}

/// Valida los directorios personalizados aportados por la interfaz (rutas
/// elegidas en el diálogo seguro): descarta vacías, relativas y de red con
/// avisos, deduplica y acota a [`MAX_USER_DIRECTORIES`].
fn validate_user_directories(
    requested: &[String],
    warnings: &mut Vec<DiscoveryWarning>,
) -> Vec<PathBuf> {
    let mut accepted: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut excess = false;
    for requested in requested {
        let trimmed = requested.trim();
        if trimmed.is_empty() {
            warnings.push(DiscoveryWarning {
                source: DiscoverySource::UserDirectory,
                path: None,
                code: "invalidUserDirectory".to_string(),
                message: UiText::new("discovery.warning.userFolderEmpty"),
            });
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_absolute() {
            warnings.push(DiscoveryWarning {
                source: DiscoverySource::UserDirectory,
                path: Some(trimmed.to_string()),
                code: "invalidUserDirectory".to_string(),
                message: UiText::new("discovery.warning.userFolderRelative")
                    .text("path", trimmed.to_string()),
            });
            continue;
        }
        if is_unc(&path) {
            warnings.push(DiscoveryWarning {
                source: DiscoverySource::UserDirectory,
                path: Some(trimmed.to_string()),
                code: "networkDirectorySkipped".to_string(),
                message: UiText::new("discovery.warning.userFolderNetwork")
                    .text("path", trimmed.to_string()),
            });
            continue;
        }
        if !seen.insert(trimmed.to_lowercase()) {
            continue; // duplicada: ya incluida.
        }
        if accepted.len() >= MAX_USER_DIRECTORIES {
            excess = true;
            continue;
        }
        accepted.push(path);
    }
    if excess {
        warnings.push(DiscoveryWarning {
            source: DiscoverySource::UserDirectory,
            path: None,
            code: "tooManyUserDirectories".to_string(),
            message: UiText::new("discovery.warning.userFolderCapped")
                .int("limit", MAX_USER_DIRECTORIES),
        });
    }
    accepted
}

/// Rutas de ejecutable de los perfiles guardados. Un almacén ilegible se
/// declara como aviso parcial y NO descarta las demás fuentes; un perfil
/// dañado, tampoco las de los demás (lo declara Motores).
fn collect_profile_exe_paths(store: &ProfileStore) -> (Vec<PathBuf>, Option<DiscoveryWarning>) {
    match store.scan() {
        Ok(scan) => (
            scan.profiles
                .into_iter()
                .map(|stored| stored.profile.exe_path)
                .collect(),
            None,
        ),
        Err(error) => (
            Vec::new(),
            Some(DiscoveryWarning {
                source: DiscoverySource::Profile,
                path: None,
                code: "profileStoreUnavailable".to_string(),
                message: UiText::new("discovery.warning.profilesUnavailable")
                    .ui("error", error.text()),
            }),
        ),
    }
}

/// Entradas de escaneo por defecto para consumidores internos de solo
/// lectura (T1.3: el catálogo remoto compara sus releases con las
/// instalaciones locales detectadas): perfiles guardados + directorios
/// conocidos del entorno + PATH del sistema. SIN carpetas personalizadas del
/// usuario (ese diálogo es de la tarjeta «Instalaciones locales»): el
/// catálogo solo necesita un panorama local acotado y determinista.
/// Devuelve también los avisos de ensamblaje (perfiles/PATH), que el
/// consumidor viaja dentro de su propio informe.
pub(crate) fn default_scan_inputs(store: &ProfileStore) -> (ScanInputs, Vec<DiscoveryWarning>) {
    let mut warnings: Vec<DiscoveryWarning> = Vec::new();
    let (profile_exe_paths, profile_warning) = collect_profile_exe_paths(store);
    if let Some(warning) = profile_warning {
        warnings.push(warning);
    }
    let known_directories = known_directories_from(|variable| std::env::var(variable).ok());
    let (path_directories, path_limit_hit) = parse_path_entries(
        &std::env::var("PATH").unwrap_or_default(),
        MAX_PATH_DIRECTORIES,
    );
    if path_limit_hit {
        warnings.push(DiscoveryWarning {
            source: DiscoverySource::SystemPath,
            path: None,
            code: "pathLimitReached".to_string(),
            message: UiText::new("discovery.warning.pathCapped").int("limit", MAX_PATH_DIRECTORIES),
        });
    }
    (
        ScanInputs {
            profile_exe_paths,
            known_directories,
            path_directories,
            user_directories: Vec::new(),
            // La raíz de instalaciones de la app la aporta el llamador (no
            // hay AppHandle aquí): el catálogo la fija tras esta llamada.
            app_installation_root: None,
        },
        warnings,
    )
}

// ---------------------------------------------------------------------------
// Comando IPC
// ---------------------------------------------------------------------------

/// Comando IPC: búsqueda de solo lectura de instalaciones locales (T1.2).
///
/// Nunca falla por problemas parciales: viajan dentro de `warnings` del
/// informe. El recorrido se ejecuta en el bloqueador de tareas
/// ([`tauri::async_runtime::spawn_blocking`]) para no bloquear la interfaz ni
/// el hilo principal del runtime. `userDirectories` son rutas elegidas por el
/// usuario en el diálogo seguro (el backend las valida antes de escanear).
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_installations_scan(
    app: tauri::AppHandle,
    store: State<'_, ProfileStore>,
    user_directories: Option<Vec<String>>,
) -> Result<DiscoveryReport, UiText> {
    let mut warnings: Vec<DiscoveryWarning> = Vec::new();

    // Perfiles guardados: mejor esfuerzo (un fallo se declara y continúa).
    let (profile_exe_paths, profile_warning) = collect_profile_exe_paths(&store);
    if let Some(warning) = profile_warning {
        warnings.push(warning);
    }

    // Directorios personalizados del diálogo seguro: validación here.
    let user_directories =
        validate_user_directories(user_directories.as_deref().unwrap_or(&[]), &mut warnings);

    // Directorios conocidos y PATH del sistema: del entorno del proceso.
    let known_directories = known_directories_from(|variable| std::env::var(variable).ok());
    let (path_directories, path_limit_hit) = parse_path_entries(
        &std::env::var("PATH").unwrap_or_default(),
        MAX_PATH_DIRECTORIES,
    );
    if path_limit_hit {
        warnings.push(DiscoveryWarning {
            source: DiscoverySource::SystemPath,
            path: None,
            code: "pathLimitReached".to_string(),
            message: UiText::new("discovery.warning.pathCapped").int("limit", MAX_PATH_DIRECTORIES),
        });
    }

    let inputs = ScanInputs {
        profile_exe_paths,
        known_directories,
        path_directories,
        user_directories,
        // Instalaciones creadas por la app (T1.5A): sus recibos se reportan
        // como instalaciones hechas por la app. Sin carpeta de datos local
        // no hay instalaciones de la app que reportar (no es un error).
        app_installation_root: super::install::app_installation_root(&app),
    };
    // El recorrido (listados acotados de directorios) no bloquea la
    // interfaz: corre en el bloqueador de tareas del runtime.
    tauri::async_runtime::spawn_blocking(move || scan(&inputs))
        .await
        .map_err(|error| UiText::new("discovery.error.failed").text("error", error.to_string()))
        .map(|mut report| {
            // Los avisos de ensamblaje (perfiles, PATH, usuario) preceden a
            // los del recorrido.
            let mut all = warnings;
            all.append(&mut report.warnings);
            report.warnings = all;
            report
        })
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new(
        "discovery.warning.receiptInvalidEngine",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "discovery.warning.receiptNotInstallable",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "discovery.warning.installationOutsideScope",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "discovery.warning.profileOutsideScope",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "discovery.warning.profileNotAnEngine",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "discovery.warning.folderOutsideScope",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "discovery.warning.directoryNotRead",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new(
        "discovery.warning.executableLink",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new("discovery.warning.scanLimit", &[("path", ParamKind::Text)]),
    UiCode::new(
        "discovery.warning.notSimpleFile",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "discovery.warning.fileNotChecked",
        &[("path", ParamKind::Text), ("error", ParamKind::Text)],
    ),
    UiCode::new("discovery.warning.userFolderEmpty", &[]),
    UiCode::new(
        "discovery.warning.userFolderRelative",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "discovery.warning.userFolderNetwork",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "discovery.warning.userFolderCapped",
        &[("limit", ParamKind::Int)],
    ),
    UiCode::new(
        "discovery.warning.profilesUnavailable",
        &[("error", ParamKind::UiText)],
    ),
    UiCode::new("discovery.warning.pathCapped", &[("limit", ParamKind::Int)]),
    UiCode::new("discovery.error.failed", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba (mismo patrón que el registro).
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-discovery-{tag}-{:x}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    /// Escribe un ejecutable ficticio `bin\basalt.exe` bajo `dir` (nunca se
    /// ejecuta: es contenido de prueba).
    fn write_fake_exe(dir: &Path) -> PathBuf {
        let bin = dir.join("bin");
        fs::create_dir_all(&bin).expect("crear bin");
        let exe = bin.join("basalt.exe");
        fs::write(&exe, b"contenido ficticio").expect("escribir el ejecutable ficticio");
        exe
    }

    /// Crea una junction de Windows (`mklink /J`) sin privilegios de
    /// administrador. Las pruebas de este módulo son de Windows por
    /// construcción (el crate solo compila en Windows).
    fn create_junction(link: &Path, target: &Path) {
        let output = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("mklink /J debe poder ejecutarse en Windows");
        assert!(
            output.status.success(),
            "crear la junction falló: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn codes(warnings: &[DiscoveryWarning]) -> Vec<String> {
        warnings.iter().map(|w| w.code.clone()).collect()
    }

    fn scan_with(inputs: ScanInputs) -> DiscoveryReport {
        scan(&inputs)
    }

    // ── Descubrimiento de varias instalaciones ────────────────────────

    #[test]
    fn descubre_varias_instalaciones_de_basalt_simultaneamente() {
        let tmp = TempDir::new("varias");
        // Layout de instalación real del equipo: <raíz>\<versión>\bin\basalt.exe
        let v057 = tmp.path().join("basalt-v0.5.7-windows-x64");
        let v070 = tmp.path().join("basalt-v0.7.0-windows-x64");
        let exe_057 = write_fake_exe(&v057);
        let exe_070 = write_fake_exe(&v070);
        // También una instalación con el ejecutable directamente en la raíz.
        let exe_directa = tmp.path().join("basalt.exe");
        fs::write(&exe_directa, b"contenido ficticio").unwrap();

        let report = scan_with(ScanInputs {
            known_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        });

        assert!(!report.truncated);
        assert!(
            report.warnings.is_empty(),
            "sin avisos: {:?}",
            report.warnings
        );
        assert_eq!(report.installations.len(), 3);
        for installation in &report.installations {
            assert_eq!(installation.engine_id.as_str(), "basalt");
            assert_eq!(
                installation.verification,
                super::super::registry::InstallationVerification::ExeExists
            );
            assert_eq!(
                installation.platform,
                Some(super::super::registry::Platform::Windows)
            );
            // Sin ejecutar el motor, la compatibilidad es desconocida.
            assert_eq!(installation.compatibility, CapabilitySupport::Unknown);
            assert_eq!(installation.source, DiscoverySource::KnownDirectory);
        }
        // Versiones candidatas inferidas de los nombres de directorio.
        let by_path: std::collections::HashMap<String, &EngineInstallation> = report
            .installations
            .iter()
            .map(|i| (i.exe_path.to_string_lossy().to_lowercase(), i))
            .collect();
        let first = by_path
            .get(&exe_057.to_string_lossy().to_lowercase())
            .expect("instalación 0.5.7");
        assert_eq!(first.version.as_deref(), Some("0.5.7"));
        assert_eq!(first.version_basis, VersionBasis::Inferred);
        let second = by_path
            .get(&exe_070.to_string_lossy().to_lowercase())
            .expect("instalación 0.7.0");
        assert_eq!(second.version.as_deref(), Some("0.7.0"));
        assert_eq!(second.version_basis, VersionBasis::Inferred);
        // Sin nombre de versión: versión desconocida, jamás inventada.
        let third = by_path
            .get(&exe_directa.to_string_lossy().to_lowercase())
            .expect("instalación directa");
        assert_eq!(third.version, None);
        assert_eq!(third.version_basis, VersionBasis::Unknown);
    }

    #[test]
    #[cfg(windows)]
    fn descubre_ambas_instalaciones_de_la_maquina_de_referencia_bajo_una_raíz() {
        // Regresión de la validación manual de T1.4C: en la máquina de
        // referencia las DOS instalaciones conviven bajo UNA raíz con un
        // directorio intermedio (`Engines\Basalt\basalt-v0.6.2-…\bin\` y
        // `Engines\Basalt-0.7.0\basalt-v0.7.0-…\bin\`). El escaneo DEBE
        // encontrarlas AMBAS (como en la validación de T1.2): la profundidad
        // del ejecutable (`bin` a nivel 3) está dentro del límite y el
        // ámbito endurecido no rechaza rutas locales normales. Si esta prueba
        // fallara, el buscador habría empeorado (no es el caso: el ámbito es
        // política compartida SIN cambios de comportamiento desde T1.2).
        let tmp = TempDir::new("referencia");
        let raiz = tmp.path();
        // `Basalt\basalt-v0.6.2-windows-x64\bin\basalt.exe` (intermedio `Basalt`).
        let exe_062 = write_fake_exe(&raiz.join("Basalt").join("basalt-v0.6.2-windows-x64"));
        // `Basalt-0.7.0\basalt-v0.7.0-windows-x64\bin\basalt.exe`.
        let exe_070 = write_fake_exe(&raiz.join("Basalt-0.7.0").join("basalt-v0.7.0-windows-x64"));

        let report = scan_with(ScanInputs {
            known_directories: vec![raiz.to_path_buf()],
            ..Default::default()
        });

        assert!(
            !report.truncated,
            "la búsqueda no debe truncarse con este árbol pequeño"
        );
        assert!(
            report.warnings.is_empty(),
            "sin avisos (rutas locales normales): {:?}",
            report.warnings
        );
        assert_eq!(
            report.installations.len(),
            2,
            "AMBAS instalaciones deben detectarse bajo una sola raíz"
        );
        let by_path: std::collections::HashMap<String, &EngineInstallation> = report
            .installations
            .iter()
            .map(|i| (i.exe_path.to_string_lossy().to_lowercase(), i))
            .collect();
        let old = by_path
            .get(&exe_062.to_string_lossy().to_lowercase())
            .expect("instalación 0.6.2");
        assert_eq!(old.version.as_deref(), Some("0.6.2"));
        assert_eq!(old.version_basis, VersionBasis::Inferred);
        let new = by_path
            .get(&exe_070.to_string_lossy().to_lowercase())
            .expect("instalación 0.7.0");
        assert_eq!(new.version.as_deref(), Some("0.7.0"));
        assert_eq!(new.version_basis, VersionBasis::Inferred);
    }

    #[test]
    fn los_identificadores_son_estables_entre_busquedas() {
        let tmp = TempDir::new("estables");
        let exe = write_fake_exe(&tmp.path().join("basalt-v0.6.2-windows-x64"));
        let inputs = ScanInputs {
            known_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        };
        let first = scan_with(inputs.clone());
        let second = scan_with(inputs);
        assert_eq!(first.installations.len(), 1);
        assert_eq!(first.installations[0].id, second.installations[0].id);
        // La ubicación no cambia: el identificador tampoco.
        assert!(first.installations[0].id.starts_with("det-basalt-"));
        assert!(super::super::store::is_valid_id(&first.installations[0].id));
        assert!(exe.exists());
    }

    // ── Duplicados e identidad de rutas de Windows ────────────────────

    #[test]
    fn una_misma_ruta_equivalente_se_reporta_una_sola_vez() {
        let tmp = TempDir::new("duplicados");
        let sub = tmp.path().join("sub");
        let exe = write_fake_exe(&sub);
        // Referencias alternativas a la MISMA ubicación: mayúsculas/
        // minúsculas distintas y componentes `.`/`..`.
        let upper = tmp.path().to_string_lossy().to_uppercase();
        let dotdot = exe
            .to_string_lossy()
            .replace("sub\\basalt.exe", "sub\\..\\sub\\basalt.exe");

        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![PathBuf::from(&dotdot)],
            known_directories: vec![PathBuf::from(&upper)],
            path_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        });

        // Las tres referencias son la misma instalación: gana la primera
        // procedencia (perfil).
        assert_eq!(report.installations.len(), 1);
        assert_eq!(report.installations[0].source, DiscoverySource::Profile);
        // La ruta reportada es la tal cual aportó el perfil.
        assert_eq!(report.installations[0].exe_path.to_string_lossy(), dotdot);
    }

    #[test]
    fn una_junction_que_apunta_a_la_misma_ruta_no_duplica() {
        let tmp = TempDir::new("junction-dup");
        let sub = tmp.path().join("sub");
        let exe = write_fake_exe(&sub);
        // La raíz contiene una junction a `sub`: NO se desciende por ella
        // (punto de reanálisis), así que no genera un segundo candidato.
        create_junction(&tmp.path().join("alias"), &sub);

        let report = scan_with(ScanInputs {
            known_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        assert_eq!(report.installations[0].exe_path, exe);

        // La MISMA ubicación referida a través de la junction en una ruta de
        // perfil queda fuera del ámbito autorizado (el enlace permitiría
        // salir de él): se declara como no comprobada y NO se consulta. La
        // instalación real de la raíz se conserva.
        let via_junction = tmp.path().join("alias").join("bin").join("basalt.exe");
        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![via_junction],
            known_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        assert_eq!(
            report.installations[0].source,
            DiscoverySource::KnownDirectory
        );
        assert_eq!(
            codes(&report.warnings),
            vec!["outsideScope".to_string()],
            "la ruta de perfil con junction se declara fuera de ámbito"
        );
        assert_eq!(report.warnings[0].source, DiscoverySource::Profile);
    }

    // ── Ejecutables inexistentes y archivos inaccesibles ──────────────

    #[test]
    fn un_perfil_con_ejecutable_inexistente_se_declara() {
        let tmp = TempDir::new("inexistente");
        let missing = tmp.path().join("basalt.exe");
        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![missing],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        assert_eq!(
            report.installations[0].verification,
            super::super::registry::InstallationVerification::ExeMissing
        );
        assert_eq!(report.installations[0].version, None);
    }

    #[test]
    fn una_ruta_inaccesible_es_fail_closed_no_inexistente() {
        // Un nombre Win32 inválido (comillas) produce un error que NO es
        // «no existe»: la verificación falla en cerrado (ExeUnreadable).
        let tmp = TempDir::new("inaccesible");
        let weird = tmp.path().join("a\"b").join("basalt.exe");
        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![weird],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        assert_eq!(
            report.installations[0].verification,
            super::super::registry::InstallationVerification::ExeUnreadable
        );
    }

    #[test]
    fn una_raiz_que_no_es_directorio_se_declara_sin_perder_el_resto() {
        let tmp = TempDir::new("raiz-archivo");
        // Una raíz que es un archivo no se puede leer: aviso parcial.
        let blocker = tmp.path().join("blocker.txt");
        fs::write(&blocker, b"x").unwrap();
        // Otra raíz sana conserva sus candidatos.
        let sana = tmp.path().join("sana");
        write_fake_exe(&sana);

        let report = scan_with(ScanInputs {
            user_directories: vec![blocker, sana.clone()],
            ..Default::default()
        });
        assert_eq!(
            codes(&report.warnings),
            vec!["directoryUnreadable".to_string()]
        );
        assert_eq!(report.warnings[0].source, DiscoverySource::UserDirectory);
        assert_eq!(report.installations.len(), 1);
        assert_eq!(
            report.installations[0].exe_path,
            sana.join("bin").join("basalt.exe")
        );
    }

    #[test]
    fn una_raiz_inexistente_no_es_un_error() {
        let tmp = TempDir::new("raiz-falta");
        let report = scan_with(ScanInputs {
            known_directories: vec![tmp.path().join("no-existe")],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert!(report.warnings.is_empty());
    }

    #[test]
    fn directorios_vacios_no_producen_nada() {
        let tmp = TempDir::new("vacio");
        fs::create_dir_all(tmp.path().join("vacia")).unwrap();
        let report = scan_with(ScanInputs {
            known_directories: vec![tmp.path().join("vacia")],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert!(report.warnings.is_empty());
        assert!(!report.truncated);
    }

    // ── Versiones: inferidas, desconocidas y extractor ────────────────

    #[test]
    fn el_extractor_de_version_solo_acepta_tokens_delimitados() {
        // Candidatos válidos.
        assert_eq!(
            version_from_directory_name("basalt-v0.5.7-windows-x64").as_deref(),
            Some("0.5.7")
        );
        assert_eq!(
            version_from_directory_name("Basalt 0.6.2").as_deref(),
            Some("0.6.2")
        );
        assert_eq!(
            version_from_directory_name("0.7.0").as_deref(),
            Some("0.7.0")
        );
        assert_eq!(
            version_from_directory_name("motor_v1.2.3.4_final").as_deref(),
            Some("1.2.3.4")
        );
        // Sin versión: nombres sin token delimitado.
        assert_eq!(version_from_directory_name("Program Files"), None);
        assert_eq!(version_from_directory_name("build-x64"), None);
        assert_eq!(version_from_directory_name("motor20.5"), None);
        assert_eq!(version_from_directory_name("0.5.7x"), None);
        assert_eq!(version_from_directory_name("sin-version"), None);
        assert_eq!(version_from_directory_name("CON"), None);
        // Un token pegado a un dispositivo reservado no es versión.
        assert_eq!(version_from_directory_name("COM1"), None);
    }

    #[test]
    fn la_version_se_infiere_del_ancestor_mas_cercano() {
        // El candidato se toma del ancestor más cercano con token válido.
        let exe = PathBuf::from("C:\\x\\basalt-v0.7.0\\inner\\bin\\basalt.exe");
        assert_eq!(version_candidate(&exe).as_deref(), Some("0.7.0"));
        // Sin ningún ancestor con versión: desconocida.
        let exe = PathBuf::from("C:\\x\\bin\\basalt.exe");
        assert_eq!(version_candidate(&exe), None);
        // Límite de ancestros consultados: «basalt-v1.0» queda a más de
        // MAX_VERSION_ANCESTORS del ejecutable y NO se consulta.
        let deep = PathBuf::from("C:\\a\\b\\c\\d\\basalt-v1.0\\e\\f\\g\\h\\bin\\bin2\\basalt.exe");
        // ancestros consultados (6): bin2, bin, h, g, f, e — sin token.
        assert_eq!(version_candidate(&deep), None);
    }

    // ── Límites de búsqueda ────────────────────────────────────────────

    #[test]
    fn la_profundidad_esta_acotada() {
        let tmp = TempDir::new("profundidad");
        // Dentro del límite: `a\b` está en nivel 2 y su subdirectorio `bin`
        // en nivel 3 (≤ MAX_SCAN_DEPTH): el ejecutable se localiza.
        let dentro = tmp.path().join("a").join("b");
        let exe_dentro = write_fake_exe(&dentro);
        // Fuera del límite: `c` está en nivel 3; su `bin` (nivel 4) no se
        // alcanza a descender.
        let fuera = dentro.join("c");
        let exe_fuera = write_fake_exe(&fuera);

        let report = scan_with(ScanInputs {
            known_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        });
        let paths: Vec<String> = report
            .installations
            .iter()
            .map(|i| i.exe_path.to_string_lossy().to_lowercase())
            .collect();
        assert!(paths.contains(&exe_dentro.to_string_lossy().to_lowercase()));
        assert!(!paths.contains(&exe_fuera.to_string_lossy().to_lowercase()));
    }

    #[test]
    fn el_numero_de_directorios_por_raiz_esta_acotado() {
        let tmp = TempDir::new("limit-dirs");
        let root = tmp.path().join("raiz");
        fs::create_dir_all(&root).unwrap();
        // Más subdirectorios de los permitidos: el corte se DECLARA.
        for index in 0..(MAX_DIRS_PER_ROOT as u32 + 50) {
            fs::create_dir_all(root.join(format!("dir-{index:04}"))).unwrap();
        }
        let report = scan_with(ScanInputs {
            known_directories: vec![root],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert_eq!(
            codes(&report.warnings),
            vec!["scanLimitReached".to_string()]
        );
    }

    #[test]
    fn el_limite_de_candidatos_se_declara() {
        let tmp = TempDir::new("limit-candidatos");
        let root = tmp.path().join("raiz");
        fs::create_dir_all(&root).unwrap();
        // Más instalaciones de las permitidas: el informe se marca truncado.
        for index in 0..(MAX_INSTALLATIONS as u32 + 6) {
            let dir = root.join(format!("inst-{index:03}"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("basalt.exe"), b"x").unwrap();
        }
        let report = scan_with(ScanInputs {
            known_directories: vec![root],
            ..Default::default()
        });
        assert!(report.truncated);
        assert_eq!(report.installations.len(), MAX_INSTALLATIONS);
    }

    #[test]
    fn el_path_solo_aporta_el_directorio_inmediato_y_se_acota() {
        let tmp = TempDir::new("path");
        let root = tmp.path().join("raiz");
        let exe_directo = root.join("basalt.exe");
        fs::create_dir_all(&root).unwrap();
        fs::write(&exe_directo, b"x").unwrap();
        // Un subdirectorio con ejecutable NO cuenta: el PATH no se desciende.
        let sub = root.join("sub");
        write_fake_exe(&sub);

        let (directories, limit) = parse_path_entries(
            &format!("{}; ;", root.to_string_lossy()),
            MAX_PATH_DIRECTORIES,
        );
        assert_eq!(directories, vec![root]);
        assert!(!limit);
        let report = scan_with(ScanInputs {
            path_directories: directories,
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        assert_eq!(report.installations[0].exe_path, exe_directo);
        assert_eq!(report.installations[0].source, DiscoverySource::SystemPath);

        // El límite de entradas del PATH se declara.
        let entries: Vec<String> = (0..(MAX_PATH_DIRECTORIES as u32 + 5))
            .map(|index| format!("C:\\dir-{index}"))
            .collect();
        let (_, limit) = parse_path_entries(&entries.join(";"), MAX_PATH_DIRECTORIES);
        assert!(limit);
        // Las entradas relativas y de red quedan fuera de alcance.
        let (directories, _) = parse_path_entries(
            "relativa;\\\\servidor\\recurso;C:\\absoluta",
            MAX_PATH_DIRECTORIES,
        );
        assert_eq!(directories, vec![PathBuf::from("C:\\absoluta")]);
    }

    #[test]
    fn los_directorios_del_usuario_se_validan_y_acotan() {
        let mut warnings = Vec::new();
        // Vacías, relativas y de red: se descartan con aviso.
        let accepted = validate_user_directories(
            &[
                "".to_string(),
                "  ".to_string(),
                "relativa".to_string(),
                "\\\\servidor\\share".to_string(),
            ],
            &mut warnings,
        );
        assert!(accepted.is_empty());
        assert_eq!(
            codes(&warnings),
            vec![
                "invalidUserDirectory".to_string(),
                "invalidUserDirectory".to_string(),
                "invalidUserDirectory".to_string(),
                "networkDirectorySkipped".to_string(),
            ]
        );
        // Duplicadas (misma ruta, distinto casing): una sola vez.
        let mut warnings = Vec::new();
        let accepted = validate_user_directories(
            &[
                "C:\\Uno".to_string(),
                "c:\\uno".to_string(),
                "C:\\Dos".to_string(),
            ],
            &mut warnings,
        );
        assert_eq!(accepted.len(), 2);
        assert!(warnings.is_empty());
        // Exceso: se aceptan las primeras y se declara.
        let mut warnings = Vec::new();
        let requested: Vec<String> = (0..(MAX_USER_DIRECTORIES as u32 + 4))
            .map(|index| format!("C:\\dir-{index}"))
            .collect();
        let accepted = validate_user_directories(&requested, &mut warnings);
        assert_eq!(accepted.len(), MAX_USER_DIRECTORIES);
        assert_eq!(codes(&warnings), vec!["tooManyUserDirectories".to_string()]);
    }

    // ── Enlaces y ciclos de directorios ────────────────────────────────

    #[test]
    fn un_ciclo_por_junction_no_se_recorre_ni_traba() {
        let tmp = TempDir::new("ciclo");
        let sub = tmp.path().join("sub");
        let exe = write_fake_exe(&sub);
        // Junction que apunta a la propia raíz: un ciclo. El punto de
        // reanálisis nunca se desciende, así que el escaneo termina.
        create_junction(&tmp.path().join("self"), tmp.path());
        // Junction hacia un directorio REALMENTE exterior a la raíz: tampoco
        // se recorre (la instalación ajena no aparece).
        let exterior = TempDir::new("ciclo-exterior");
        let outside = exterior.path().join("instalacion");
        write_fake_exe(&outside);
        create_junction(&tmp.path().join("enlace-fuera"), &outside);

        let report = scan_with(ScanInputs {
            known_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        });
        // Solo la instalación real de la raíz: ni el ciclo ni el exterior.
        assert_eq!(report.installations.len(), 1);
        assert_eq!(report.installations[0].exe_path, exe);
    }

    // ── Ámbito autorizado: red, unidades remotas y enlaces (cierre T1.2) ──

    #[test]
    fn una_raiz_cuyo_ancestro_es_un_enlace_queda_fuera_de_ambito() {
        let tmp = TempDir::new("ambito-ancestro");
        let real = tmp.path().join("real");
        let exe = write_fake_exe(&real);
        // Junction a `real`: cualquier ruta que la atraviese saldría del
        // ámbito autorizado.
        let enlace = tmp.path().join("enlace");
        create_junction(&enlace, &real);

        // Raíz que ES la junction: fuera de ámbito, no se escanea.
        let report = scan_with(ScanInputs {
            known_directories: vec![enlace.clone()],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert_eq!(codes(&report.warnings), vec!["outsideScope".to_string()]);
        assert_eq!(report.warnings[0].source, DiscoverySource::KnownDirectory);

        // Raíz cuyo ANCESTRO es la junction: también fuera de ámbito (aunque
        // el último componente sea un directorio sencillo).
        let report = scan_with(ScanInputs {
            known_directories: vec![enlace.join("bin")],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert_eq!(codes(&report.warnings), vec!["outsideScope".to_string()]);
        // La instalación real (fuera de toda ruta con enlace) existe.
        assert!(exe.exists());
    }

    #[test]
    fn una_ruta_de_perfil_de_red_se_declara_sin_consultarla() {
        // Una ruta UNC de perfil queda fuera del ámbito: se declara como no
        // comprobada y NO se consulta el recurso (ni siquiera metadatos).
        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![PathBuf::from("\\\\servidor\\recurso\\basalt.exe")],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert_eq!(codes(&report.warnings), vec!["outsideScope".to_string()]);
        assert_eq!(report.warnings[0].source, DiscoverySource::Profile);
        assert_eq!(
            report.warnings[0].path.as_deref(),
            Some("\\\\servidor\\recurso\\basalt.exe")
        );
        assert!(report.warnings[0].message.has("scope.reason.network"));

        // La forma verbatim de UNC también queda fuera del ámbito.
        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![PathBuf::from("\\\\?\\UNC\\servidor\\recurso\\basalt.exe")],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert_eq!(codes(&report.warnings), vec!["outsideScope".to_string()]);
    }

    #[test]
    fn un_ejecutable_que_es_un_enlace_se_omite_y_declara() {
        let tmp = TempDir::new("ambito-ejecutable");
        let root = tmp.path().join("raiz");
        fs::create_dir_all(&root).unwrap();
        // Un «basalt.exe» que es una junction a un directorio: punto de
        // reanálisis con nombre de ejecutable. Ni el recorrido ni la
        // comprobación directa del PATH lo reportan como instalación.
        let destino = tmp.path().join("destino");
        fs::create_dir_all(&destino).unwrap();
        create_junction(&root.join("basalt.exe"), &destino);

        let report = scan_with(ScanInputs {
            known_directories: vec![root.clone()],
            path_directories: vec![root],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        // El recorrido lo declara (enlace con nombre de ejecutable) y la
        // comprobación directa del PATH también.
        assert_eq!(
            codes(&report.warnings),
            vec!["outsideScope".to_string(), "outsideScope".to_string()]
        );
    }

    #[test]
    fn el_ambito_se_recorre_de_raiz_a_destino_sin_consultar_descendientes() {
        // Regresión del orden de comprobación: la ruta destino se alcanza
        // atravesando DOS junctions. Recorrer de la raíz hacia el destino debe
        // detenerse en la junction EXTERNA (`enlace`) sin consultar nada por
        // debajo; recorrer de destino hacia la raíz haría que Windows
        // atravesara `enlace` antes de detectarla y devolvería la junction
        // INTERNA (`otro`) como primer punto de reanálisis.
        let tmp = TempDir::new("ambito-orden");
        let real = tmp.path().join("real");
        fs::create_dir_all(&real).unwrap();
        let enlace = tmp.path().join("enlace");
        create_junction(&enlace, &real);
        // Junction interna, alcanzable solo atravesando la externa.
        let otro_destino = tmp.path().join("otro-destino");
        fs::create_dir_all(&otro_destino).unwrap();
        create_junction(&real.join("otro"), &otro_destino);
        // Ejecutable real detrás de las dos junctions: consultable si el
        // recorrido atravesara los enlaces.
        fs::write(otro_destino.join("basalt.exe"), b"contenido ficticio").unwrap();

        let destino = enlace.join("otro").join("basalt.exe");
        match scope_block(&destino, true) {
            Some(crate::engines::scope::ScopeBlock::ReparsePoint(component)) => {
                // La junction externa (la primera desde la raíz) y no la
                // interna: prueba del orden raíz→destino y de la parada
                // inmediata (ninguna consulta por debajo tras detectar el
                // enlace).
                assert_eq!(component, enlace);
            }
            other => panic!("debía detectarse la junction externa primero: {other:?}"),
        }

        // En un escaneo completo, la raíz que atraviesa la junction se declara
        // fuera de ámbito y ningún descendiente genera candidatos.
        let report = scan_with(ScanInputs {
            known_directories: vec![enlace.join("otro")],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert_eq!(codes(&report.warnings), vec!["outsideScope".to_string()]);
    }

    #[test]
    fn una_ruta_relativa_de_perfil_se_declara_fuera_de_ambito() {
        // Una ruta relativa de perfil queda fuera del ámbito: se declara sin
        // consultar nada (no hay ámbito local demostrable).
        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![PathBuf::from("basalt.exe")],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        assert_eq!(codes(&report.warnings), vec!["outsideScope".to_string()]);
        assert_eq!(report.warnings[0].source, DiscoverySource::Profile);
        assert!(report.warnings[0].message.has("scope.reason.relative"));
    }

    // ── Identidad estable: el ejecutable desaparece y vuelve (cierre T1.2) ──

    #[test]
    fn identidad_estable_si_el_ejecutable_desaparece_y_vuelve() {
        let tmp = TempDir::new("identidad-estable");
        let exe_dir = tmp.path().join("basalt-v0.6.2");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("basalt.exe");
        let inputs = ScanInputs {
            profile_exe_paths: vec![exe.clone()],
            ..Default::default()
        };

        // 1. Ejecutable presente: identidad canónica (con prefijo de
        //    dispositivo de Windows) normalizada.
        fs::write(&exe, b"contenido ficticio").unwrap();
        let first = scan_with(inputs.clone());
        assert_eq!(first.installations.len(), 1);
        let id_presente = first.installations[0].id.clone();
        assert_eq!(
            first.installations[0].verification,
            super::super::registry::InstallationVerification::ExeExists
        );

        // 2. Ejecutable desaparecido: la forma léxica de la MISMA ubicación
        //    conserva el identificador (la verificación pasa a ExeMissing).
        fs::remove_file(&exe).unwrap();
        let second = scan_with(inputs.clone());
        assert_eq!(second.installations.len(), 1);
        assert_eq!(second.installations[0].id, id_presente);
        assert_eq!(
            second.installations[0].verification,
            super::super::registry::InstallationVerification::ExeMissing
        );

        // 3. El ejecutable vuelve: el identificador sigue siendo el mismo.
        fs::write(&exe, b"contenido ficticio").unwrap();
        let third = scan_with(inputs);
        assert_eq!(third.installations.len(), 1);
        assert_eq!(third.installations[0].id, id_presente);
        assert_eq!(
            third.installations[0].verification,
            super::super::registry::InstallationVerification::ExeExists
        );
    }

    #[test]
    fn rutas_locales_equivalentes_comparten_identidad() {
        // Componentes `.`/`..` resueltas: la forma léxica equivale a la
        // canónica de la misma ubicación.
        assert_eq!(
            lexical_identity(Path::new("C:\\a\\b\\c\\..\\basalt.exe")),
            lexical_identity(Path::new("C:\\a\\b\\basalt.exe"))
        );
        assert_eq!(
            lexical_identity(Path::new("C:/a/./b/basalt.exe")),
            "c:\\a\\b\\basalt.exe"
        );
        // La forma normalizada de la ruta canónica coincide con la léxica.
        let tmp = TempDir::new("identidad-equivalente");
        let exe = write_fake_exe(&tmp.path().join("sub"));
        let canonica = std::fs::canonicalize(&exe).unwrap();
        assert_eq!(
            identity_key(&exe),
            normalize_identity(&canonica.to_string_lossy())
        );
        assert_eq!(
            normalize_identity(&canonica.to_string_lossy()),
            lexical_identity(&exe)
        );
    }

    // ── PATH sin enumeración (cierre T1.2) ─────────────────────────────

    #[test]
    fn el_path_se_comprueba_sin_enumrar_el_directorio() {
        let tmp = TempDir::new("path-directo");
        let root = tmp.path().join("raiz");
        fs::create_dir_all(&root).unwrap();
        // Muchos archivos ajenos (más del límite de entradas por raíz): si
        // el escaneo del PATH enumerara el directorio, alcanzaría el límite y
        // lo declararía. La comprobación directa de nombres no lo hace.
        for index in 0..(MAX_ENTRIES_PER_ROOT as u32 + 200) {
            fs::write(root.join(format!("ajeno-{index:05}.dll")), b"x").unwrap();
        }
        // El ejecutable buscado, con casing distinto (Windows resuelve el
        // nombre sin distinción de mayúsculas).
        let exe = root.join("basalt.exe");
        fs::write(root.join("Basalt.EXE"), b"contenido ficticio").unwrap();

        let report = scan_with(ScanInputs {
            path_directories: vec![root],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        assert_eq!(report.installations[0].source, DiscoverySource::SystemPath);
        // Sin límite de entradas: no hubo enumeración del directorio.
        assert!(
            !codes(&report.warnings).contains(&"scanLimitReached".to_string()),
            "la comprobación directa del PATH no enumera: {:?}",
            report.warnings
        );
        assert!(exe.exists());
    }

    // ── Integración con el registro ────────────────────────────────────

    #[test]
    fn solo_se_escanean_motores_funcionales_del_registro() {
        let tmp = TempDir::new("registro");
        let root = tmp.path().join("raiz");
        fs::create_dir_all(&root).unwrap();
        // Ejecutable de un programa que no es ningún motor del registro.
        fs::write(root.join("ollama.exe"), b"x").unwrap();
        // Un perfil con un ejecutable que no casa con ningún motor funcional.
        let ajeno = root.join("otro-motor.exe");
        fs::write(&ajeno, b"x").unwrap();

        let report = scan_with(ScanInputs {
            known_directories: vec![root.clone()],
            profile_exe_paths: vec![ajeno],
            ..Default::default()
        });
        assert!(report.installations.is_empty());
        // La omisión del perfil se declara: no se inventa identidad.
        assert_eq!(
            codes(&report.warnings),
            vec!["exeNameNotRecognized".to_string()]
        );

        // Strata (T1.7A): ya es funcional —su ejecutable SÍ se anuncia— con
        // la convención genérica `<id>.exe` (sin mayúsculas/minúsculas).
        fs::write(root.join("strata.exe"), b"x").unwrap();
        let report = scan_with(ScanInputs {
            known_directories: vec![root.clone()],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        assert_eq!(report.installations[0].engine_id.as_str(), "strata");

        // Con un ejecutable del otro motor funcional también se reporta
        // (orden determinista: entradas ordenadas por nombre).
        fs::write(root.join("basalt.exe"), b"x").unwrap();
        let report = scan_with(ScanInputs {
            known_directories: vec![root],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 2);
        let engines: Vec<&str> = report
            .installations
            .iter()
            .map(|i| i.engine_id.as_str())
            .collect();
        assert_eq!(engines, vec!["basalt", "strata"]);
    }

    // ── Contrato IPC y presentación ────────────────────────────────────

    #[test]
    fn el_informe_serializa_en_camelcase_estable() {
        // Fija la forma que consume `src/lib/engineInstallations.ts`.
        let tmp = TempDir::new("serializacion");
        let exe = write_fake_exe(&tmp.path().join("basalt-v0.5.7"));
        let report = scan_with(ScanInputs {
            known_directories: vec![tmp.path().to_path_buf()],
            ..Default::default()
        });
        let json = serde_json::to_value(&report).unwrap();
        assert!(json["installations"].is_array());
        assert!(json["warnings"].is_array());
        assert!(json["scannedAtMs"].is_number());
        assert_eq!(json["truncated"], serde_json::json!(false));
        let first = &json["installations"][0];
        assert_eq!(first["engineId"], serde_json::json!("basalt"));
        assert_eq!(first["versionBasis"], serde_json::json!("inferred"));
        assert_eq!(first["verification"], serde_json::json!("exeExists"));
        assert_eq!(first["source"], serde_json::json!("knownDirectory"));
        assert_eq!(first["compatibility"], serde_json::json!("unknown"));
        assert!(
            first["exePath"]
                .as_str()
                .unwrap()
                .contains(&exe.to_string_lossy().into_owned())
        );
    }

    #[test]
    fn un_aviso_parcial_viaja_con_sus_datos() {
        let tmp = TempDir::new("aviso-parcial");
        let blocker = tmp.path().join("blocker.txt");
        fs::write(&blocker, b"x").unwrap();
        let report = scan_with(ScanInputs {
            user_directories: vec![blocker],
            ..Default::default()
        });
        assert_eq!(report.warnings.len(), 1);
        let json = serde_json::to_value(&report.warnings[0]).unwrap();
        assert_eq!(json["source"], serde_json::json!("userDirectory"));
        assert_eq!(json["code"], serde_json::json!("directoryUnreadable"));
        assert!(json["path"].is_string());
        // T3b 4b-3 (D6 A): el mensaje es un texto con código y la ruta, un dato.
        assert!(json["message"]["code"].is_string());
        assert!(json["message"].to_string().contains("blocker.txt"));
    }

    #[test]
    fn las_rutas_de_perfiles_se_recolectan_del_almacen() {
        // Integración con el almacén real de perfiles (temporal aislado).
        let tmp = TempDir::new("perfiles-store");
        let store = super::super::store::ProfileStore::new(tmp.path().join("perfiles"));
        use super::super::config::{EngineProfile, ExpertCache, GpuSelection, KvCache};
        let mut profile = EngineProfile {
            id: "perfil-uno".into(),
            name: "Perfil de prueba".into(),
            exe_path: "C:\\Basalt\\bin\\basalt.exe".into(),
            python_path: None,
            model_path: "D:\\modelos\\qwen.basalt".into(),
            port: 8081,
            max_context: 8192,
            gpu: GpuSelection::Auto,
            gpu_mode: None,
            gpu_share: vec![],
            peer_reserve_mib: 0,
            kv: KvCache::Fp8,
            kv_resident: 0,
            expert_cache: ExpertCache::Auto,
            vram_reserve_mib: 512,
            ram_reserve_mib: 1024,
            resident_experts: false,
            parallel: 1,
            slot_full_context: false,
            ple_io: None,
            tuning: Default::default(),
        };
        // La reserva peer mínima verificada es 128 MiB (aunque `gpu: auto`).
        profile.peer_reserve_mib = 128;
        store.create(&profile).expect("crear el perfil");
        profile.id = "perfil-dos".into();
        profile.exe_path = "D:\\Otro\\basalt.exe".into();
        store.create(&profile).expect("crear el segundo perfil");

        let (paths, warning) = collect_profile_exe_paths(&store);
        assert!(warning.is_none());
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&PathBuf::from("C:\\Basalt\\bin\\basalt.exe")));
        assert!(paths.contains(&PathBuf::from("D:\\Otro\\basalt.exe")));
    }

    #[test]
    fn un_almacen_ilegible_no_descarta_las_fuentes_restantes() {
        // Un directorio base donde la lectura falla (un archivo en lugar de
        // directorio) produce el aviso parcial sin perder candidatos.
        let tmp = TempDir::new("store-ilegible");
        let blocker = tmp.path().join("blocker");
        fs::write(&blocker, b"x").unwrap();
        let store = super::super::store::ProfileStore::new(blocker);
        let (paths, warning) = collect_profile_exe_paths(&store);
        assert!(paths.is_empty());
        let warning = warning.expect("debe declararse el aviso");
        assert_eq!(warning.code, "profileStoreUnavailable");
        assert_eq!(warning.source, DiscoverySource::Profile);

        // Y las demás fuentes siguen produciendo candidatos.
        let sano = tmp.path().join("sano");
        write_fake_exe(&sano);
        let report = scan_with(ScanInputs {
            known_directories: vec![sano],
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
    }

    #[test]
    fn los_directorios_conocidos_se_derivan_del_entorno_inyectado() {
        // El lector de variables es inyectable: no se depende del equipo.
        // T1.7A: además de las raíces de entorno, la raíz documentada del
        // Terminal de Strata (`LOCALAPPDATA\Strata\terminal`: el barrido
        // genérico no alcanza la profundidad de sus carpetas por versión).
        let directories = known_directories_from(|variable| match variable {
            "LOCALAPPDATA" => Some("C:\\Users\\algo\\AppData\\Local".to_string()),
            "PROGRAMFILES" => Some("C:\\Program Files".to_string()),
            "PROGRAMFILES(X86)" => None,
            _ => None,
        });
        assert_eq!(
            directories,
            vec![
                PathBuf::from("C:\\Users\\algo\\AppData\\Local"),
                PathBuf::from("C:\\Program Files"),
                PathBuf::from("C:\\Users\\algo\\AppData\\Local\\Strata\\terminal"),
            ]
        );
        // Variables vacías, relativas o de red: fuera (también la raíz de
        // Strata: sin `LOCALAPPDATA` válido no se añade ninguna).
        let directories = known_directories_from(|variable| match variable {
            "LOCALAPPDATA" => Some("  ".to_string()),
            "PROGRAMFILES" => Some("relativa".to_string()),
            "PROGRAMFILES(X86)" => Some("\\\\servidor\\share".to_string()),
            _ => None,
        });
        assert!(directories.is_empty());
        // LOCALAPPDATA de red: las raíces de entorno y la de Strata quedan
        // fuera (mismo filtro en ambas).
        let directories = known_directories_from(|variable| match variable {
            "LOCALAPPDATA" => Some("\\\\servidor\\share".to_string()),
            _ => None,
        });
        assert!(directories.is_empty());
    }

    // ── Instalaciones externas de Strata (T1.7A): SOLO LECTURA ─────────

    /// Árbol FICTICIO de instalaciones externas de Strata bajo `local`
    /// (LOCALAPPDATA ficticio): el Terminal (`Strata\terminal\<versión>\bin\
    /// strata.cmd`) con su junction `current`, y la aplicación oficial
    /// (`Programs\Strata\Strata.exe`, disposición NSIS currentUser).
    fn write_strata_external_tree(local: &Path) -> PathBuf {
        let terminal = local.join("Strata").join("terminal");
        let version_dir = terminal.join("0.2.29");
        fs::create_dir_all(version_dir.join("bin")).expect("crear la versión del Terminal");
        let launcher = version_dir.join("bin").join("strata.cmd");
        fs::write(&launcher, b"@echo off\r\n").expect("escribir el lanzador ficticio");
        // La junction `current` del Terminal apunta a la versión instalada:
        // el escaneo NO desciende por puntos de reanálisis (sin duplicados).
        create_junction(&terminal.join("current"), &version_dir);
        // Aplicación oficial (instalador NSIS con currentUser): cubre la
        // convención genérica `<id>.exe` sin mayúsculas/minúsculas.
        let app_dir = local.join("Programs").join("Strata");
        fs::create_dir_all(&app_dir).expect("crear la carpeta de la app oficial");
        let app_exe = app_dir.join("Strata.exe");
        fs::write(&app_exe, b"ficticio").expect("escribir la app oficial ficticia");
        launcher
    }

    #[test]
    fn descubre_instalaciones_externas_de_strata_sin_tocar_nada() {
        // Árboles FICTICIOS: Terminal por versión (la raíz documentada
        // `Strata\terminal` hace alcanzable su profundidad), la aplicación
        // oficial, y la junction `current` (omitida: punto de reanálisis, sin
        // duplicados). SOLO LECTURA: el escaneo no modifica nada.
        let tmp = TempDir::new("strata-ext");
        let local = tmp.path().join("local");
        let launcher = write_strata_external_tree(&local);
        let app_exe = local.join("Programs").join("Strata").join("Strata.exe");

        // Raíces conocidas TAL CUAL las deriva producción del entorno
        // (`known_directories_from`: LOCALAPPDATA + la raíz documentada del
        // Terminal `Strata\terminal`, que hace alcanzable la profundidad del
        // lanzador `bin\strata.cmd`).
        let known = known_directories_from(|variable| match variable {
            "LOCALAPPDATA" => Some(local.to_string_lossy().into_owned()),
            _ => None,
        });
        let report = scan_with(ScanInputs {
            known_directories: known,
            ..Default::default()
        });
        assert_eq!(
            report.installations.len(),
            2,
            "Terminal + aplicación oficial (la junction no duplica): {:?}",
            report.installations
        );

        // El Terminal: lanzador `strata.cmd` localizado (nombre declarado por
        // el manifiesto), versión INFERIDA del directorio por versión (candidato
        // de nombre, nunca prueba definitiva) y procedencia de directorio
        // conocido. Identificador derivado (`det-…`: ajeno a la app).
        let terminal = report
            .installations
            .iter()
            .find(|installation| installation.exe_path == launcher)
            .expect("el Terminal del árbol ficticio se detecta");
        assert_eq!(terminal.engine_id.as_str(), "strata");
        assert_eq!(terminal.source, DiscoverySource::KnownDirectory);
        assert_eq!(terminal.version.as_deref(), Some("0.2.29"));
        assert_eq!(terminal.version_basis, VersionBasis::Inferred);
        assert!(
            terminal.id.starts_with("det-"),
            "instalación externa: identificador derivado, no de la app: {}",
            terminal.id
        );

        // La aplicación oficial: convención `<id>.exe` sin mayúsculas/
        // minúsculas (`Strata.exe`).
        let official = report
            .installations
            .iter()
            .find(|installation| installation.exe_path == app_exe)
            .expect("la aplicación oficial se detecta");
        assert_eq!(official.engine_id.as_str(), "strata");
        assert_eq!(official.source, DiscoverySource::KnownDirectory);
        assert!(
            official.version.is_none(),
            "sin dato de versión: no se inventa"
        );

        // NINGUNA ruta atraviesa la junction `current`.
        for installation in &report.installations {
            assert!(
                !installation.exe_path.to_string_lossy().contains("current"),
                "la junction no aporta rutas: {}",
                installation.exe_path.display()
            );
        }

        // SOLO LECTURA: el árbol ficticio queda INTACTO (contenido y
        // junction).
        assert_eq!(
            fs::read(&launcher).expect("el lanzador sigue legible"),
            b"@echo off\r\n"
        );
        let junction = local.join("Strata").join("terminal").join("current");
        assert!(
            junction.symlink_metadata().is_ok(),
            "la junction sigue existiendo"
        );
    }

    #[test]
    fn un_recibo_de_la_app_para_strata_se_reporta_igual() {
        // El recibo de una instalación de la app para Strata (entrypoint
        // `bin/strata.cmd`) se reporta por la vía de siempre: identificador
        // del recibo, versión con base REAL. Los lanzadores declarados por
        // manifiesto NO cambian esta vía.
        let tmp = TempDir::new("strata-app-recibo");
        let root = tmp.path().join("engines");
        let exe = write_app_installation(
            &root,
            "strata",
            "0.2.29",
            "bin/strata.cmd",
            "app-strata-0123456789abcdef",
            true,
        );

        let report = scan_with(ScanInputs {
            app_installation_root: Some(root),
            ..Default::default()
        });
        assert_eq!(report.installations.len(), 1);
        let installation = &report.installations[0];
        assert_eq!(installation.source, DiscoverySource::AppInstallation);
        assert_eq!(installation.engine_id.as_str(), "strata");
        assert_eq!(installation.exe_path, exe);
        assert_eq!(installation.version.as_deref(), Some("0.2.29"));
        assert_eq!(installation.version_basis, VersionBasis::Known);
        assert_eq!(installation.id, "app-strata-0123456789abcdef");
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    }

    // ── Instalaciones creadas por la app (T1.5A) ───────────────────────

    /// Crea una instalación de la app con recibo bajo `root`:
    /// `<root>/<motor>/<versión>/` + recibo + entrypoint (si `with_exe`).
    /// Devuelve la ruta del ejecutable tal cual la construyó el recibo.
    fn write_app_installation(
        root: &Path,
        engine_id: &str,
        version: &str,
        entrypoint: &str,
        installation_id: &str,
        with_exe: bool,
    ) -> PathBuf {
        use crate::engines::install::{
            RECEIPT_FILE_NAME, RECEIPT_SCHEMA_VERSION, StoredReceipt, installation_dir,
        };
        let dir = installation_dir(root, engine_id, version);
        let exe = dir.join(entrypoint);
        fs::create_dir_all(&dir).expect("crear la instalación");
        if with_exe {
            let parent = exe.parent().expect("el entrypoint tiene directorio");
            fs::create_dir_all(parent).expect("crear el directorio del entrypoint");
            fs::write(&exe, b"contenido ficticio").expect("escribir el ejecutable");
        }
        let receipt = StoredReceipt {
            schema_version: RECEIPT_SCHEMA_VERSION,
            engine_id: engine_id.to_string(),
            version: version.to_string(),
            installation_id: installation_id.to_string(),
            install_dir: dir.to_string_lossy().into_owned(),
            entrypoint: entrypoint.to_string(),
            source_owner: "jestest".to_string(),
            source_repo: "motortest".to_string(),
            release_id: 5,
            release_tag: format!("v{version}"),
            asset_id: 853_000_000,
            asset_name: format!("{engine_id}-v{version}-windows-x64.zip"),
            digest: format!("sha256:{}", "0".repeat(64)),
            size_bytes: 1024,
            companions: Vec::new(),
            installed_at_ms: 1_700_000_000_000,
        };
        fs::write(
            dir.join(RECEIPT_FILE_NAME),
            serde_json::to_vec_pretty(&receipt).expect("serializar"),
        )
        .expect("escribir el recibo");
        exe
    }

    #[test]
    fn las_instalaciones_de_la_app_se_reportan_con_version_verificada() {
        let tmp = TempDir::new("app-install");
        let root = tmp.path().join("engines");
        let exe = write_app_installation(
            &root,
            "basalt",
            "0.7.2",
            "bin/basalt.exe",
            "app-basalt-0123456789abcdef",
            true,
        );

        let report = scan_with(ScanInputs {
            app_installation_root: Some(root),
            ..Default::default()
        });

        assert_eq!(report.installations.len(), 1);
        let installation = &report.installations[0];
        assert_eq!(installation.source, DiscoverySource::AppInstallation);
        assert_eq!(installation.engine_id.as_str(), "basalt");
        assert_eq!(installation.exe_path, exe);
        // Versión con base REAL: el recibo registra un paquete con digest
        // verificado por el instalador.
        assert_eq!(installation.version.as_deref(), Some("0.7.2"));
        assert_eq!(installation.version_basis, VersionBasis::Known);
        // El identificador es el del recibo (el que consume la desinstalación).
        assert_eq!(installation.id, "app-basalt-0123456789abcdef");
        assert_eq!(
            installation.verification,
            super::super::registry::InstallationVerification::ExeExists
        );
        assert!(
            report.warnings.is_empty(),
            "sin avisos: {:?}",
            report.warnings
        );
    }

    #[test]
    fn una_instalacion_de_la_app_gana_a_un_perfil_con_la_misma_ruta() {
        let tmp = TempDir::new("app-install-dedup");
        let root = tmp.path().join("engines");
        let exe = write_app_installation(
            &root,
            "basalt",
            "0.7.2",
            "bin/basalt.exe",
            "app-basalt-0123456789abcdef",
            true,
        );

        // Un perfil guardado apunta al MISMO ejecutable de la instalación de
        // la app: la deduplicación por identidad de ruta conserva la primera
        // procedencia (la instalación de la app, con versión Known y el
        // identificador del recibo).
        let report = scan_with(ScanInputs {
            profile_exe_paths: vec![exe],
            app_installation_root: Some(root),
            ..Default::default()
        });

        assert_eq!(report.installations.len(), 1);
        let installation = &report.installations[0];
        assert_eq!(installation.source, DiscoverySource::AppInstallation);
        assert_eq!(installation.version_basis, VersionBasis::Known);
        assert_eq!(installation.id, "app-basalt-0123456789abcdef");
    }

    #[test]
    fn un_recibo_corrupto_en_la_raiz_de_la_app_viaja_como_aviso() {
        let tmp = TempDir::new("app-install-corrupt");
        let root = tmp.path().join("engines");
        // Instalación válida.
        write_app_installation(
            &root,
            "basalt",
            "0.7.2",
            "bin/basalt.exe",
            "app-basalt-0123456789abcdef",
            true,
        );
        // Recibo de esquema desconocido: aviso declarado, se omite (no
        // descarta la instalación válida).
        let bad_dir = crate::engines::install::installation_dir(&root, "basalt", "0.8.0");
        fs::create_dir_all(&bad_dir).expect("crear la instalación");
        fs::write(
            bad_dir.join(crate::engines::install::RECEIPT_FILE_NAME),
            br#"{"schemaVersion": 99}"#,
        )
        .expect("escribir el recibo");

        let report = scan_with(ScanInputs {
            app_installation_root: Some(root),
            ..Default::default()
        });

        assert_eq!(
            report.installations.len(),
            1,
            "la instalación válida se reporta"
        );
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0].source, DiscoverySource::AppInstallation);
        assert_eq!(report.warnings[0].code, "receiptInvalid");
    }

    #[test]
    fn un_recibo_de_un_motor_no_anunciado_se_declara_y_se_omite() {
        let tmp = TempDir::new("app-install-unknown-engine");
        let root = tmp.path().join("engines");
        // «motor-prueba» cumple la política de identificadores pero NO está
        // en el registro de motores: no se anuncia como instalable.
        write_app_installation(
            &root,
            "motor-prueba",
            "1.0.0",
            "bin/motor.exe",
            "app-motor-prueba-0123456789abcdef",
            true,
        );

        let report = scan_with(ScanInputs {
            app_installation_root: Some(root),
            ..Default::default()
        });

        assert!(report.installations.is_empty());
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0].source, DiscoverySource::AppInstallation);
        assert_eq!(report.warnings[0].code, "engineNotRegistered");
    }

    #[test]
    fn una_instalacion_de_la_app_con_el_ejecutable_desaparecido_se_reporta() {
        let tmp = TempDir::new("app-install-missing-exe");
        let root = tmp.path().join("engines");
        // Recibo SIN ejecutable (borrado parcial): la instalación se
        // reporta con el estado del archivo declarado (nunca se oculta).
        write_app_installation(
            &root,
            "basalt",
            "0.7.2",
            "bin/basalt.exe",
            "app-basalt-0123456789abcdef",
            false,
        );

        let report = scan_with(ScanInputs {
            app_installation_root: Some(root),
            ..Default::default()
        });

        assert_eq!(report.installations.len(), 1);
        assert_eq!(
            report.installations[0].verification,
            super::super::registry::InstallationVerification::ExeMissing
        );
        assert_eq!(report.installations[0].version_basis, VersionBasis::Known);
    }

    // ── Golden del contrato IPC (T3b, 4b-3/4b-4) ──────────────────────

    /// El informe REAL de `engine_installations_scan`: un escaneo de un árbol
    /// de prueba, con los avisos de ensamblaje delante como hace el comando.
    /// Solo se sustituye lo que cambia en cada ejecución: la carpeta temporal,
    /// la hora, el hash de las rutas y el mensaje del sistema operativo.
    #[test]
    fn engine_installations_scan_deja_un_golden_para_el_contrato_ipc() {
        let tmp = TempDir::new("golden");
        let engines = tmp.path().join("engines");
        write_app_installation(
            &engines,
            "basalt",
            "0.7.2",
            "bin/basalt.exe",
            "app-basalt-0123456789abcdef",
            true,
        );
        // Recibo de un motor que el registro no anuncia: aviso.
        write_app_installation(
            &engines,
            "motor-prueba",
            "1.0.0",
            "bin/motor.exe",
            "app-motor-prueba-0123456789abcdef",
            true,
        );
        let known = tmp.path().join("conocidos");
        write_fake_exe(&known.join("basalt-v0.5.7"));
        let not_a_directory = tmp.path().join("archivo.txt");
        fs::write(&not_a_directory, b"x").expect("escribir el archivo");
        let os_error = fs::read_dir(&not_a_directory)
            .expect_err("un archivo no se puede listar")
            .to_string();

        let mut warnings = Vec::new();
        let mut requested = vec![
            String::new(),
            "carpeta\\relativa".to_string(),
            "\\\\servidor\\motores".to_string(),
            not_a_directory.to_string_lossy().into_owned(),
        ];
        // Uno más del límite: aviso de carpetas de sobra.
        requested.extend((0..MAX_USER_DIRECTORIES).map(|n| {
            tmp.path()
                .join(format!("no-existe-{n}"))
                .to_string_lossy()
                .into_owned()
        }));
        let user_directories = validate_user_directories(&requested, &mut warnings);

        let mut report = scan_with(ScanInputs {
            profile_exe_paths: vec![
                tmp.path().join("borrado").join("basalt.exe"),
                tmp.path().join("otro").join("programa.exe"),
                PathBuf::from("\\\\servidor\\motores\\basalt.exe"),
            ],
            known_directories: vec![known],
            user_directories,
            app_installation_root: Some(engines),
            ..Default::default()
        });
        warnings.append(&mut report.warnings);
        report.warnings = warnings;
        report.scanned_at_ms = 1_700_000_000_000;
        for (index, installation) in report.installations.iter_mut().enumerate() {
            if installation.id.starts_with("det-") {
                installation.id = format!("det-basalt-{index:016x}");
            }
        }

        assert_eq!(report.installations.len(), 3);
        assert_eq!(
            codes(&report.warnings),
            [
                "invalidUserDirectory",
                "invalidUserDirectory",
                "networkDirectorySkipped",
                "tooManyUserDirectories",
                "engineNotRegistered",
                "exeNameNotRecognized",
                "outsideScope",
                "directoryUnreadable",
            ]
        );
        crate::engines::golden::assert_golden_replacing(
            "engine_installations_scan",
            &report,
            &[
                (&tmp.path().to_string_lossy(), "C:\\ficticio"),
                (&os_error, "system error (os error 267)"),
            ],
        );
    }
}
