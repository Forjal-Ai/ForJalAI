//! Strata (T1.7A): conocimiento verificado del segundo motor funcional.
//!
//! Módulo de CONOCIMIENTO: hechos documentados de Strata + funciones puras
//! sobre ellos (URL del canal de actualizaciones, argumentos de los comandos
//! documentados, rutas del runtime incluido, mensajes llanos por código de
//! salida, marcador de preparación y raíces de descubrimiento externo). No
//! lanza procesos, no toca la red, no lee el sistema real: lo componen
//! `install` (verificación post-extracción), `prepare` (preparación del
//! motor), `discovery` (raíces y nombres) y `adapter` (frontera del contrato).
//!
//! # Fuentes (verificadas de solo lectura el 2026-12-12)
//!
//! - Repositorio oficial `Niko1221/Strata`: README.md, docs/INSTALL.md,
//!   docs/TERMINAL_LAUNCH.md, docs/AMD_HIP.md, docs/OLDER_GPUS.md,
//!   docs/TROUBLESHOOTING.md y tools/packaging/UPDATES.md.
//! - `install.ps1` de la release v0.2.29 (verificación post-extracción:
//!   `strata update --check --no-engine --feed <carpeta>`; disposición de
//!   carpetas `%LOCALAPPDATA%\Strata\terminal\<versión>`).
//! - Feed firmado `strata-feed.json` de la release v0.2.29 (cifras citadas en
//!   el manifiesto `strata.json`).
//! - `terminal/bin/strata.cmd` del repositorio (lanzador documentado: runtime
//!   incluido `<root>\python\python.exe` + aislamiento `PYTHONNOUSERSITE=1` /
//!   `PYTHONHOME=` / `PYTHONPATH=` + `PYTHONUTF8=1` + `%PY% "%ROOT%\strata.py" %*`).
//!
//! # Por qué la app lanza el intérprete incluido (y no `strata.cmd`)
//!
//! La capa de procesos (`processes::task`) PROHÍBE `cmd /c` (argumentos como
//! vector separado, sin shell: ver su cabecera) y `CreateProcessW` con
//! `lpApplicationName` explícito no puede lanzar un `.cmd` directamente. El
//! lanzador documentado `strata.cmd`, en su ruta del runtime incluido, hace
//! exactamente esto: `%ROOT%\python\python.exe %ROOT%\strata.py %*` con
//! `PYTHONUTF8=1` y sin filtraciones del usuario (`PYTHONNOUSERSITE=1` ya lo
//! fija el entorno saneado compartido; `PYTHONHOME`/`PYTHONPATH` NO están en
//! la lista permitida y por tanto se excluyen). La app lanza ese intérprete
//! con ese script: el comando documentado (`strata update …`) se conserva, y
//! el desvío del lanzador queda declarado aquí y en docs/ARCHITECTURE.md.
//!
//! # Corrección T1.7B (evidencia de ejecución real, 2026-12-12)
//!
//! - **El vector reproduce `strata.cmd` EXACTAMENTE**: el script de entrada
//!   (`<raíz>\strata.py`) es SIEMPRE el primer argumento tras el intérprete
//!   (la descarga lo omitía y CPython respondía «can't open file» con código
//!   2 — mal leído como «argparse»—). Entorno: [`launch_environment`] (saneado
//!   + `PYTHONUTF8=1` + `PROGRAMFILES`/`PROGRAMW6432` que NVML necesita; ver
//!   [`inherited_system_path_env`]). Carpeta de trabajo: la raíz de la
//!   instalación (`strata.cmd` no la cambia: la hereda del llamante).
//! - **Hand-over al Control más nuevo (descubierto en ejecución real)**: el
//!   Terminal instalado (0.1.77) traspasa la línea de mando al Control nuevo
//!   (`%LOCALAPPDATA%\Strata\components\control\<versión>` más nuevo, 0.1.78
//!   en esta máquina) como proceso HIJO (`strata_cli/handover.py`:
//!   `subprocess.call` con `STRATA_HANDOVER=1`). El hijo HEREDA los conductos
//!   (sus eventos jsonl llegan a la captura del supervisor) y HEREDA el Job
//!   Object. Consecuencia para la sonda de disponibilidad: el evento `ready`
//!   lleva el PID del HIJO (`os.getpid()` del Control que sirve), no el del
//!   proceso gestionado —ver [`super::strata_serve`].
//!
//! # Comandos documentados (los únicos que la app ejecuta)
//!
//! - Verificación post-extracciÓn (reproducida de `install.ps1`):
//!   `strata update --check --no-engine --feed <carpeta>` — comprueba el canal
//!   firmado de la release SIN descargar el motor.
//! - Preparación del motor (docs/INSTALL.md + tools/packaging/UPDATES.md):
//!   `strata update` — descarga el motor para la GPU de este equipo, lo
//!   verifica, lo arranca de prueba (solo `--version` si no hay modelo
//!   instalado) y cambia al nuevo; NUNCA arranca un modelo.
//!
//! Códigos de salida de `strata update` (UPDATES.md): 0 hecho o nada que
//! hacer, 5 rechazado (firma, hash, degradación, clave no confiable,
//! adquisición prohibida), 6 fallido con la versión anterior en uso (red,
//! arranque de prueba), 7 hay un motor sirviendo, 130 detenido.

