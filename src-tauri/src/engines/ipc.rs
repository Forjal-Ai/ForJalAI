//! Comandos IPC de perfiles de inferencia (Fase 2.1E.1).
//!
//! Superficie expuesta a la interfaz (todos los tipos viajan en `camelCase`,
//! espejo exacto de [`super::config`] y [`super::store`]):
//!
//! | Comando | Entradas | Salida / errores |
//! |---|---|---|
//! | `profiles_list` | — | `StoredProfile[]` (los que se pueden leer) |
//! | `profiles_unreadable` | — | `UnreadableProfile[]` (los demás, de los tres motores) |
//! | `profiles_get` | `id` | `StoredProfile` |
//! | `profiles_create` | `profile` (`id` vacío: lo asigna Rust) | `StoredProfile` |
//! | `profiles_update` | `profile` (el `id` es la clave) | `StoredProfile` |
//! | `profiles_duplicate` | `id`, `newName?` | `StoredProfile` |
//! | `profiles_delete` | `id` | `StoredProfile \| null` |
//! | `profiles_validate` | `profile` | `ValidationReport` (nunca falla como IPC) |
//! | `paths_check` | `exePath`, `modelPath`, `pythonPath?` | `ValidationIssue[]` (Fase 2.1E.1A) |
//! | `python_detect` | `exePath` | `PythonDetection` (Fase 2.1E.1A) |
//!
//! Decisiones:
//! - **La validación definitiva es Rust** ([`super::store::ProfileStore`] usa
//!   [`super::config::validate`] al escribir): un perfil con errores no se
//!   escribe nunca, aunque la interfaz falle.
//! - El frontend **no puede elegir el directorio de almacenamiento**: el store
//!   vive en el estado de Tauri y su base lo fija `lib.rs` (app-data).
//! - Los errores se mapean a un [`ProfileCommandError`] con código estable,
//!   mensaje legible y los hallazgos por campo, para que la interfaz asocie el
//!   problema al control correspondiente.
//! - Ningún comando toca procesos ni rutas arbitrarias: solo identificadores y
//!   perfiles tipados dentro del almacén autorizado.
//! - **T0.I3.3-B (separación de compilaciones)**: con la feature
//!   `experimental-ipc` activa, estos comandos NO se registran en el
//!   `invoke_handler` (solo lo hacen los `experimental_*`); Tauri rechaza su
//!   invocación con «Command … not found» desde cualquier ventana. El cuerpo
//!   sigue compilado (las pruebas de este módulo y los tipos compartidos lo
//!   consumen) y `#[cfg_attr(feature = "experimental-ipc",
//!   allow(dead_code))]` declara la exclusión deliberada del registro sin
//!   tocar la compilación normal.

use serde::Serialize;
use tauri::State;

use super::config::{EngineProfile, ValidationIssue, ValidationReport};
use super::llama::LlamaProfileStore;
use super::profile_origin::{ListedProfile, OwnFolders};
use super::store::{self, ProfileStore, StoreError, StoredProfile};
use super::strata_service::{JsonProfileStore, SavedProfile, StrataProfileStore};
use crate::ui_text::UiText;

/// Longitud máxima del identificador base generado por la app; deja hueco de
/// sobra para los sufijos de unicidad (el máximo del store son 64).
const SLUG_MAX_LEN: usize = 48;

/// Intentos de sufijo antes de rendirse al generar un identificador.
const MAX_ID_ATTEMPTS: u32 = 100;

/// Error devuelto a la interfaz por los comandos de perfiles que pueden fallar.
/// El código es el de [`StoreError::code`] (estable), el mensaje el legible de
/// always en español, y `issues` transporta los hallazgos cuando el perfil es
/// inválido, para pintarlos junto a su campo.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileCommandError {
    /// Código estable: `invalidId`, `profileNotFound`, `idAlreadyExists`,
    /// `invalidProfile`, `corrupted`, `incompatibleSchema`, `tooLarge`,
    /// `storageUnavailable`.
    pub code: String,
    pub message: UiText,
    /// Hallazgos de severidad `error` cuando `code == "invalidProfile"`.
    pub issues: Vec<ValidationIssue>,
}

