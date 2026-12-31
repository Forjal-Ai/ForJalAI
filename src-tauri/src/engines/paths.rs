//! Verificación de rutas seleccionadas por el usuario (Fase 2.1E.1A).
//!
//! Comprueba hechos del sistema de archivos sobre **una ruta dada**: existencia
//! y tipo de archivo, más una comprobación básica de compatibilidad por
//! extensión. Reglas estrictas del módulo:
//! - **Nunca ejecuta** el binario ni el script de una ruta para validarla.
//! - **Nunca recorre** directorios ni discos: solo `metadata` de la ruta.
//! - No afirma compatibilidad de un modelo por el hecho de existir: eso lo
//!   valida el motor al cargarlo; aquí la extensión fuera de lo esperado es un
//!   aviso, igual que en [`super::config::validate`].
//! - Una ruta vacía no produce hallazgos: la presencia obligatoria la decide
//!   la validación lógica de `config.rs`, no la comprobación en disco.

use std::path::Path;

use serde::Serialize;

use super::config::{ValidationIssue, detect_python};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Extensión esperada (sin punto, en minúsculas) para el ejecutable del motor
/// y para el intérprete Python en Windows.
const EXE_EXTENSION: &str = "exe";
/// Extensión esperada para los archivos de modelo de Basalt.
const MODEL_EXTENSION: &str = "basalt";

/// Comprueba una ruta de archivo dada en el disco (sin ejecutar nada).
///
/// `kind` identifica el tipo de ruta y debe ser uno de `exe`, `model` o
/// `python`, que fijan el campo y los códigos de hallazgo. Devuelve los
/// hallazgos asociados al campo correspondiente del perfil (vacío si la ruta
/// es correcta o está vacía; la vaciedad la reporta la validación lógica).
pub fn check_file(kind: &str, path: &Path) -> Vec<ValidationIssue> {
    let text = path.as_os_str().to_string_lossy();
    if text.trim().is_empty() {
        return Vec::new();
    }
    let field = match kind {
        "exe" => "exePath",
        "model" => "modelPath",
        "python" => "pythonPath",
        _ => return Vec::new(),
    };
    let mut issues = Vec::new();
    match std::fs::metadata(path) {
        Err(_) => issues.push(ValidationIssue {
            field: field.to_string(),
            code: format!("{field}Missing"),
            message: UiText::new("profile.path.missing").text("path", text.to_string()),
            severity: super::config::Severity::Error,
        }),
        Ok(metadata) => {
            if !metadata.is_file() {
                issues.push(ValidationIssue {
                    field: field.to_string(),
                    code: format!("{field}NotFile"),
                    message: UiText::new("profile.path.notFile").text("path", text.to_string()),
                    severity: super::config::Severity::Error,
                });
            }
        }
    }
    // Compatibilidad básica por extensión (aviso, no error: la validez real la
    // decide el motor). Se omite si ya se declaró que no existe: el mensaje de
    // la extensión no aporta nada sobre una ruta inexistente.
    if issues.is_empty() {
        let expected = match kind {
            "model" => MODEL_EXTENSION,
            _ => EXE_EXTENSION,
        };
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        if extension.as_deref() != Some(expected) {
            let (code, message) = match kind {
                "model" => (
                    "modelPathExtension",
                    UiText::new("profile.path.modelExtension")
                        .text("path", text.to_string())
                        .text("extension", MODEL_EXTENSION.to_string()),
                ),
                "python" => (
                    "pythonPathExtension",
                    UiText::new("profile.path.pythonExtension")
                        .text("extension", EXE_EXTENSION.to_string())
                        .text("path", text.to_string()),
                ),
                _ => (
                    "exePathExtension",
                    UiText::new("profile.path.engineExtension")
                        .text("extension", EXE_EXTENSION.to_string())
                        .text("path", text.to_string()),
                ),
            };
            issues.push(ValidationIssue {
                field: field.to_string(),
                code: code.to_string(),
                message,
                severity: super::config::Severity::Warning,
            });
        }
    }
    issues
}

/// Comprueba las tres rutas del perfil en una sola llamada. Las vacías se
/// omiten (la obligatoriedad la decide la validación lógica).
pub fn check_paths(
    exe_path: &Path,
    model_path: &Path,
    python_path: Option<&Path>,
) -> Vec<ValidationIssue> {
    let mut issues = check_file("exe", exe_path);
    issues.extend(check_file("model", model_path));
    if let Some(python) = python_path {
        issues.extend(check_file("python", python));
    }
    issues
}

