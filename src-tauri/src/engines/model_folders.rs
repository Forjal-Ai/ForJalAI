//! T5 (fase 1) — Carpetas de modelos que recuerda el usuario.
//!
//! # Qué es
//!
//! Model Studio («Añadir carpeta») y Ajustes → Almacenamiento comparten una
//! lista de carpetas en las que buscar modelos, y una lista de modelos
//! «quitados de la lista». Las guarda Rust (decisión D1 de T5) en
//! `<datos de la app>/model-folders.json`, para que el inventario, el
//! asistente y el recomendador las lean sin que la interfaz reenvíe rutas.
//!
//! # Reglas
//!
//! - Solo carpetas locales del ámbito autorizado (`scope.rs`: sin red, sin
//!   rutas relativas, sin atravesar enlaces), que existan y sean carpetas.
//! - Nunca una raíz de unidad (`C:\`): «elige una carpeta concreta» (D7).
//! - Como mucho [`MAX_FOLDERS`] carpetas (la cota de la búsqueda) y
//!   [`MAX_HIDDEN`] modelos quitados.
//! - Quitar un modelo de la lista solo vale para modelos dentro de una
//!   carpeta recordada y nunca toca el archivo.
//! - Escritura atómica (temporal → `sync_all` → `rename`), como el almacén
//!   de perfiles. Un archivo dañado se declara y NO se sobrescribe: hasta
//!   que el usuario lo arregle o lo borre, las mutaciones se rechazan.
//!
//! # Límites declarados
//!
//! - Solo exclusión dentro del proceso (mutex). Dos instancias de la app a
//!   la vez podrían perder un cambio de la otra (el archivo nunca queda a
//!   medias gracias al `rename`). El almacén de perfiles sí lleva candado
//!   entre procesos; aquí se considera innecesario por el bajo riesgo.
//! - Las rutas se comparan sin distinguir mayúsculas (Windows).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Nombre del archivo dentro de los datos de la app.
pub const FILE_NAME: &str = "model-folders.json";
/// Versión del formato.
pub const SCHEMA_VERSION: u32 = 1;
/// Carpetas recordadas como mucho (la misma cota que la búsqueda).
pub const MAX_FOLDERS: usize = 16;
/// Modelos quitados de la lista como mucho.
pub const MAX_HIDDEN: usize = 256;
/// Tamaño máximo del archivo (lectura acotada).
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// Contenido del archivo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelFoldersFile {
    pub schema_version: u32,
    pub folders: Vec<String>,
    pub hidden: Vec<String>,
}

impl Default for ModelFoldersFile {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            folders: Vec::new(),
            hidden: Vec::new(),
        }
    }
}

/// Error con código estable.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFoldersError {
    /// `storeCorrupted`, `storeUnavailable`, `outOfScope`, `driveRoot`,
    /// `notAFolder`, `tooManyFolders`, `tooManyHidden`, `notInUserFolder`.
    pub code: String,
    pub message: UiText,
}

impl ModelFoldersError {
    fn new(code: &str, message: UiText) -> Self {
        Self {
            code: code.to_string(),
            message,
        }
    }
}

/// Clave de comparación de una ruta: minúsculas, `/` → `\` y sin
/// separadores finales (Windows no distingue mayúsculas).
pub fn path_key(path: &str) -> String {
    let mut key = path.trim().replace('/', "\\").to_lowercase();
    while key.len() > 3 && key.ends_with('\\') {
        key.pop();
    }
    key
}

/// ¿`child` está dentro de `folder`? (por componentes, sin mayúsculas).
pub fn is_inside(child: &str, folder: &str) -> bool {
    let child = path_key(child);
    let mut folder = path_key(folder);
    if !folder.ends_with('\\') {
        folder.push('\\');
    }
    child.starts_with(&folder)
}

/// Comprueba que una carpeta se puede recordar: ámbito, no raíz de unidad y
/// carpeta existente. Solo lectura.
pub fn validate_folder(path: &Path) -> Result<(), ModelFoldersError> {
    if let Some(block) = super::scope::scope_block(path, true) {
        return Err(ModelFoldersError::new(
            "outOfScope",
            UiText::new("modelFolders.error.outOfScope")
                .text("path", path.to_string_lossy())
                .ui("reason", block.ui_reason()),
        ));
    }
    if path.parent().is_none() {
        return Err(ModelFoldersError::new(
            "driveRoot",
            UiText::new("modelFolders.error.driveRoot").text("path", path.to_string_lossy()),
        ));
    }
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        _ => Err(ModelFoldersError::new(
            "notAFolder",
            UiText::new("modelFolders.error.notAFolder").text("path", path.to_string_lossy()),
        )),
    }
}