impl From<StoreError> for ProfileCommandError {
    fn from(err: StoreError) -> Self {
        let issues = match &err {
            StoreError::InvalidProfile(issues) => issues.clone(),
            _ => Vec::new(),
        };
        Self {
            code: err.code().to_string(),
            message: err.text(),
            issues,
        }
    }
}

/// Lista todos los perfiles guardados, ordenados por identificador, con su
/// procedencia (T6, 1d: calculada aquí, nunca guardada).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_list(
    app: tauri::AppHandle,
    store: State<'_, ProfileStore>,
    folders: State<'_, super::model_folders::ModelFoldersStore>,
) -> Result<Vec<ListedProfile<StoredProfile>>, ProfileCommandError> {
    let own = OwnFolders::resolve(&app, &folders);
    Ok(store
        .scan()?
        .profiles
        .into_iter()
        .map(|stored| ListedProfile {
            origin: own.basalt(
                &stored.profile.exe_path.to_string_lossy(),
                &stored.profile.model_path.to_string_lossy(),
            ),
            stored,
        })
        .collect())
}

/// Perfil guardado que no se puede leer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreadableProfile {
    pub engine: &'static str,
    /// El nombre del archivo: lo que lleva dentro no se sabe.
    pub id: String,
    /// El de [`StoreError::code`]: con `storageUnavailable` el archivo está
    /// ocupado, no dañado.
    pub code: &'static str,
    pub message: UiText,
}

/// Los perfiles que las listas de los tres motores se saltan. Sin poder leer
/// una carpeta no se dice nada de ella: ya falla su lista.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_unreadable(
    basalt: State<'_, ProfileStore>,
    strata: State<'_, StrataProfileStore>,
    llama: State<'_, LlamaProfileStore>,
) -> Vec<UnreadableProfile> {
    unreadable_profiles(&basalt, &strata, &llama)
}

fn unreadable_profiles(
    basalt: &ProfileStore,
    strata: &StrataProfileStore,
    llama: &LlamaProfileStore,
) -> Vec<UnreadableProfile> {
    fn of<P: SavedProfile>(
        engine: &'static str,
        store: &JsonProfileStore<P>,
    ) -> impl Iterator<Item = UnreadableProfile> {
        let skipped = store.scan().map(|scan| scan.unreadable).unwrap_or_default();
        skipped
            .into_iter()
            .map(move |(id, error)| UnreadableProfile {
                engine,
                id,
                code: error.code(),
                message: error.text(),
            })
    }
    let skipped = basalt
        .scan()
        .map(|scan| scan.unreadable)
        .unwrap_or_default();
    skipped
        .into_iter()
        .map(|(id, error)| UnreadableProfile {
            engine: super::basalt::ENGINE_ID,
            id,
            code: error.code(),
            message: error.text(),
        })
        .chain(of(super::strata::ENGINE_ID, strata))
        .chain(of(super::llama::ENGINE_ID, llama))
        .collect()
}

/// Recupera un perfil por identificador.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_get(
    id: String,
    store: State<'_, ProfileStore>,
) -> Result<StoredProfile, ProfileCommandError> {
    store.get(&id).map_err(ProfileCommandError::from)
}

/// Crea un perfil. Si `profile.id` viene vacío, Rust asigna un identificador
/// único derivado del nombre; la interfaz no inventa claves.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_create(
    profile: EngineProfile,
    store: State<'_, ProfileStore>,
) -> Result<StoredProfile, ProfileCommandError> {
    create_profile(&store, &profile).map_err(ProfileCommandError::from)
}

/// Actualiza un perfil existente (el `id` del perfil es la clave; no cambia).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_update(
    profile: EngineProfile,
    store: State<'_, ProfileStore>,
) -> Result<StoredProfile, ProfileCommandError> {
    store.update(&profile).map_err(ProfileCommandError::from)
}