#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Identificador estable del motor Strata (misma política que Basalt:
/// literal validado por las pruebas de este módulo y del registro).
pub const ENGINE_ID: &str = "strata";

/// Entrypoint documentado del paquete Windows (Terminal): lanzador de lotes.
/// El manifiesto (`strata.json`) también lo declara; la instalación verifica
/// su existencia en la carga extraída.
pub const ENTRYPOINT_WINDOWS: &str = "bin/strata.cmd";

/// Nombre del lanzador del Terminal para el descubrimiento externo: las
/// carpetas por versión `%LOCALAPPDATA%\Strata\terminal\<versión>` contienen
/// `bin\strata.cmd` (disposición documentada de `install.ps1`).
pub const TERMINAL_LAUNCHER_NAME: &str = "strata.cmd";

/// Ejecutable de la aplicación oficial de escritorio (NSIS, modo usuario
/// actual: `%LOCALAPPDATA%\Programs\Strata\Strata.exe`). La convención
/// genérica de descubrimiento `<id>.exe` ya lo cubre SIN mayúsculas/
/// minúsculas (`strata.exe`); se declara aquí como conocimiento documentado.
pub const OFFICIAL_APP_EXE_NAME: &str = "Strata.exe";

/// Runtime incluido del paquete Terminal (ruta relativa a la raíz de la
/// instalación): CPython privado que trae el archive
/// (`terminal/bin/strata.cmd`: «<root>\python\python.exe  the private runtime
/// shipped in the terminal archive»).
pub const BUNDLED_PYTHON_REL: &str = "python/python.exe";

/// Script de entrada de Strata (ruta relativa a la raíz de la instalación):
/// el lanzador ejecuta `%PY% "%ROOT%\strata.py" %*`.
pub const STRATA_SCRIPT_REL: &str = "strata.py";

/// Nombre del marcador de preparación completa (raíz de la instalación).
/// Mismo patrón que el marcador de la venv de Basalt
/// (`.workbench-provisioned.json`): archivo propio de la app, con nombre que
/// Strata no usa nunca.
pub const MARKER_FILE_NAME: &str = ".workbench-strata-prepared.json";

/// Versión de esquema del marcador de preparación (mismo patrón que el de
/// Basalt: un esquema desconocido invalida el marcador, nunca se interpreta).
pub const MARKER_SCHEMA_VERSION: u32 = 1;

/// Tope de lectura del marcador (archivo propio de la app, pequeño: acota la
/// lectura como el `MAX_TEXT_FILE_BYTES` de las comprobaciones de
/// dependencias).
pub const MAX_MARKER_BYTES: u64 = 4096;

/// Plazos de la VERIFICACIÓN post-extracción (el canal firmado de la
/// release): plazo TOTAL acotado (la comprobación es rápida: consultar el
/// canal + verificar la firma, sin descargar el motor) e inactividad
/// acotada. PROVISIONALES Y DECLARADOS (mismo criterio que
/// `prepare::PrepareTimeouts`: se revisarán con las ejecuciones reales).
pub const FEED_CHECK_TIMEOUT_SECS: u64 = 120;
pub const FEED_CHECK_INACTIVITY_SECS: u64 = 60;