/// Almacén del archivo de carpetas.
#[derive(Debug)]
pub struct ModelFoldersStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl ModelFoldersStore {
    /// `path` es el archivo completo (`<datos>/model-folders.json`).
    #[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Lee el archivo. Si no existe, la lista vacía (no es un error).
    pub fn load(&self) -> Result<ModelFoldersFile, ModelFoldersError> {
        let _guard = self.guard();
        self.read()
    }

    fn read(&self) -> Result<ModelFoldersFile, ModelFoldersError> {
        let meta = match std::fs::metadata(&self.path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ModelFoldersFile::default());
            }
            Err(_) => return Err(unavailable()),
        };
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return Err(corrupted());
        }
        let raw = std::fs::read(&self.path).map_err(|_| unavailable())?;
        let file: ModelFoldersFile = serde_json::from_slice(&raw).map_err(|_| corrupted())?;
        if file.schema_version != SCHEMA_VERSION
            || file.folders.len() > MAX_FOLDERS
            || file.hidden.len() > MAX_HIDDEN
        {
            return Err(corrupted());
        }
        Ok(file)
    }

    /// Escritura atómica (mismo patrón que `store.rs`).
    fn write(&self, file: &ModelFoldersFile) -> Result<(), ModelFoldersError> {
        let bytes = serde_json::to_vec_pretty(file).map_err(|_| unavailable())?;
        let dir = self.path.parent().ok_or_else(unavailable)?;
        std::fs::create_dir_all(dir).map_err(|_| unavailable())?;
        let temp = dir.join(format!(
            ".{FILE_NAME}.{}.{}.tmp",
            std::process::id(),
            super::basalt::now_ms()
        ));
        let result = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .and_then(|mut handle| {
                handle.write_all(&bytes)?;
                handle.sync_all()
            });
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
            return Err(unavailable());
        }
        if std::fs::rename(&temp, &self.path).is_err() {
            let _ = std::fs::remove_file(&temp);
            return Err(unavailable());
        }
        Ok(())
    }

    /// Lee, aplica `change` y escribe (todo bajo el mutex).
    fn mutate(
        &self,
        change: impl FnOnce(&mut ModelFoldersFile) -> Result<bool, ModelFoldersError>,
    ) -> Result<ModelFoldersFile, ModelFoldersError> {
        let _guard = self.guard();
        let mut file = self.read()?;
        if change(&mut file)? {
            self.write(&file)?;
        }
        Ok(file)
    }

    /// Recuerda una carpeta (validada). Ya recordada: sin cambios.
    pub fn add_folder(&self, folder: &str) -> Result<ModelFoldersFile, ModelFoldersError> {
        let trimmed = folder.trim().to_string();
        validate_folder(Path::new(&trimmed))?;
        self.mutate(|file| {
            let key = path_key(&trimmed);
            if file.folders.iter().any(|f| path_key(f) == key) {
                return Ok(false);
            }
            if file.folders.len() >= MAX_FOLDERS {
                return Err(ModelFoldersError::new(
                    "tooManyFolders",
                    UiText::new("modelFolders.error.tooManyFolders").int("max", MAX_FOLDERS),
                ));
            }
            file.folders.push(trimmed.clone());
            Ok(true)
        })
    }

    /// Deja de buscar en una carpeta. Los modelos quitados de esa carpeta
    /// dejan de estar quitados (ya no se ven). No toca ningún archivo.
    pub fn remove_folder(&self, folder: &str) -> Result<ModelFoldersFile, ModelFoldersError> {
        let key = path_key(folder);
        self.mutate(|file| {
            let before = file.folders.len();
            file.folders.retain(|f| path_key(f) != key);
            if file.folders.len() == before {
                return Ok(false);
            }
            let folders = file.folders.clone();
            file.hidden
                .retain(|hidden| folders.iter().any(|f| is_inside(hidden, f)));
            Ok(true)
        })
    }

    /// Quita (o devuelve) un modelo de la lista. Quitar solo vale para un
    /// modelo dentro de una carpeta recordada. Nunca toca el archivo.
    pub fn set_hidden(
        &self,
        model_path: &str,
        hidden: bool,
    ) -> Result<ModelFoldersFile, ModelFoldersError> {
        let key = path_key(model_path);
        self.mutate(|file| {
            let listed = file.hidden.iter().any(|h| path_key(h) == key);
            if !hidden {
                if !listed {
                    return Ok(false);
                }
                file.hidden.retain(|h| path_key(h) != key);
                return Ok(true);
            }
            if listed {
                return Ok(false);
            }
            if !file.folders.iter().any(|f| is_inside(model_path, f)) {
                return Err(ModelFoldersError::new(
                    "notInUserFolder",
                    UiText::new("modelFolders.error.notInUserFolder")
                        .text("path", model_path.to_string()),
                ));
            }
            if file.hidden.len() >= MAX_HIDDEN {
                return Err(ModelFoldersError::new(
                    "tooManyHidden",
                    UiText::new("modelFolders.error.tooManyHidden").int("max", MAX_HIDDEN),
                ));
            }
            file.hidden.push(model_path.trim().to_string());
            Ok(true)
        })
    }
}