/// Duplica un perfil sin tocar el original; `newName` opcional.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_duplicate(
    id: String,
    new_name: Option<String>,
    store: State<'_, ProfileStore>,
) -> Result<StoredProfile, ProfileCommandError> {
    store
        .duplicate(&id, new_name.as_deref())
        .map_err(ProfileCommandError::from)
}

/// Elimina un perfil (también uno dañado, para recuperación). Devuelve el
/// registro borrado si era legible.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_delete(
    id: String,
    store: State<'_, ProfileStore>,
) -> Result<Option<StoredProfile>, ProfileCommandError> {
    store.delete(&id).map_err(ProfileCommandError::from)
}

/// Valida un perfil contra los límites verificados de Basalt 0.5.7 sin
/// escribir nada. Nunca falla como IPC: los errores y avisos viajan dentro
/// del [`ValidationReport`].
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn profiles_validate(profile: EngineProfile) -> ValidationReport {
    validate_profile(&profile)
}

/// Comprueba en disco las rutas del borrador (Fase 2.1E.1A): existencia y
/// tipo de archivo, más compatibilidad básica por extensión. Lee solo
/// metadatos: **no ejecuta** los binarios elegidos ni recorre directorios.
/// Los hallazgos reutilizan [`ValidationIssue`] con los nombres de campo del
/// perfil, así la UI los pinta junto a su control. Las rutas vacías se omiten.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn paths_check(
    exe_path: String,
    model_path: String,
    python_path: Option<String>,
) -> Vec<ValidationIssue> {
    super::paths::check_paths(
        std::path::Path::new(&exe_path),
        std::path::Path::new(&model_path),
        python_path.as_deref().map(std::path::Path::new),
    )
}

/// Autodetecta el Python verificado en BASALT_CAPABILITIES.md junto a la
/// instalación de Basalt (Fase 2.1E.1A). Deriva `<exe>\..\.venv\Scripts\
/// python.exe` y comprueba si existe en disco; no ejecuta el intérprete y no
/// busca en otras ubicaciones.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn python_detect(exe_path: String) -> super::paths::PythonDetection {
    super::paths::detect_python_status(std::path::Path::new(&exe_path))
}

/// Validación sin efectos, separada del comando para poder probarla sin
/// contexto Tauri. Un borrador nuevo aún sin identificador se valida con el
/// slug provisional (Rust asigna el definitivo al crear), para que la
/// interfaz no reciba un falso error «id» mientras edita.
fn validate_profile(profile: &EngineProfile) -> ValidationReport {
    let mut draft = profile.clone();
    if draft.id.trim().is_empty() {
        draft.id = slugify(&draft.name);
    }
    super::config::validate(&draft)
}

/// Crea garantizando unicidad de identificador cuando la app lo genera.
///
/// Reintenta con sufijos numerados si el nombre deriva a un identificador ya
/// ocupado; la comprobación-escritura queda dentro del bloqueo del store, así
/// que dos instancias no pueden asignarse el mismo identificador a la vez.
///
/// `pub(crate)` (T1.6): lo reutiliza la confirmación del asistente guiado
/// ([`super::guided`]) para crear el perfil propuesto SIN duplicar la
/// asignación de identificadores.
pub(crate) fn create_profile(
    store: &ProfileStore,
    draft: &EngineProfile,
) -> Result<StoredProfile, StoreError> {
    if !draft.id.trim().is_empty() {
        // La interfaz no envía identificadores; si llegan, se respetan y los
        // valida la política del store.
        return store.create(draft);
    }
    let base = slugify(&draft.name);
    let mut attempt = draft.clone();
    for candidate in candidate_ids(&base) {
        attempt.id.clone_from(&candidate);
        match store.create(&attempt) {
            Err(StoreError::IdAlreadyExists(_)) => continue,
            outcome => return outcome,
        }
    }
    Err(StoreError::IdAlreadyExists(base))
}