/// Plazos de la PREPARACIÓN del motor (`strata update`): SIN tope total (la
/// descarga legítima del motor depende de la red y de su tamaño —mismo
/// criterio que `pip install` en T1.5B—) y plazo de INACTIVIDAD: sin salida
/// en ningún conducto durante este plazo se aborta (la descarga reporta
/// progreso y reinicia el plazo). PROVISIONALES Y DECLARADOS.
pub const UPDATE_INACTIVITY_SECS: u64 = 300;

/// Epoch ms (misma fuente que el resto de módulos).
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Canal de actualizaciones (URL de la carpeta de la release)
// ---------------------------------------------------------------------------

/// Dirección de la carpeta de una release del repositorio oficial:
/// `https://github.com/<owner>/<repo>/releases/download/<tag>`. El feed
/// firmado vive en esa carpeta como asset plano (`strata-feed.json`:
/// UPDATES.md — «The feed is hosted as the files of a GitHub release … the
/// installers, `strata update` and the app updater» usan la carpeta).
///
/// `None` = segmento inválido (fail-closed: con owner/repo/tag no válidos no
/// se construye ninguna URL — los segmentos del repo cumplen la política
/// GitHub del registro; el tag se rechaza con caracteres fuera de un
/// componente de ruta conservador).
pub fn release_feed_url(owner: &str, repo: &str, tag: &str) -> Option<String> {
    if !crate::engines::registry::is_github_segment(owner)
        || !crate::engines::registry::is_github_segment(repo)
    {
        return None;
    }
    if !is_release_tag(tag) {
        return None;
    }
    Some(format!(
        "https://github.com/{owner}/{repo}/releases/download/{tag}"
    ))
}

/// Tag de release como componente de ruta conservador: no vacío, ≤128
/// caracteres, solo alfanuméricos ASCII y `.`, `-`, `_` (nada de `/`, `\`,
/// espacios ni caracteres de control: el tag viaja dentro de una URL). Los
/// puntos sueltos son legales (`v0.2.29`, `v0.2.0-beta`) pero `..` NO: un
/// segmento de recorrido de directorio en una URL se normaliza y apuntaría a
/// otra carpeta. Tampoco un tag de solo puntos.
fn is_release_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 128
        && !tag.contains("..")
        && !tag.chars().all(|c| c == '.')
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
}

/// Argumentos del comando de VERIFICACIÓN post-extracción (reproducido de
/// `install.ps1` de la release v0.2.29): `update --check --no-engine --feed
/// <carpeta>`. Comprueba el canal firmado de la release con el Terminal
/// recién extraído SIN descargar el motor.
pub fn feed_check_args(feed_url: &str) -> Vec<String> {
    vec![
        "update".to_string(),
        "--check".to_string(),
        "--no-engine".to_string(),
        "--feed".to_string(),
        feed_url.to_string(),
    ]
}

/// Argumentos del comando de PREPARACIÓN del motor (docs/INSTALL.md,
/// sección Updating; tools/packaging/UPDATES.md, sección Commands):
/// `update`. Descarga el motor para la GPU de este equipo desde el canal
/// por defecto del proyecto, lo verifica, lo arranca de prueba (solo
/// `--version` si no hay modelo instalado) y cambia al nuevo; nunca arranca
/// un modelo.
pub fn update_args() -> Vec<String> {
    vec!["update".to_string()]
}

// ---------------------------------------------------------------------------
// Runtime incluido del paquete Terminal
// ---------------------------------------------------------------------------

/// Rutas del runtime incluido desde la raíz de la instalación:
/// `(intérprete, script)`. El paquete trae su propio CPython
/// (`python\python.exe`) y el script de entrada (`strata.py`) en la raíz
/// (disposición de `terminal/bin/strata.cmd` y del archive del Terminal).
/// Las rutas se derivan componente a componente de las constantes
/// documentadas (separadores nativos de la plataforma, sin barras mixtas).
pub fn runtime_paths(install_root: &Path) -> (PathBuf, PathBuf) {
    let python = BUNDLED_PYTHON_REL
        .split('/')
        .fold(install_root.to_path_buf(), |path, part| path.join(part));
    let script = STRATA_SCRIPT_REL
        .split('/')
        .fold(install_root.to_path_buf(), |path, part| path.join(part));
    (python, script)
}

