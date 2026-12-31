//! Sondeo de dependencias del EQUIPO (T1.4C): Python base y rutas de
//! bibliotecas. Independiente del motor: obtiene HECHOS (candidatos
//! encontrados, exclusiones declaradas, directorios de búsqueda), no los
//! evalúa contra ningún manifiesto —eso lo hace
//! [`crate::engines::dependencies`].
//!
//! Todo es lectura de archivos y del entorno del proceso:
//! - **PROHIBIDO ejecutar** `python`, `py`, `pip`, `where`, PowerShell o
//!   cualquier otro programa para averiguar versiones o rutas (la versión de
//!   Python solo se afirma con evidencia de archivo: la DLL `python3XY.dll`
//!   junto al ejecutable en Windows; el nombre `python3.X` en Unix).
//! - **No se lee el registro de Windows** (decisión de T1.4C: fuera de
//!   alcance; si algún día hiciera falta, se justificaría por separado).
//! - Se reutiliza el ámbito endurecido de T1.2
//!   ([`crate::engines::scope`]): solo rutas absolutas locales, sin UNC ni
//!   unidades remotas, omitiendo puntos de reanálisis.
//!
//! Límites acotados (mismo espíritu que T1.2): el PATH se procesa hasta
//! [`MAX_DEPENDENCY_PATH_DIRECTORIES`] entradas (superarlas se declara en los
//! avisos del sondeo), los directorios de instalación conocidos se derivan de
//! un rango acotado de versiones y cada candidato se comprueba por nombre
//! DIRECTO (nunca se enumera un directorio del PATH completo).

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::path::{Component, Path, PathBuf};

use crate::engines::scope::is_reparse_point;
use crate::engines::system_facts::{
    ExcludedPythonCandidate, PythonBaseCandidate, PythonBaseSource,
};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Entradas del PATH procesadas por el sondeo de dependencias (mismo límite
/// que el descubrimiento de T1.2): superarlo se declara en los avisos.
pub(crate) const MAX_DEPENDENCY_PATH_DIRECTORIES: usize = 128;

/// Rango acotado de versiones menores explorado en los directorios de
/// instalación conocidos de Windows (`Python3XY`). Acotado y declarado: una
/// versión futura exige ampliar el manifiesto con su evidencia de todos modos.
const KNOWN_PYTHON_MINOR_RANGE: RangeInclusive<u8> = 7..=15;

/// Rango acotado de menores probado como evidencia de versión junto al
/// ejecutable en Windows (`python3XY.dll`).
const PYTHON_DLL_MINOR_RANGE: RangeInclusive<u8> = 0..=20;

/// Rango acotado de nombres `python3.X` probeado en el PATH de Unix.
#[cfg(unix)]
const PYTHON_UNIX_MINOR_RANGE: RangeInclusive<u8> = 1..=20;

/// Variables de entorno de las que se derivan los directorios de instalación
/// conocidos de Python (Windows). Ninguna ruta concreta del equipo es
/// requisito universal.
const PYTHON_INSTALL_ROOT_VARIABLES: [&str; 3] =
    ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)"];

/// Directorios de instalación conocidos de Python derivados del entorno
/// (T1.4C). Solo Windows: `%LOCALAPPDATA%\Programs\Python\Python3XY\`,
/// `%PROGRAMFILES%\Python3XY\` (y sus equivalentes en
/// `PROGRAMFILES(X86)`) y, del instalador nuevo de python.org, que es el que
/// se ofrece ahora, `%LOCALAPPDATA%\Python\pythoncore-3.XY-64\`. Ese no se
/// pone en el PATH: lo que deja allí son accesos sin la DLL.
/// En Linux/macOS el candidato es `python3.X` en el
/// PATH (sin directorios de instalación conocidos derivados del entorno).
pub fn known_python_install_dirs(get: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut directories: Vec<PathBuf> = Vec::new();
        for variable in PYTHON_INSTALL_ROOT_VARIABLES {
            let Some(value) = get(variable) else { continue };
            let trimmed = value.trim();
            if trimmed.is_empty() {
                continue;
            }
            let root = PathBuf::from(trimmed);
            // Ámbito endurecido de T1.2: absolutas y no de red (el resto lo
            // filtrará la comprobación de candidatos).
            if !root.is_absolute() || crate::engines::scope::is_unc(&root) {
                continue;
            }
            for minor in KNOWN_PYTHON_MINOR_RANGE {
                let folder = format!("Python3{minor}");
                // Instalación por usuario: %ROOT%\Programs\Python\Python3XY\.
                push_unique(
                    &mut directories,
                    root.join("Programs").join("Python").join(&folder),
                );
                // El instalador nuevo, siempre por usuario.
                if variable == "LOCALAPPDATA" {
                    let folder = format!("pythoncore-3.{minor}-64");
                    push_unique(&mut directories, root.join("Python").join(folder));
                }
                // Instalación para todos: %ROOT%\Python3XY\.
                push_unique(&mut directories, root.join(&folder));
            }
        }
        directories
    }
    #[cfg(not(windows))]
    {
        let _ = get;
        Vec::new()
    }
}