/// Candidatos de identificador: el slug puro, luego `slug-2`, `slug-3`…
///
/// `pub(crate)` (T1.7B-2): lo reutiliza la asignación de identificadores de
/// los perfiles de Strata (`strata_service::create_strata_profile`).
pub(crate) fn candidate_ids(base: &str) -> impl Iterator<Item = String> {
    std::iter::once(base.to_string())
        .chain((2..=MAX_ID_ATTEMPTS).map(move |n| format!("{base}-{n}")))
        .filter(|id| store::is_valid_id(id))
}

/// Identificador derivado del nombre legible: minúsculas ASCII, letras y
/// dígitos separados por `-` (acentos frecuentes del español se transliteran;
/// el resto de símbolos y lenguas no latinas se convierten en separadores).
/// Si del nombre no queda nada ASCII, se usa `perfil`.
///
/// `pub(crate)` (T1.7B-2): lo reutiliza la asignación de identificadores de
/// los perfiles de Strata (`strata_service::create_strata_profile`).
pub(crate) fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut pending_separator = false;
    for ch in name.chars() {
        if let Some(mapped) = ascii_fold(ch) {
            if pending_separator && !out.is_empty() {
                out.push('-');
            }
            out.push(mapped);
            pending_separator = false;
        } else if !out.is_empty() {
            pending_separator = true;
        }
        if out.len() >= SLUG_MAX_LEN {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("perfil");
    }
    out
}