/// ¿El runtime incluido está completo (intérprete y script, ambos archivos)?
/// Comprobación de solo lectura de metadatos (NUNCA se ejecuta nada): una
/// instalación sin el runtime incluido no puede ejecutarse (el propio
/// lanzador documentado lo declara: «This archive carries its own runtime in
/// python\: it is missing from this install»).
pub fn runtime_present(install_root: &Path) -> bool {
    let (python, script) = runtime_paths(install_root);
    std::fs::metadata(&python).is_ok_and(|m| m.is_file())
        && std::fs::metadata(&script).is_ok_and(|m| m.is_file())
}

/// Variables de entorno extra para el hijo (las mismas que el lanzador
/// documentado fija para la ruta del runtime incluido): `PYTHONUTF8=1`
/// (texto UTF-8, no la code page de Windows: carpetas con caracteres no
/// ASCII intactos — issue #3202 citado en el lanzador). El aislamiento
/// (`PYTHONNOUSERSITE=1`) ya lo fija el entorno saneado compartido de la
/// preparación; `PYTHONHOME`/`PYTHONPATH` NO están en la lista permitida del
/// entorno saneado y por tanto quedan excluidos (sin filtraciones del
/// usuario, misma intención que el lanzador).
pub fn runtime_env() -> Vec<(String, String)> {
    vec![("PYTHONUTF8".to_string(), "1".to_string())]
}

/// Variables estándar de Windows que el entorno saneado compartido OMITÍO por
/// no estar en su lista permitida y que los hijos de Strata necesitan
/// heredar: `PROGRAMFILES` y `PROGRAMW6432`. EVIDENCIA DE EJECUCIÓN REAL
/// (2026-12-12, esta máquina): el setup de Strata comprueba las GPUs con
/// `nvidia-smi` (NVML) y NVML responde «Failed to initialize NVML: Unknown
/// Error» sin ninguna de las dos variables (comprobado una a una: con
/// `PROGRAMFILES` sola y con `PROGRAMW6432` sola funciona; sin ninguna
/// falla). `strata.cmd` NO las fija: las HEREDA del entorno del usuario; el
/// entorno saneado de la app las quitaba y la descarga de Strata rechazaba
/// el equipo («no NVIDIA GPU found»). Se conservan SOLO si existen en el
/// entorno heredado (nunca se inventa un valor) y SOLO para los hijos de
/// Strata: el entorno del camino de Basalt NO cambia.
pub fn inherited_system_path_env() -> Vec<(String, String)> {
    let mut kept = Vec::new();
    for name in ["PROGRAMFILES", "PROGRAMW6432"] {
        if let Ok(value) = std::env::var(name) {
            kept.push((name.to_string(), value));
        }
    }
    kept
}

/// Entorno COMPLETO del hijo de Strata (una sola fuente para los cuatro
/// lanzamientos documentados: verificación post-extracción, preparación del
/// motor, descarga de modelos y arranque del servicio): el entorno saneado
/// compartido + el `PYTHONUTF8=1` del lanzador documentado + las variables
/// estándar de Windows que [`inherited_system_path_env`] conserva. Equivale
/// a lo que el hijo vería bajo `strata.cmd` en su ruta del runtime incluido
/// (aislamiento Python + las variables de sistema que el lanzador hereda).
pub fn launch_environment() -> Vec<(String, String)> {
    let mut env = crate::engines::prepare::sanitized_environment();
    env.extend(runtime_env());
    env.extend(inherited_system_path_env());
    env
}

// ---------------------------------------------------------------------------
// Mensajes llanos por código de salida (UPDATES.md)
// ---------------------------------------------------------------------------