fn corrupted() -> ModelFoldersError {
    ModelFoldersError::new(
        "storeCorrupted",
        UiText::new("modelFolders.error.storeCorrupted").text("file", FILE_NAME),
    )
}

fn unavailable() -> ModelFoldersError {
    ModelFoldersError::new(
        "storeUnavailable",
        UiText::new("modelFolders.error.storeUnavailable"),
    )
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new(
        "modelFolders.error.outOfScope",
        &[("path", ParamKind::Text), ("reason", ParamKind::UiText)],
    ),
    UiCode::new("modelFolders.error.driveRoot", &[("path", ParamKind::Text)]),
    UiCode::new(
        "modelFolders.error.notAFolder",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "modelFolders.error.tooManyFolders",
        &[("max", ParamKind::Int)],
    ),
    UiCode::new(
        "modelFolders.error.tooManyHidden",
        &[("max", ParamKind::Int)],
    ),
    UiCode::new(
        "modelFolders.error.notInUserFolder",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new(
        "modelFolders.error.storeCorrupted",
        &[("file", ParamKind::Text)],
    ),
    UiCode::new("modelFolders.error.storeUnavailable", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "lawa-model-folders-{tag}-{:x}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn store(tmp: &TempDir) -> ModelFoldersStore {
        ModelFoldersStore::new(tmp.path.join("datos").join(FILE_NAME))
    }

    fn folder(tmp: &TempDir, name: &str) -> String {
        let dir = tmp.path.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    }

    #[test]
    fn sin_archivo_la_lista_esta_vacia_y_no_se_crea_nada() {
        let tmp = TempDir::new("vacio");
        let store = store(&tmp);
        assert_eq!(store.load().unwrap(), ModelFoldersFile::default());
        assert!(!tmp.path.join("datos").exists(), "leer no escribe");
    }

    #[test]
    fn anadir_recuerda_una_vez_y_sobrevive_a_otra_instancia() {
        let tmp = TempDir::new("anadir");
        let models = folder(&tmp, "Modelos");
        let first = store(&tmp);
        first.add_folder(&models).unwrap();
        // La misma carpeta con otras mayúsculas y separador final: no se
        // duplica.
        let again = first
            .add_folder(&format!("{}\\", models.to_uppercase()))
            .unwrap();
        assert_eq!(again.folders, vec![models.clone()]);
        // Otra instancia del almacén lee lo mismo del disco.
        assert_eq!(store(&tmp).load().unwrap().folders, vec![models]);
    }

    #[test]
    fn rechaza_raiz_de_unidad_relativas_inexistentes_y_archivos() {
        let tmp = TempDir::new("rechazos");
        let store = store(&tmp);
        let root = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string()) + "\\";
        assert_eq!(store.add_folder(&root).unwrap_err().code, "driveRoot");
        assert_eq!(store.add_folder("modelos").unwrap_err().code, "outOfScope");
        assert_eq!(
            store.add_folder("\\\\servidor\\recurso").unwrap_err().code,
            "outOfScope"
        );
        let missing = tmp.path.join("no-existe").to_string_lossy().into_owned();
        assert_eq!(store.add_folder(&missing).unwrap_err().code, "notAFolder");
        let file = tmp.path.join("archivo.basalt");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            store.add_folder(&file.to_string_lossy()).unwrap_err().code,
            "notAFolder"
        );
        assert!(store.load().unwrap().folders.is_empty());
    }

    #[test]
    fn como_mucho_dieciseis_carpetas() {
        let tmp = TempDir::new("tope");
        let store = store(&tmp);
        for i in 0..MAX_FOLDERS {
            store
                .add_folder(&folder(&tmp, &format!("c{i:02}")))
                .unwrap();
        }
        let error = store.add_folder(&folder(&tmp, "una-mas")).unwrap_err();
        assert_eq!(error.code, "tooManyFolders");
        assert_eq!(store.load().unwrap().folders.len(), MAX_FOLDERS);
    }

    #[test]
    fn quitar_un_modelo_solo_dentro_de_una_carpeta_recordada_y_nunca_toca_el_archivo() {
        let tmp = TempDir::new("ocultar");
        let store = store(&tmp);
        let models = folder(&tmp, "Modelos");
        let model = format!("{models}\\sub\\m.basalt");
        std::fs::create_dir_all(format!("{models}\\sub")).unwrap();
        std::fs::write(&model, b"x").unwrap();
        let outside = tmp.path.join("fuera.basalt").to_string_lossy().into_owned();

        assert_eq!(
            store.set_hidden(&model, true).unwrap_err().code,
            "notInUserFolder",
            "sin carpeta recordada no se puede quitar"
        );
        store.add_folder(&models).unwrap();
        // «Modelos-2» empieza igual pero no está dentro de «Modelos».
        let sibling = format!("{models}-2\\m.basalt");
        assert_eq!(
            store.set_hidden(&sibling, true).unwrap_err().code,
            "notInUserFolder"
        );
        assert_eq!(
            store.set_hidden(&outside, true).unwrap_err().code,
            "notInUserFolder"
        );
        let hidden = store.set_hidden(&model, true).unwrap();
        assert_eq!(hidden.hidden, vec![model.clone()]);
        assert!(std::path::Path::new(&model).exists(), "el archivo sigue");
        let shown = store.set_hidden(&model.to_uppercase(), false).unwrap();
        assert!(shown.hidden.is_empty());
    }

    #[test]
    fn dejar_de_buscar_en_una_carpeta_olvida_sus_modelos_quitados() {
        let tmp = TempDir::new("olvidar");
        let store = store(&tmp);
        let a = folder(&tmp, "A");
        let b = folder(&tmp, "B");
        store.add_folder(&a).unwrap();
        store.add_folder(&b).unwrap();
        store.set_hidden(&format!("{a}\\x.basalt"), true).unwrap();
        store.set_hidden(&format!("{b}\\y.basalt"), true).unwrap();
        let after = store.remove_folder(&a.to_lowercase()).unwrap();
        assert_eq!(after.folders, vec![b.clone()]);
        assert_eq!(after.hidden, vec![format!("{b}\\y.basalt")]);
    }

    #[test]
    fn un_archivo_danado_se_declara_y_no_se_sobrescribe() {
        let tmp = TempDir::new("danado");
        let store = store(&tmp);
        let path = tmp.path.join("datos").join(FILE_NAME);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{ esto no es json").unwrap();
        assert_eq!(store.load().unwrap_err().code, "storeCorrupted");
        let models = folder(&tmp, "Modelos");
        assert_eq!(
            store.add_folder(&models).unwrap_err().code,
            "storeCorrupted"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"{ esto no es json",
            "no se sobrescribe"
        );
        // Otra versión del formato: tampoco se interpreta.
        std::fs::write(&path, br#"{"schemaVersion":9,"folders":[],"hidden":[]}"#).unwrap();
        assert_eq!(store.load().unwrap_err().code, "storeCorrupted");
    }

    #[test]
    fn las_claves_de_ruta_no_distinguen_mayusculas_ni_separadores() {
        assert_eq!(path_key("C:/Modelos/"), "c:\\modelos");
        assert_eq!(path_key("C:\\"), "c:\\");
        assert!(is_inside("C:\\Modelos\\a.basalt", "c:\\modelos\\"));
        assert!(!is_inside("C:\\Modelos-2\\a.basalt", "C:\\Modelos"));
        assert!(!is_inside("C:\\Modelos", "C:\\Modelos"));
    }
}