/// Mapa a minúscula ASCII: alfanuméricos ASCII directo, acentos frecuentes
/// transliterados; todo lo demás `None` (tratado como separador).
fn ascii_fold(ch: char) -> Option<char> {
    let lower = ch.to_lowercase().next()?;
    if lower.is_ascii_alphanumeric() {
        return Some(lower);
    }
    match lower {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'ª' => Some('a'),
        'é' | 'è' | 'ë' | 'ê' => Some('e'),
        'í' | 'ì' | 'ï' | 'î' => Some('i'),
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'º' => Some('o'),
        'ú' | 'ù' | 'ü' | 'û' => Some('u'),
        'ñ' => Some('n'),
        'ç' => Some('c'),
        'ý' | 'ÿ' => Some('y'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::config::{ExpertCache, GpuMode, GpuSelection, KvCache};
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Directorio temporal aislado por prueba, como los de `store`.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("lawa-ipc-{tag}-{:x}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("crear el directorio temporal");
            Self { path }
        }

        fn store(&self) -> ProfileStore {
            ProfileStore::new(self.path.join("perfiles"))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn draft(name: &str) -> EngineProfile {
        EngineProfile {
            id: String::new(),
            name: name.into(),
            exe_path: "C:\\Basalt\\bin\\basalt.exe".into(),
            python_path: Some("C:\\Basalt\\.venv\\Scripts\\python.exe".into()),
            model_path: "D:\\modelos\\qwen.basalt".into(),
            port: 8123,
            max_context: 131_072,
            gpu: GpuSelection::Cards { cards: vec![0, 1] },
            gpu_mode: Some(GpuMode::Split),
            gpu_share: vec![],
            peer_reserve_mib: 600,
            kv: KvCache::Int8,
            kv_resident: 32_768,
            expert_cache: ExpertCache::Auto,
            vram_reserve_mib: 700,
            ram_reserve_mib: 8192,
            resident_experts: true,
            parallel: 1,
            slot_full_context: false,
            ple_io: None,
            tuning: Default::default(),
        }
    }

    // ── Perfiles que no se pueden leer ─────────────────────────────

    #[test]
    fn se_dice_que_perfil_no_se_lee_y_de_que_motor() {
        let tmp = TempDir::new("ilegibles");
        let basalt = tmp.store();
        let strata = StrataProfileStore::new(tmp.path.join("strata"));
        let llama = LlamaProfileStore::new(tmp.path.join("llama"));
        create_profile(&basalt, &draft("Bueno")).expect("crear");
        assert_eq!(unreadable_profiles(&basalt, &strata, &llama), []);

        for (folder, file) in [
            ("perfiles", "malo"),
            ("strata", "strata-malo"),
            ("llama", "llama_malo"),
        ] {
            let folder = tmp.path.join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(format!("{file}.json")), b"{").unwrap();
        }
        let skipped = unreadable_profiles(&basalt, &strata, &llama);
        let told: Vec<_> = skipped
            .iter()
            .map(|p| (p.engine, p.id.as_str(), p.code))
            .collect();
        assert_eq!(
            told,
            [
                ("basalt", "malo", "corrupted"),
                ("strata", "strata-malo", "corrupted"),
                ("llama-cpp", "llama_malo", "corrupted"),
            ]
        );
        assert!(skipped[0].message.has("profile.error.corrupted"));
        // El que se podía leer sigue en su lista, y el malo se puede quitar.
        assert_eq!(basalt.scan().expect("leer").profiles.len(), 1);
        basalt.delete("malo").expect("borrar");
        strata.delete("strata-malo").expect("borrar");
        llama.delete("llama_malo").expect("borrar");
        assert_eq!(unreadable_profiles(&basalt, &strata, &llama), []);
    }

    // ── Generación de identificadores ──────────────────────────────

    #[test]
    fn slug_deriva_identificadores_seguros() {
        assert_eq!(slugify("Mi perfil Qwen"), "mi-perfil-qwen");
        assert_eq!(slugify("  Ñandú 27B  "), "nandu-27b");
        assert_eq!(slugify("Perfil/Rutero: *"), "perfil-rutero");
        assert_eq!(slugify("!!!"), "perfil");
        assert_eq!(slugify(""), "perfil");
        assert_eq!(slugify("日本"), "perfil");
        let long = slugify(&"a".repeat(300));
        assert!(long.len() <= SLUG_MAX_LEN);
        assert!(store::is_valid_id(&slugify(
            "Un nombre muy largo con puntos. y comas,"
        )));
        // Nunca queda un separador suelto que viole la política.
        for name in ["-", "---a", "a--", "a..b", " a ", "-a-", "_x_"] {
            let id = slugify(name);
            assert!(store::is_valid_id(&id), "{name:?} → {id:?}");
        }
    }

    #[test]
    fn crea_con_identificador_autogenerado_y_unique() {
        let tmp = TempDir::new("slug-crear");
        let store = tmp.store();
        let first = create_profile(&store, &draft("Qwen Split")).expect("crear");
        assert_eq!(first.profile.id, "qwen-split");
        let second = create_profile(&store, &draft("Qwen Split")).expect("crear otra");
        assert_eq!(second.profile.id, "qwen-split-2");
        let third = create_profile(&store, &draft("Qwen·Split")).expect("crear tercera");
        assert_eq!(third.profile.id, "qwen-split-3");
        assert_eq!(store.list().expect("listar").len(), 3);
    }

    #[test]
    fn respeta_identificador_previo_y_rechaza_colision() {
        let tmp = TempDir::new("id-previo");
        let store = tmp.store();
        let mut explicit = draft("Explícito");
        explicit.id = "perf-explicito".into();
        let created = create_profile(&store, &explicit).expect("crear con id");
        assert_eq!(created.profile.id, "perf-explicito");
        // Colisión con el id explícito: se rechaza, no se sobreescribe.
        let mut mismo = draft("Otro nombre");
        mismo.id = "perf-explicito".into();
        let err = create_profile(&store, &mismo).expect_err("debe rechazar");
        assert_eq!(err.code(), "idAlreadyExists");
        assert_eq!(
            store.get("perf-explicito").expect("original").profile.name,
            "Explícito"
        );
        // Un identificador inválido no llega al disco.
        let mut bad = draft("Mal");
        bad.id = "../escape".into();
        assert_eq!(
            create_profile(&store, &bad).unwrap_err().code(),
            "invalidId"
        );
    }

    #[test]
    fn perfil_invalido_no_se_escribe_nunca() {
        let tmp = TempDir::new("ipc-invalido");
        let store = tmp.store();
        let mut broken = draft("Puerto inválido");
        // El puerto por debajo de 1024 sí sigue siendo error (línea de
        // comandos del motor): un perfil con ese error nunca se escribe.
        broken.port = 80;
        let err = create_profile(&store, &broken).expect_err("debe rechazar");
        assert_eq!(err.code(), "invalidProfile");
        match &err {
            StoreError::InvalidProfile(issues) => {
                assert!(issues.iter().any(|i| i.code == "portTooLow"));
            }
            other => panic!("esperaba invalidProfile, obtenido {other:?}"),
        }
        assert!(store.list().expect("listado").is_empty());
    }

    // ── Mapeo de errores ────────────────────────────────────────────

    #[test]
    fn mapeo_de_error_conserva_codigo_mensaje_y_hallazgos() {
        let issues = vec![ValidationIssue {
            field: "vramReserveMib".into(),
            code: "vramReserveTooLow".into(),
            message: "La reserva es demasiado baja.".into(),
            severity: super::super::config::Severity::Error,
        }];
        let dto: ProfileCommandError = StoreError::InvalidProfile(issues.clone()).into();
        assert_eq!(dto.code, "invalidProfile");
        assert_eq!(dto.issues, issues);
        assert!(dto.message.has("profile.error.cannotSave"));

        let dto: ProfileCommandError = StoreError::ProfileNotFound("x-1".into()).into();
        assert_eq!(dto.code, "profileNotFound");
        assert!(dto.issues.is_empty());
        assert!(dto.message.carries("x-1"));

        let dto: ProfileCommandError = StoreError::Io.into();
        assert_eq!(dto.code, "storageUnavailable");
        assert!(dto.issues.is_empty());
    }

    #[test]
    fn error_json_es_estructurado_y_camel_case() {
        let dto: ProfileCommandError = StoreError::Corrupted("perf-1".into()).into();
        let value = serde_json::to_value(&dto).unwrap();
        assert_eq!(value["code"], "corrupted");
        // T3b 4b-3 (D6 A): el mensaje es un texto con código; el id, un dato.
        assert_eq!(value["message"]["code"], "profile.error.corrupted");
        assert_eq!(value["message"]["params"]["id"], "perf-1");
        assert!(value["issues"].as_array().unwrap().is_empty());
    }

    #[test]
    fn validacion_viaja_dentro_del_informe_sin_fallar() {
        // `profiles_validate` devuelve el informe completo, incluidos avisos.
        let mut p = draft("Aviso por extensión");
        p.model_path = Path::new("D:\\modelos\\qwen.gguf").into();
        let report = validate_profile(&p);
        assert!(
            report.ok,
            "la extensión solo debe dar aviso: {:?}",
            report.issues
        );
        assert!(report.issues.iter().any(|i| i.code == "modelPathExtension"));
    }

    // ── Golden de los contratos IPC (T3b, 4b-3/4b-4) ─────────────────

    /// Los informes REALES de `profiles_validate`: un perfil sin hallazgos y
    /// los que provocan cada uno de los demás. La prueba exige que estén todos
    /// los textos que el comando puede emitir.
    #[test]
    fn profiles_validate_deja_un_golden_para_el_contrato_ipc() {
        let clean = EngineProfile {
            resident_experts: false,
            ..draft("Sin hallazgos")
        };
        let warnings = EngineProfile {
            model_path: "D:\\modelos\\qwen.gguf".into(),
            max_context: 4096,
            vram_reserve_mib: 100,
            slot_full_context: true,
            ..draft("Solo avisos")
        };
        let broken = EngineProfile {
            exe_path: PathBuf::new(),
            model_path: PathBuf::new(),
            python_path: Some(PathBuf::new()),
            port: 80,
            max_context: 512,
            kv: KvCache::Q4_0,
            kv_resident: 1_000,
            parallel: 0,
            peer_reserve_mib: 10,
            ..draft("")
        };
        let gpu =
            |gpu: GpuSelection, gpu_mode: Option<GpuMode>, gpu_share: Vec<u32>| EngineProfile {
                gpu,
                gpu_mode,
                gpu_share,
                ..clean.clone()
            };
        let cards = |cards: &[u32]| GpuSelection::Cards {
            cards: cards.to_vec(),
        };
        let reports: Vec<ValidationReport> = [
            clean.clone(),
            warnings,
            broken,
            gpu(GpuSelection::Auto, Some(GpuMode::Split), vec![1]),
            gpu(GpuSelection::All, None, vec![1]),
            gpu(cards(&[]), None, vec![]),
            gpu(cards(&[0]), Some(GpuMode::Peer), vec![]),
            gpu(cards(&[0, 0]), None, vec![0]),
        ]
        .into_iter()
        .map(profiles_validate)
        .collect();

        assert!(reports[0].ok && reports[0].issues.is_empty());
        assert!(reports[1].ok && !reports[1].issues.is_empty());
        assert!(reports[2..].iter().all(|report| !report.ok));
        let emitted: std::collections::BTreeSet<&str> = reports
            .iter()
            .flat_map(|report| &report.issues)
            .map(|issue| issue.message.code)
            .collect();
        // Estos dos no los emite el comando: pone un identificador provisional
        // y no busca Python (eso es de la construcción de argumentos).
        let others = ["profile.issue.idEmpty", "profile.issue.pythonNotDetected"];
        let missing: Vec<&str> = super::super::config::UI_CODES
            .iter()
            .map(|registered| registered.code)
            .filter(|code| code.starts_with("profile.issue.") && !others.contains(code))
            .filter(|code| !emitted.contains(code))
            .collect();
        assert!(missing.is_empty(), "textos sin cubrir: {missing:?}");
        crate::engines::golden::assert_golden("profiles_validate", &reports);
    }

    /// Los hallazgos REALES de `paths_check` sobre archivos de prueba, y los
    /// rechazos de los comandos de perfiles.
    #[test]
    fn paths_check_y_los_rechazos_de_perfiles_dejan_un_golden() {
        let tmp = TempDir::new("golden-rutas");
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        for name in ["motor.bin", "modelo.gguf", "python.bat"] {
            fs::write(tmp.path.join(name), b"x").expect("escribir el archivo");
        }
        let check = |exe: &str, model: &str, python: &str| {
            paths_check(
                text(tmp.path.join(exe)),
                text(tmp.path.join(model)),
                Some(text(tmp.path.join(python))),
            )
        };
        let mut issues = check("motor.bin", "modelo.gguf", "python.bat");
        issues.extend(check(
            "no-existe.exe",
            "no-existe.basalt",
            "no-existe\\python.exe",
        ));
        // Una carpeta donde iba un archivo.
        issues.extend(paths_check(text(tmp.path.clone()), String::new(), None));
        assert_eq!(issues.len(), 7);
        crate::engines::golden::assert_golden_replacing(
            "paths_check",
            &issues,
            &[(&tmp.path.to_string_lossy(), "C:\\ficticio")],
        );

        let store = tmp.store();
        let broken = EngineProfile {
            port: 80,
            ..draft("Puerto inválido")
        };
        let invalid = create_profile(&store, &broken).expect_err("debe rechazarse");
        let errors: Vec<ProfileCommandError> = [
            invalid,
            store.get("no-existe").expect_err("no existe"),
            store.get("../fuera").expect_err("identificador inválido"),
            StoreError::IdAlreadyExists("perfil".to_string()),
            StoreError::Corrupted("perfil".to_string()),
            StoreError::SchemaVersion { found: 99 },
            StoreError::TooLarge,
            StoreError::Io,
        ]
        .into_iter()
        .map(ProfileCommandError::from)
        .collect();
        crate::engines::golden::assert_golden("profiles_error", &errors);
    }
}