/// Directorios del PATH del proceso procesados con el límite declarado +
/// `true` si se superó (el aviso lo agrega el sondeo).
pub(crate) fn machine_path_directories() -> (Vec<PathBuf>, bool) {
    crate::engines::discovery::parse_path_entries(
        &std::env::var("PATH").unwrap_or_default(),
        MAX_DEPENDENCY_PATH_DIRECTORIES,
    )
}

/// Candidatos de Python base del equipo (T1.4C) + exclusiones declaradas.
///
/// - **Windows**: `python.exe` por nombre DIRECTO en cada directorio de
///   instalación conocido y en cada entrada del PATH (como T1.2: nunca se
///   enumera un directorio del PATH). La versión solo se afirma con la DLL
///   `python3XY.dll` junto al ejecutable.
/// - **Unix**: `python3.X` por nombre en cada entrada del PATH; el nombre es
///   la evidencia de archivo de la versión.
/// - **Exclusiones declaradas** (nunca en silencio): alias de la Microsoft
///   Store (cualquier componente `WindowsApps` en la ruta), puntos de
///   reanálisis y archivos de 0 bytes.
/// - Deduplicación por ruta (la primera gana: los directorios conocidos se
///   procesan antes que el PATH).
pub fn probe_python_base(
    path_directories: &[PathBuf],
    known_directories: &[PathBuf],
) -> (Vec<PythonBaseCandidate>, Vec<ExcludedPythonCandidate>) {
    let mut candidates: Vec<PythonBaseCandidate> = Vec::new();
    let mut excluded: Vec<ExcludedPythonCandidate> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // 1. Directorios de instalación conocidos (solo Windows).
    #[cfg(windows)]
    for directory in known_directories {
        consider_windows_exe(
            &directory.join("python.exe"),
            PythonBaseSource::KnownDirectory,
            &mut candidates,
            &mut excluded,
            &mut seen,
        );
    }

    // 2. PATH: nombre directo por plataforma.
    #[cfg(windows)]
    for directory in path_directories {
        consider_windows_exe(
            &directory.join("python.exe"),
            PythonBaseSource::Path,
            &mut candidates,
            &mut excluded,
            &mut seen,
        );
    }
    #[cfg(unix)]
    for directory in path_directories {
        for minor in PYTHON_UNIX_MINOR_RANGE {
            let exe = directory.join(format!("python3.{minor}"));
            // En Unix los enlaces simbólicos son la forma normal de instalar
            // Python (Homebrew, distros): `metadata` sigue el enlace y afirma
            // el archivo real. Sin evidencia de nombre, sin candidato.
            if std::fs::metadata(&exe).is_ok_and(|metadata| metadata.is_file()) {
                let key = dedup_key(&exe);
                if seen.insert(key) {
                    candidates.push(PythonBaseCandidate {
                        exe_path: exe.to_string_lossy().into_owned(),
                        source: PythonBaseSource::Path,
                        version: Some(format!("3.{minor}")),
                        version_evidence: Some(
                            UiText::new("probe.python.unixName").int("minor", minor),
                        ),
                    });
                }
            }
        }
    }

    (candidates, excluded)
}