/// Resultado de autodetección de Python junto a la instalación del motor.
///
/// `detected` significa que pudieron derivarse candidatos relativos al exe
/// (ver [`super::config::python_candidates`]); `path` es el primero de ellos
/// que **existe** en disco, o el candidato documentado si ninguno existe;
/// `exists` afirma que `path` es un archivo real. La app no inventa
/// instalaciones: si no existe, la UI debe pedir la ruta a mano.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonDetection {
    /// La ruta de autodetección pudo derivarse del exe (requiere dos niveles
    /// de carpeta por encima del ejecutable).
    pub detected: bool,
    /// Ruta derivada, presente solo si `detected`.
    pub path: Option<String>,
    /// true solo si el archivo existe y es un archivo (comprobado en disco).
    pub exists: bool,
}

/// Autodetección del Python verificado en BASALT_CAPABILITIES.md, reutilizando
/// [`detect_python`] de `config.rs` (candidatos documentado + alternativo).
/// Comprueba existencia en disco sin ejecutar el intérprete.
pub fn detect_python_status(exe_path: &Path) -> PythonDetection {
    match detect_python(exe_path) {
        Some(path) => {
            let exists = std::fs::metadata(&path).is_ok_and(|metadata| metadata.is_file());
            PythonDetection {
                detected: true,
                path: Some(path.to_string_lossy().into_owned()),
                exists,
            }
        }
        None => PythonDetection {
            detected: false,
            path: None,
            exists: false,
        },
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("profile.path.missing", &[("path", ParamKind::Text)]),
    UiCode::new("profile.path.notFile", &[("path", ParamKind::Text)]),
    UiCode::new(
        "profile.path.modelExtension",
        &[("path", ParamKind::Text), ("extension", ParamKind::Text)],
    ),
    UiCode::new(
        "profile.path.pythonExtension",
        &[("extension", ParamKind::Text), ("path", ParamKind::Text)],
    ),
    UiCode::new(
        "profile.path.engineExtension",
        &[("extension", ParamKind::Text), ("path", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("lawa-paths-{tag}-{:x}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn codes(issues: &[ValidationIssue]) -> Vec<String> {
        issues.iter().map(|i| i.code.clone()).collect()
    }

    #[test]
    fn ruta_vacia_no_produce_hallazgos() {
        assert!(check_file("exe", Path::new("")).is_empty());
        assert!(check_file("model", Path::new("   ")).is_empty());
        assert!(check_file("python", Path::new("")).is_empty());
    }

    #[test]
    fn tipo_desconocido_no_produce_hallazgos() {
        assert!(check_file("inventado", Path::new("C:\\algo.exe")).is_empty());
    }

    #[test]
    fn inexistente_es_error_con_codigo_del_campo() {
        let missing = TempDir::new("missing").path.join("no-existe.exe");
        let issues = check_file("exe", &missing);
        assert_eq!(codes(&issues), vec!["exePathMissing".to_string()]);
        assert_eq!(issues[0].field, "exePath");
        assert_eq!(issues[0].severity, super::super::config::Severity::Error);

        let issues = check_file("model", &missing);
        assert_eq!(codes(&issues), vec!["modelPathMissing".to_string()]);

        let issues = check_file("python", &missing);
        assert_eq!(codes(&issues), vec!["pythonPathMissing".to_string()]);
    }

    #[test]
    fn directorio_no_es_un_archivo() {
        let tmp = TempDir::new("dir");
        let issues = check_file("exe", &tmp.path);
        assert_eq!(codes(&issues), vec!["exePathNotFile".to_string()]);
        assert_eq!(issues[0].severity, super::super::config::Severity::Error);
    }

    #[test]
    fn archivo_correcto_no_produce_hallazgos() {
        let tmp = TempDir::new("ok");
        let exe = tmp.path.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();
        assert!(check_file("exe", &exe).is_empty());

        let model = tmp.path.join("modelo.BASALT");
        fs::write(&model, b"x").unwrap();
        assert!(
            check_file("model", &model).is_empty(),
            "la extensión se compara en minúsculas"
        );
    }

    #[test]
    fn extension_inesperada_es_aviso_no_error() {
        let tmp = TempDir::new("ext");
        let gguf = tmp.path.join("modelo.gguf");
        fs::write(&gguf, b"x").unwrap();
        let issues = check_file("model", &gguf);
        assert_eq!(codes(&issues), vec!["modelPathExtension".to_string()]);
        assert_eq!(issues[0].severity, super::super::config::Severity::Warning);

        let txt = tmp.path.join("nota.txt");
        fs::write(&txt, b"x").unwrap();
        let issues = check_file("exe", &txt);
        assert_eq!(codes(&issues), vec!["exePathExtension".to_string()]);

        let issues = check_file("python", &txt);
        assert_eq!(codes(&issues), vec!["pythonPathExtension".to_string()]);
    }

    #[test]
    fn ruta_inexistente_no_duplica_con_la_extension() {
        // Sobre una ruta inexistente solo debe haber el error de existencia.
        let tmp = TempDir::new("solo-missing");
        let missing = tmp.path.join("falta.gguf");
        let issues = check_file("model", &missing);
        assert_eq!(codes(&issues), vec!["modelPathMissing".to_string()]);
    }

    #[test]
    fn check_paths_agrupa_los_tres_campos() {
        let tmp = TempDir::new("group");
        let exe = tmp.path.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();
        let model = tmp.path.join("modelo.txt");
        fs::write(&model, b"x").unwrap();

        let issues = check_paths(&exe, &model, None);
        assert_eq!(codes(&issues), vec!["modelPathExtension".to_string()]);

        let missing_python = tmp.path.join("sin-python.exe");
        let issues = check_paths(&exe, &model, Some(&missing_python));
        assert_eq!(
            codes(&issues),
            vec![
                "modelPathExtension".to_string(),
                "pythonPathMissing".to_string()
            ]
        );
    }

    #[test]
    fn autodeteccion_derivada_y_existencia_real() {
        // La derivación es la verificada en BASALT_CAPABILITIES.md; la
        // existencia se afirma solo si el archivo existe realmente.
        let status = detect_python_status(Path::new("C:\\Basalt\\bin\\basalt.exe"));
        assert!(status.detected);
        let path = status.path.clone().expect("ruta derivada");
        assert_eq!(path, "C:\\Basalt\\.venv\\Scripts\\python.exe");
        assert_eq!(status.exists, std::fs::metadata(&path).is_ok());

        // Con un exe «virtual», la ruta derivada no existe: se declara, nunca
        // se inventa una instalación.
        assert!(!status.exists);
    }

    #[test]
    fn exe_demasiado_profundo_no_permite_autodetectar() {
        let status = detect_python_status(Path::new("basalt.exe"));
        assert!(!status.detected);
        assert_eq!(status.path, None);
        assert!(!status.exists);
    }

    #[test]
    fn autodeteccion_coincide_con_instalacion_real_en_disco() {
        // Con un árbol ficticio montado en temporal, la ruta derivada existe y
        // `exists` debe ser true: la comprobación se hace de verdad en disco.
        let tmp = TempDir::new("detect-real");
        let venv = tmp.path.join(".venv").join("Scripts");
        fs::create_dir_all(&venv).unwrap();
        let exe_dir = tmp.path.join("bin");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();
        let python = venv.join("python.exe");
        fs::write(&python, b"py").unwrap();

        let status = detect_python_status(&exe);
        assert!(status.detected);
        assert_eq!(status.path.unwrap(), python.to_string_lossy());
        assert!(status.exists, "python.exe existe en el árbol montado");
    }

    #[test]
    fn autodeteccion_encuentra_la_venv_junto_al_exe() {
        // Instalación alternativa: sin venv en la raíz, debe elegirse la que
        // vive junto al ejecutable, y `exists` debe afirmarse.
        let tmp = TempDir::new("detect-sibling");
        let exe_dir = tmp.path.join("bin");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();
        let venv = exe_dir.join(".venv").join("Scripts");
        fs::create_dir_all(&venv).unwrap();
        let python = venv.join("python.exe");
        fs::write(&python, b"py").unwrap();

        let status = detect_python_status(&exe);
        assert!(status.detected);
        assert!(status.exists, "la venv alternativa existe en disco");
        assert_eq!(status.path.unwrap(), python.to_string_lossy());
    }

    #[test]
    fn sin_venv_se_reporta_el_candidato_con_exists_falso() {
        // Sin ninguna venv: la UI informa dónde se esperaba y pide escribirla
        // a mano; nunca se inventa una ruta distinta.
        let tmp = TempDir::new("detect-none");
        let exe_dir = tmp.path.join("bin");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();

        let status = detect_python_status(&exe);
        assert!(status.detected);
        assert!(!status.exists);
        assert_eq!(
            status.path.unwrap(),
            tmp.path.join(".venv").join("Scripts").join("python.exe")
        );
    }

    #[test]
    fn autodeteccion_con_rutas_que_llevan_espacios() {
        // Instalación con espacios en todas las componentes: la derivación y
        // la comprobación en disco deben funcionar igual.
        let tmp = TempDir::new("detect-spaces");
        let root = tmp
            .path
            .join("Instalacion con espacios")
            .join("Basalt v0.5.7");
        let exe_dir = root.join("bin");
        fs::create_dir_all(&exe_dir).unwrap();
        let exe = exe_dir.join("basalt.exe");
        fs::write(&exe, b"MZ").unwrap();
        let venv = root.join(".venv").join("Scripts");
        fs::create_dir_all(&venv).unwrap();
        let python = venv.join("python.exe");
        fs::write(&python, b"py").unwrap();

        let status = detect_python_status(&exe);
        assert!(status.detected);
        assert!(status.exists);
        assert_eq!(status.path.unwrap(), python.to_string_lossy());
    }
}