/// Frase LLANA (modo Sencillo) del rechazo documentado de `strata update`:
/// código 5 (firma/integridad del canal o clave no confiable) y 6 (red,
/// disco o arranque de prueba; la versión anterior sigue en uso).
/// `None` = código sin mensaje documentado específico (el llamante compone
/// uno genérico con el código: nunca se inventa un diagnóstico).
pub fn update_exit_failure(exit_code: u32) -> Option<UiText> {
    match exit_code {
        5 => Some(UiText::new("strata.update.rejected")),
        6 => Some(UiText::new("strata.update.failed")),
        7 => Some(UiText::new("strata.update.modelRunning")),
        130 => Some(UiText::new("strata.update.interrupted")),
        _ => None,
    }
}

/// Frase LLANA del rechazo de la VERIFICACIÓN post-extracción (mismo mapa de
/// códigos de salida que `update`; el contexto es la verificación del canal
/// de la release, no la descarga del motor).
pub fn feed_check_exit_failure(exit_code: u32) -> Option<UiText> {
    match exit_code {
        5 => Some(UiText::new("strata.feed.rejected")),
        6 => Some(UiText::new("strata.feed.unavailable")),
        7 => Some(UiText::new("strata.feed.modelRunning")),
        130 => Some(UiText::new("strata.feed.interrupted")),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Marcador de preparación completa (raíz de la instalación)
// ---------------------------------------------------------------------------

/// Marcador de preparación completa del motor (archivo propio de la app en la
/// raíz de la instalación): registra QUE la preparación (`strata update`)
/// terminó con éxito y CUÁNDO. Mismo patrón que el marcador de la venv de
/// Basalt: solo se escribe al final de todo con éxito; un esquema
/// desconocido o un resultado distinto de éxito lo invalidan (nunca se
/// interpreta a medias). La versión del motor y la procedencia del paquete ya
/// las registra el recibo de instalación (no se duplica conocimiento).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataPreparedMarker {
    /// Versión de esquema (debe ser [`MARKER_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// Epoch ms de la preparación completada (fecha).
    pub prepared_at_ms: u64,
    /// Código de salida del actualizador que terminó con éxito (solo se
    /// escribe «0»: el marcador solo se escribe si la preparación pasó).
    pub update_exit_code: u32,
}

/// Ruta del marcador en la raíz de la instalación.
pub fn marker_path(install_root: &Path) -> PathBuf {
    install_root.join(MARKER_FILE_NAME)
}

/// Lee y VALIDA el marcador de preparación. `None` = sin marcador o marcador
/// inválido (esquema desconocido, resultado distinto de éxito, archivo
/// ilegible o demasiado grande): una instalación de la app sin marcador
/// válido no está preparada (la preparación la rehace).
pub fn read_marker(install_root: &Path) -> Option<StrataPreparedMarker> {
    let path = marker_path(install_root);
    let metadata = std::fs::metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_MARKER_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let marker: StrataPreparedMarker = serde_json::from_str(&text).ok()?;
    if marker.schema_version != MARKER_SCHEMA_VERSION || marker.update_exit_code != 0 {
        return None;
    }
    Some(marker)
}

/// Escribe el marcador de preparación completa (al final de TODO con éxito).
/// El llamante mapea el fallo de almacenamiento a su tipo de error (este
/// módulo es conocimiento puro: no depende de los errores de preparación).
pub fn write_marker(install_root: &Path, prepared_at_ms: u64) -> std::io::Result<()> {
    let marker = StrataPreparedMarker {
        schema_version: MARKER_SCHEMA_VERSION,
        prepared_at_ms,
        update_exit_code: 0,
    };
    let text = serde_json::to_string_pretty(&marker)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
    std::fs::write(marker_path(install_root), text)
}

// ---------------------------------------------------------------------------
// Descubrimiento externo (solo lectura: instalaciones ajenas a la app)
// ---------------------------------------------------------------------------

/// Raíces documentadas de instalaciones EXTERNAS del Terminal de Strata en
/// Windows: `%LOCALAPPDATA%\Strata\terminal` (carpetas por versión
/// `terminal\<versión>\bin\strata.cmd` + la junction `current`, que el
/// descubrimiento omite por ser punto de reanálisis).
///
/// ¿Por qué una raíz dedicada? El barrido genérico desde `LOCALAPPDATA`
/// alcanza `Programs\Strata\Strata.exe` (aplicación oficial: profundidad 2)
/// pero NO `Strata\terminal\<versión>\bin\strata.cmd` (profundidad 4 >
/// `MAX_SCAN_DEPTH`); esta raíz dedicada pone el lanzador al alcance. La
/// aplicación oficial NO necesita raíz dedicada (la convención genérica
/// `<id>.exe` la cubre sin mayúsculas/minúsculas).
///
/// Solo lectura: el descubrimiento NUNCA modifica estas carpetas (son datos
/// de Strata, ajenos a la app). `None` de `LOCALAPPDATA` (o ruta no
/// absoluta) = sin raíz (se omite en silencio: el caso normal). Linux/macOS:
/// carpetas documentadas (`~/.local/share/strata`…), SIN escanear en esta
/// tarea (declarado en docs/ARCHITECTURE.md).
pub fn external_roots(get: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let Some(local) = get("LOCALAPPDATA") else {
        return roots;
    };
    let trimmed = local.trim();
    if trimmed.is_empty() {
        return roots;
    }
    let local = PathBuf::from(trimmed);
    if !local.is_absolute() {
        return roots;
    }
    roots.push(local.join("Strata").join("terminal"));
    roots
}

// ---------------------------------------------------------------------------
// Capacidades declaradas
// ---------------------------------------------------------------------------

/// Capacidades de Strata: TODAS `Unknown` (estado honesto). Strata sirve una
/// API compatible con OpenAI (documentado: el endpoint local por defecto es
/// `http://127.0.0.1:8080` y las herramientas de coding se conectan a ella —
/// docs/INSTALL.md, docs/AI_SETUP.md), pero la app NO ha verificado NINGÚN
/// comportamiento de Strata en esta fase: no lo lanza, no le consulta modelos
/// ni inferencia (eso llega en T1.7B: el asistente «Configurar y arrancar»
/// aún no lo ofrece). Sin verificación no se afirma capacidad alguna.
pub fn strata_capabilities() -> crate::engines::registry::EngineCapabilities {
    crate::engines::registry::EngineCapabilities::unknown()
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("strata.update.rejected", &[]),
    UiCode::new("strata.update.failed", &[]),
    UiCode::new("strata.update.modelRunning", &[]),
    UiCode::new("strata.update.interrupted", &[]),
    UiCode::new("strata.feed.rejected", &[]),
    UiCode::new("strata.feed.unavailable", &[]),
    UiCode::new("strata.feed.modelRunning", &[]),
    UiCode::new("strata.feed.interrupted", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    // -- URL del canal de la release ---------------------------------------

    #[test]
    fn la_url_del_canal_se_construye_desde_la_fuente_oficial() {
        assert_eq!(
            release_feed_url("Niko1221", "Strata", "v0.2.29"),
            Some("https://github.com/Niko1221/Strata/releases/download/v0.2.29".to_string())
        );
    }

    #[test]
    fn la_url_del_canal_rechaza_segmentos_invalidos() {
        // Owner/repo: política GitHub del registro (nada de barras, espacios,
        // vacío ni no-ASCII).
        assert_eq!(release_feed_url("", "Strata", "v0.2.29"), None);
        assert_eq!(release_feed_url("Niko1221", "", "v0.2.29"), None);
        assert_eq!(release_feed_url("ni/ko", "Strata", "v0.2.29"), None);
        assert_eq!(release_feed_url("Niko1221", "Str ata", "v0.2.29"), None);
        // Tag: componente de ruta conservador.
        assert_eq!(release_feed_url("Niko1221", "Strata", ""), None);
        assert_eq!(release_feed_url("Niko1221", "Strata", "v0.2/29"), None);
        assert_eq!(release_feed_url("Niko1221", "Strata", ".."), None);
        assert_eq!(release_feed_url("Niko1221", "Strata", "v0.2 29"), None);
        // Tags reales publicados (verificados de solo lectura el 2026-12-12).
        assert!(release_feed_url("Niko1221", "Strata", "v0.2.0-beta").is_some());
        assert!(release_feed_url("Niko1221", "Strata", "v0.1.9").is_some());
    }

    // -- Comandos documentados ----------------------------------------------

    #[test]
    fn los_argumentos_reproducen_los_comandos_documentados() {
        // install.ps1 de la release v0.2.29: `strata update --check --no-engine --feed <carpeta>`.
        assert_eq!(
            feed_check_args("https://github.com/Niko1221/Strata/releases/download/v0.2.29"),
            vec![
                "update",
                "--check",
                "--no-engine",
                "--feed",
                "https://github.com/Niko1221/Strata/releases/download/v0.2.29"
            ]
        );
        // INSTALL.md (Updating) + UPDATES.md (Commands): `strata update`.
        assert_eq!(update_args(), vec!["update"]);
    }

    // -- Runtime incluido ----------------------------------------------------

    #[test]
    fn el_runtime_incluido_se_deriva_de_la_raiz_de_instalacion() {
        let root = Path::new("C:\\datos\\engines\\strata\\0.2.29");
        let (python, script) = runtime_paths(root);
        assert_eq!(python, root.join("python").join("python.exe"));
        assert_eq!(script, root.join("strata.py"));
        // Sin instalación: ni intérprete ni script.
        assert!(!runtime_present(root));
    }

    #[test]
    fn el_entorno_del_hijo_lleva_utf8_sin_filtraciones() {
        assert_eq!(
            runtime_env(),
            vec![("PYTHONUTF8".to_string(), "1".to_string())]
        );
    }

    /// El entorno completo del hijo de Strata (T1.7B corrección): saneado +
    /// UTF-8 del lanzador + las variables estándar de Windows que NVML
    /// necesita (evidencia de ejecución real 2026-12-12: sin
    /// `PROGRAMFILES`/`PROGRAMW6432` nvidia-smi falla con «Failed to
    /// initialize NVML» y el setup de Strata rechaza el equipo).
    #[test]
    fn el_entorno_de_lanzamiento_conserva_las_variables_de_sistema() {
        let env = launch_environment();
        let names: Vec<&str> = env.iter().map(|(n, _)| n.as_str()).collect();
        // El UTF-8 del lanzador y el aislamiento Python.
        assert!(env.contains(&("PYTHONUTF8".to_string(), "1".to_string())));
        assert!(env.contains(&("PYTHONNOUSERSITE".to_string(), "1".to_string())));
        // Sin filtraciones del usuario.
        for forbidden in ["PYTHONHOME", "PYTHONPATH", "PYTHONSTARTUP"] {
            assert!(
                !names.contains(&forbidden),
                "no debe filtrarse la variable {forbidden}"
            );
        }
        // Las variables estándar de Windows que NVML necesita: conservadas
        // SOLO si existen en el entorno heredado (nunca inventadas).
        for name in ["PROGRAMFILES", "PROGRAMW6432"] {
            let inherited = std::env::var(name).ok();
            let in_env = env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
            assert_eq!(
                in_env, inherited,
                "{name} debe viajar tal cual el entorno heredado"
            );
        }
        // Sin duplicados de nombre (el bloque de CreateProcessW exige
        // ambigüedad cero): un nombre no puede repetirse.
        let mut seen: Vec<&str> = Vec::new();
        for name in &names {
            assert!(!seen.contains(name), "nombre de variable duplicado: {name}");
            seen.push(name);
        }
    }

    // -- Mensajes llanos por código de salida --------------------------------

    #[test]
    fn cada_codigo_documentado_tiene_su_frase_llana() {
        // UPDATES.md: 0 hecho, 5 rechazado, 6 fallido, 7 sirviendo, 130 detenido.
        for code in [5, 6, 7, 130] {
            assert!(
                update_exit_failure(code).is_some(),
                "el código {code} documentado debe tener frase"
            );
        }
        for code in [5, 6, 7, 130] {
            assert!(
                feed_check_exit_failure(code).is_some(),
                "el código {code} documentado debe tener frase"
            );
        }
        // 0 (éxito) y códigos sin documentar: None (el llamante compone el genérico).
        assert!(update_exit_failure(0).is_none());
        assert!(update_exit_failure(42).is_none());
        assert!(feed_check_exit_failure(0).is_none());
        assert!(feed_check_exit_failure(42).is_none());
        // Las frases del contexto de VERIFICACIÓN dicen «no se instaló nada».
        assert!(
            feed_check_exit_failure(5)
                .expect("frase")
                .has("strata.feed.rejected")
        );
        // Las frases llanas no llevan jerga prohibida en modo Sencillo.
        for phrase in [5, 6, 7, 130]
            .iter()
            .filter_map(|c| update_exit_failure(*c))
        {
            // T3b 4b-4 (D6 A): las frases están en el diccionario, y que no
            // lleven esa jerga («Terminal», «feed», «SHA», «HIP», «venv»,
            // «pip») lo comprueba backend.test.ts en los dos idiomas.
            assert!(phrase.code.starts_with("strata.update."), "{phrase}");
        }
    }

    // -- Marcador de preparación ---------------------------------------------

    #[test]
    fn el_marcador_se_escribe_y_se_valida_solo_con_exito() {
        let dir = std::env::temp_dir().join(format!(
            "lawa-strata-marker-{:x}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("crear el directorio temporal");
        // Sin marcador: no preparado.
        assert!(read_marker(&dir).is_none());
        // Escritura + lectura válida.
        write_marker(&dir, 1_700_000_000_000).expect("escribir el marcador");
        let marker = read_marker(&dir).expect("marcador válido");
        assert_eq!(marker.schema_version, MARKER_SCHEMA_VERSION);
        assert_eq!(marker.prepared_at_ms, 1_700_000_000_000);
        assert_eq!(marker.update_exit_code, 0);
        // El archivo vive en la raíz con el nombre propio de la app.
        assert!(marker_path(&dir).ends_with(".workbench-strata-prepared.json"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn un_marcador_invalido_se_declara_no_preparado() {
        let dir = std::env::temp_dir().join(format!(
            "lawa-strata-marker-bad-{:x}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("crear el directorio temporal");
        // Esquema desconocido.
        std::fs::write(
            marker_path(&dir),
            r#"{"schemaVersion":99,"preparedAtMs":1,"updateExitCode":0}"#,
        )
        .expect("escribir");
        assert!(read_marker(&dir).is_none());
        // Resultado distinto de éxito (no debería existir, pero se invalida).
        std::fs::write(
            marker_path(&dir),
            r#"{"schemaVersion":1,"preparedAtMs":1,"updateExitCode":5}"#,
        )
        .expect("escribir");
        assert!(read_marker(&dir).is_none());
        // JSON inválido.
        std::fs::write(marker_path(&dir), "no-es-json").expect("escribir");
        assert!(read_marker(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // -- Raíces de descubrimiento externo ------------------------------------

    #[test]
    fn las_raices_externas_salen_de_localappdata() {
        let env = |name: &str| match name {
            "LOCALAPPDATA" => Some("C:\\Users\\algo\\AppData\\Local".to_string()),
            _ => None,
        };
        assert_eq!(
            external_roots(env),
            vec![PathBuf::from(
                "C:\\Users\\algo\\AppData\\Local\\Strata\\terminal"
            )]
        );
        // Sin LOCALAPPDATA o con ruta no absoluta: sin raíz (se omite).
        assert!(external_roots(|_| None).is_empty());
        assert!(
            external_roots(|name| if name == "LOCALAPPDATA" {
                Some("relativo".to_string())
            } else {
                None
            })
            .is_empty()
        );
        assert!(
            external_roots(|name| if name == "LOCALAPPDATA" {
                Some("   ".to_string())
            } else {
                None
            })
            .is_empty()
        );
    }

    // -- Conocimiento declarado ----------------------------------------------

    #[test]
    fn el_identificador_y_los_nombres_documentados_son_estables() {
        assert_eq!(ENGINE_ID, "strata");
        assert!(crate::engines::registry::EngineId::parse(ENGINE_ID).is_ok());
        assert_eq!(ENTRYPOINT_WINDOWS, "bin/strata.cmd");
        assert_eq!(TERMINAL_LAUNCHER_NAME, "strata.cmd");
        assert_eq!(OFFICIAL_APP_EXE_NAME, "Strata.exe");
        // Capacidades: todo Unknown (la app no ha verificado Strata en T1.7A).
        assert_eq!(
            strata_capabilities(),
            crate::engines::registry::EngineCapabilities::unknown()
        );
    }
}