/// Clasifica y (si procede) registra el candidato `python.exe` de Windows en
/// un directorio dado. Las exclusiones se DECLARAN con su motivo.
#[cfg(windows)]
fn consider_windows_exe(
    exe: &Path,
    source: PythonBaseSource,
    candidates: &mut Vec<PythonBaseCandidate>,
    excluded: &mut Vec<ExcludedPythonCandidate>,
    seen: &mut HashSet<String>,
) {
    // Alias de la Microsoft Store: cualquier componente `WindowsApps` en la
    // ruta (el alias de ejecución es un reanudador, no un intérprete).
    if exe.components().any(|component| {
        matches!(component, Component::Normal(name) if name.eq_ignore_ascii_case("WindowsApps"))
    }) {
        excluded.push(ExcludedPythonCandidate {
            exe_path: exe.to_string_lossy().into_owned(),
            reason: UiText::new("probe.python.storeAlias"),
        });
        return;
    }
    match std::fs::symlink_metadata(exe) {
        // No existe: no es candidato (como T1.2, no se declara la ausencia
        // de un nombre que simplemente no está).
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => excluded.push(ExcludedPythonCandidate {
            exe_path: exe.to_string_lossy().into_owned(),
            reason: UiText::new("probe.python.stateUnknown").text("error", error.to_string()),
        }),
        Ok(metadata) if is_reparse_point(&metadata) => excluded.push(ExcludedPythonCandidate {
            exe_path: exe.to_string_lossy().into_owned(),
            reason: UiText::new("probe.python.reparsePoint"),
        }),
        Ok(metadata) if metadata.len() == 0 => excluded.push(ExcludedPythonCandidate {
            exe_path: exe.to_string_lossy().into_owned(),
            reason: UiText::new("probe.python.emptyFile"),
        }),
        Ok(metadata) if !metadata.is_file() => excluded.push(ExcludedPythonCandidate {
            exe_path: exe.to_string_lossy().into_owned(),
            reason: UiText::new("probe.python.notAFile"),
        }),
        Ok(_) => {
            let key = dedup_key(exe);
            if !seen.insert(key) {
                return; // ya considerado (mismo ejecutable desde otra fuente).
            }
            let (version, version_evidence) = match windows_python_version(exe) {
                Some((version, evidence)) => (Some(version), Some(evidence)),
                None => (None, None),
            };
            candidates.push(PythonBaseCandidate {
                exe_path: exe.to_string_lossy().into_owned(),
                source,
                version,
                version_evidence,
            });
        }
    }
}

/// Versión de Python con evidencia de archivo (Windows): la DLL
/// `python3XY.dll` junto al ejecutable. `None` = sin evidencia (la versión se
/// desconoce; NUNCA se ejecuta el intérprete para averiguarla).
#[cfg(windows)]
fn windows_python_version(exe: &Path) -> Option<(String, UiText)> {
    let directory = exe.parent()?;
    for minor in PYTHON_DLL_MINOR_RANGE {
        let dll = directory.join(format!("python3{minor}.dll"));
        if std::fs::metadata(&dll).is_ok_and(|metadata| metadata.is_file()) {
            return Some((
                format!("3.{minor}"),
                UiText::new("probe.python.dll").int("minor", minor),
            ));
        }
    }
    None
}

/// Directorios de búsqueda de bibliotecas compartidas del equipo (T1.4C):
/// - **Windows**: los directorios del PATH (ya procesados con límite) +
///   `%CUDA_PATH%\bin` + `%CUDA_PATH%\bin\x64` (documentación de Basalt: las
///   bibliotecas de runtime deben estar «on the library path (PATH on
///   Windows)»; `CUDA_PATH` es la convención del instalador de NVIDIA).
/// - **Linux**: `LD_LIBRARY_PATH` (separado por `:`) +
///   `/usr/local/cuda/lib64`.
/// - **macOS**: vacío (sin rutas de biblioteca conocidas declaradas; el
///   evaluador informa dónde buscó).
///
/// `path_directories` son las entradas del PATH ya procesadas por
/// [`machine_path_directories`] (con su límite declarado por el sondeo).
pub fn library_search_dirs(
    get: impl Fn(&str) -> Option<String>,
    path_directories: &[PathBuf],
) -> Vec<String> {
    let mut directories: Vec<PathBuf> = Vec::new();
    directories.extend(path_directories.iter().cloned());
    #[cfg(windows)]
    {
        if let Some(value) = get("CUDA_PATH") {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                let cuda = PathBuf::from(trimmed);
                if cuda.is_absolute() && !crate::engines::scope::is_unc(&cuda) {
                    directories.push(cuda.join("bin"));
                    directories.push(cuda.join("bin").join("x64"));
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(value) = get("LD_LIBRARY_PATH") {
            for entry in value.split(':') {
                let trimmed = entry.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let path = PathBuf::from(trimmed);
                if path.is_absolute() {
                    directories.push(path);
                }
            }
        }
        directories.push(PathBuf::from("/usr/local/cuda/lib64"));
    }
    // Deduplicación por ruta normalizada (en Windows, sin distinción de
    // mayúsculas): el orden de búsqueda es el de inserción.
    let mut seen: HashSet<String> = HashSet::new();
    let mut unique: Vec<String> = Vec::new();
    for directory in directories {
        if seen.insert(dedup_key(&directory)) {
            unique.push(directory.to_string_lossy().into_owned());
        }
    }
    unique
}

/// Clave de deduplicación de una ruta: forma léxica en minúsculas (Windows no
/// distingue mayúsculas; Unix sí, y allí la forma es tal cual).
fn dedup_key(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        text.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        text
    }
}

fn push_unique(directories: &mut Vec<PathBuf>, path: PathBuf) {
    let key = dedup_key(&path);
    if !directories
        .iter()
        .any(|existing| dedup_key(existing) == key)
    {
        directories.push(path);
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("probe.python.unixName", &[("minor", ParamKind::Int)]),
    UiCode::new("probe.python.dll", &[("minor", ParamKind::Int)]),
    UiCode::new("probe.python.storeAlias", &[]),
    UiCode::new("probe.python.stateUnknown", &[("error", ParamKind::Text)]),
    UiCode::new("probe.python.reparsePoint", &[]),
    UiCode::new("probe.python.emptyFile", &[]),
    UiCode::new("probe.python.notAFile", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba (mismo patrón que discovery y
    /// paths): los árboles de prueba son FICTICIOS, nunca del equipo real.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("lawa-sysdeps-{tag}-{:x}-{n}", std::process::id()));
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

    #[cfg(windows)]
    fn write_python_dir(dir: &Path, with_dll: Option<u8>) -> PathBuf {
        fs::create_dir_all(dir).expect("crear el directorio ficticio");
        let exe = dir.join("python.exe");
        fs::write(&exe, b"contenido ficticio").expect("escribir el ejecutable ficticio");
        if let Some(minor) = with_dll {
            fs::write(dir.join(format!("python3{minor}.dll")), b"dll ficticia")
                .expect("escribir la DLL ficticia");
        }
        exe
    }

    #[test]
    #[cfg(windows)]
    fn python_base_con_evidencia_de_dll_informa_su_version() {
        // Árbol FICTICIO: python.exe + python312.dll → versión 3.12 con su
        // evidencia de archivo (nunca se ejecuta el intérprete).
        let tmp = TempDir::new("con-dll");
        let dir = tmp.path().join("Python312");
        write_python_dir(&dir, Some(12));
        let (candidates, excluded) = probe_python_base(&[dir.clone()], &[]);
        assert!(excluded.is_empty(), "sin exclusiones: {excluded:?}");
        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].exe_path,
            dir.join("python.exe").to_string_lossy()
        );
        assert_eq!(candidates[0].source, PythonBaseSource::Path);
        assert_eq!(candidates[0].version.as_deref(), Some("3.12"));
        assert!(
            candidates[0]
                .version_evidence
                .as_ref()
                .is_some_and(|e| *e == UiText::new("probe.python.dll").int("minor", 12)),
            "la versión lleva su evidencia: {:?}",
            candidates[0].version_evidence
        );
    }

    #[test]
    #[cfg(windows)]
    fn python_base_sin_dll_deja_la_version_desconocida() {
        // python.exe SIN la DLL junto al ejecutable: versión desconocida
        // (declarada por ausencia), nunca ejecutada para averiguarla.
        let tmp = TempDir::new("sin-dll");
        let dir = tmp.path().join("raro");
        write_python_dir(&dir, None);
        let (candidates, excluded) = probe_python_base(&[dir], &[]);
        assert!(excluded.is_empty());
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].version, None);
        assert_eq!(candidates[0].version_evidence, None);
    }

    #[test]
    #[cfg(windows)]
    fn los_alias_de_la_microsoft_store_se_excluyen_y_declaran() {
        // Alias bajo WindowsApps (aunque tenga contenido): excluido y
        // declarado con su motivo.
        let tmp = TempDir::new("store");
        let alias_dir = tmp.path().join("WindowsApps");
        fs::create_dir_all(&alias_dir).unwrap();
        let alias = alias_dir.join("python.exe");
        fs::write(&alias, b"reanudador ficticio").unwrap();
        // Archivo de 0 bytes fuera de WindowsApps: también excluido y
        // declarado (alias de la Store u otro reanudador).
        let empty_dir = tmp.path().join("vacio");
        fs::create_dir_all(&empty_dir).unwrap();
        let empty = empty_dir.join("python.exe");
        fs::write(&empty, b"").unwrap();
        // Control: instalación real con DLL.
        let real_dir = tmp.path().join("Python312");
        write_python_dir(&real_dir, Some(12));

        let (candidates, excluded) = probe_python_base(&[alias_dir, empty_dir, real_dir], &[]);
        assert_eq!(candidates.len(), 1, "solo la instalación real cuenta");
        assert_eq!(candidates[0].version.as_deref(), Some("3.12"));
        assert_eq!(excluded.len(), 2, "ambos aliases declarados: {excluded:?}");
        let reasons: Vec<&str> = excluded.iter().map(|e| e.reason.code).collect();
        assert!(
            reasons.iter().any(|r| *r == "probe.python.storeAlias"),
            "el alias de WindowsApps se declara: {reasons:?}"
        );
        assert!(
            reasons.iter().any(|r| *r == "probe.python.emptyFile"),
            "el archivo de 0 bytes se declara: {reasons:?}"
        );
    }

    #[test]
    #[cfg(windows)]
    fn los_directorios_conocidos_se_derivan_del_entorno() {
        // Entorno FICTICIO: los directorios Python3XY se derivan de
        // LOCALAPPDATA/PROGRAMFILES/PROGRAMFILES(X86) (rango acotado).
        let dirs = known_python_install_dirs(|variable| match variable {
            "LOCALAPPDATA" => Some("C:\\Users\\ficticio\\AppData\\Local".to_string()),
            "PROGRAMFILES" => Some("C:\\Program Files".to_string()),
            "PROGRAMFILES(X86)" => Some("C:\\Program Files (x86)".to_string()),
            _ => None,
        });
        assert!(dirs.contains(&PathBuf::from(
            "C:\\Users\\ficticio\\AppData\\Local\\Programs\\Python\\Python312"
        )));
        assert!(dirs.contains(&PathBuf::from("C:\\Program Files\\Python312")));
        assert!(dirs.contains(&PathBuf::from("C:\\Program Files (x86)\\Python312")));
        // El rango es acotado: no se inventan versiones fuera.
        assert!(
            !dirs
                .iter()
                .any(|d| d.to_string_lossy().contains("Python316")),
            "rango acotado declarado"
        );
        // Rutas relativas o de red: fuera (ámbito endurecido de T1.2).
        let dirs = known_python_install_dirs(|variable| match variable {
            "LOCALAPPDATA" => Some("relativa".to_string()),
            "PROGRAMFILES" => Some("\\\\servidor\\share".to_string()),
            _ => None,
        });
        assert!(dirs.is_empty());
    }

    /// El instalador nuevo de python.org: el Python de verdad está en su
    /// carpeta; en `bin`, que es lo que hay en el PATH, solo un acceso.
    #[test]
    #[cfg(windows)]
    fn se_encuentra_el_python_del_instalador_nuevo() {
        let tmp = TempDir::new("pymanager");
        let root = tmp.path().join("Python");
        let real = write_python_dir(&root.join("pythoncore-3.14-64"), Some(14));
        // El reducido, para incrustar: sin `venv`, no sirve.
        write_python_dir(&root.join("pythonembed-3.13-64"), Some(13));
        let shortcut = root.join("bin");
        write_python_dir(&shortcut, None);

        let known = known_python_install_dirs(|variable| {
            (variable == "LOCALAPPDATA").then(|| tmp.path().to_string_lossy().into_owned())
        });
        let (candidates, _) = probe_python_base(&[shortcut], &known);
        assert_eq!(candidates[0].exe_path, real.to_string_lossy());
        assert_eq!(candidates[0].version.as_deref(), Some("3.14"));
        let with_version = candidates.iter().filter(|c| c.version.is_some());
        assert_eq!(with_version.count(), 1, "{candidates:?}");
    }

    #[test]
    #[cfg(windows)]
    fn las_rutas_de_biblioteca_incluyen_path_y_cuda_path() {
        // Entorno FICTICIO: las rutas de búsqueda incluyen los directorios del
        // PATH y los de %CUDA_PATH%\bin + %CUDA_PATH%\bin\x64, deduplicadas.
        let path_dirs = vec![
            PathBuf::from("C:\\ficticio\\bin"),
            PathBuf::from("C:\\ficticio\\cuda\\bin"),
        ];
        let dirs = library_search_dirs(
            |variable| match variable {
                "CUDA_PATH" => Some("C:\\ficticio\\cuda".to_string()),
                _ => None,
            },
            &path_dirs,
        );
        assert!(dirs.contains(&"C:\\ficticio\\bin".to_string()));
        assert!(dirs.contains(&"C:\\ficticio\\cuda\\bin".to_string()));
        assert!(dirs.contains(&"C:\\ficticio\\cuda\\bin\\x64".to_string()));
        // Deduplicación: cuda\bin venía del PATH y de CUDA_PATH → una vez.
        let count = dirs
            .iter()
            .filter(|d| *d == "C:\\ficticio\\cuda\\bin")
            .count();
        assert_eq!(count, 1);
        // CUDA_PATH relativo o de red: fuera del ámbito.
        let dirs = library_search_dirs(
            |variable| match variable {
                "CUDA_PATH" => Some("relativo\\cuda".to_string()),
                _ => None,
            },
            &[],
        );
        assert!(dirs.is_empty());
    }

    #[test]
    #[cfg(windows)]
    fn la_deduplicacion_conserva_un_candidato_por_ejecutable() {
        // El mismo ejecutable desde un directorio conocido y desde el PATH:
        // UN candidato (la fuente más específica gana: conocido).
        let tmp = TempDir::new("dedup");
        let dir = tmp.path().join("Python312");
        write_python_dir(&dir, Some(12));
        let (candidates, _) = probe_python_base(&[dir.clone()], &[dir]);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].source, PythonBaseSource::KnownDirectory);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn las_rutas_de_biblioteca_linux_incluyen_ld_library_path_y_cuda() {
        let dirs = library_search_dirs(
            |variable| match variable {
                "LD_LIBRARY_PATH" => Some("/ficticio/unas:/ficticio/dos".to_string()),
                _ => None,
            },
            &[],
        );
        assert!(dirs.contains(&"/ficticio/unas".to_string()));
        assert!(dirs.contains(&"/ficticio/dos".to_string()));
        assert!(dirs.contains(&"/usr/local/cuda/lib64".to_string()));
    }

    #[test]
    #[cfg(unix)]
    fn python_base_unix_usa_el_nombre_como_evidencia() {
        // Árbol FICTICIO Unix: python3.12 en el PATH → versión 3.12 con el
        // nombre como evidencia de archivo.
        let tmp = TempDir::new("unix");
        let dir = tmp.path().join("bin");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("python3.12"), b"#!ficticio").unwrap();
        let (candidates, excluded) = probe_python_base(&[dir], &[]);
        assert!(excluded.is_empty());
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].version.as_deref(), Some("3.12"));
        assert!(
            candidates[0]
                .version_evidence
                .as_ref()
                .is_some_and(|e| *e == UiText::new("probe.python.unixName").int("minor", 12))
        );
    }
}
