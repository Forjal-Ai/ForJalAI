//! T5 (fases 1 y 2) — Inventario de modelos del equipo (Model Studio).
//!
//! # Qué es
//!
//! Reúne TODOS los modelos que la app puede ver, de cualquier motor:
//!
//! - `.basalt` de la carpeta de modelos de la app, de las rutas de los
//!   perfiles de Basalt y de las carpetas que recuerda el usuario
//!   ([`super::model_folders`]), con la búsqueda acotada de
//!   [`super::guided::scan_models`] (profundidad, carpetas, entradas, modelos
//!   y tiempo; sin seguir enlaces);
//! - `.gguf` de esos mismos sitios (con los perfiles de llama.cpp), para
//!   llama.cpp (T7);
//! - modelos de Strata, por sus run configs ([`super::strata_models`]).
//!
//! Y de cada uno dice, sin inventar:
//!
//! - la variante de la tabla A con la que coincide, o «no identificado» con
//!   su motivo (código estable);
//! - la versión publicada: actual, anterior o desconocida (con motivo);
//! - de dónde viene (descargado por la app, carpeta de la app, perfil,
//!   carpeta del usuario, Strata) y qué perfiles lo usan;
//! - si cabe en este equipo: el MISMO veredicto del recomendador
//!   ([`super::recommender::recommend`]), que también da el `CandidateDto`
//!   con el que «Empezar con este» reutiliza «Instalar y empezar» de T2;
//! - qué acciones admite.
//!
//! # Reglas de seguridad (T5, D2–D5)
//!
//! - **Solo lectura** salvo tres comandos con alcance cerrado:
//!   - [`model_delete`] borra SOLO `models/{basalt,gguf}/<paquete>/<archivo de
//!     la tabla>` (la ruta la deriva Rust del identificador; la interfaz nunca
//!     envía una ruta), solo si es una versión publicada (cabecera + tamaño)
//!     y nunca si el motor en marcha lo usa. Pasa antes por la papelera
//!     propia `models/.trash`. Opcionalmente quita los perfiles que
//!     lo usaban (D3).
//!   - [`model_update`] descarga la versión fijada y sustituye a una versión
//!     ANTERIOR publicada del mismo paquete en la carpeta de la app (D5); un
//!     archivo de una carpeta del usuario no se toca nunca.
//!   - Las carpetas recordadas y los modelos «quitados de la lista» solo
//!     cambian la lista ([`super::model_folders`]).
//! - Los modelos de Strata no se borran (D4): viven en la carpeta del motor.
//!
//! # Límites declarados
//!
//! - La versión de un `.basalt` se reconoce por nombre + cabecera + tamaño,
//!   como el recomendador (decisión 81): la huella SHA-256 no se recalcula
//!   (decenas de GB). Strata: siempre «desconocida» (las run configs no lo
//!   dicen); su tamaño es el que documenta su autor.
//! - Solo se listan `.basalt`, `.gguf` y run configs de Strata (D6).
//! - De un `.gguf` que no está en la tabla no se sabe si cabe: se ofrece crear
//!   su perfil, y al arrancar se comprueba la memoria.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::basalt_model_download::{
    BasaltDownloadCommandError, BasaltDownloadProgressDto, BasaltDownloadReport,
    BasaltModelDownloadError, ModelPaths, PackSpec,
};
use super::guided::{ModelScanLimits, ScannedModel};
use super::model_folders::{ModelFoldersError, ModelFoldersFile, is_inside, path_key};
use super::model_knowledge::{
    BasaltPackDownload, Download, GgufCompanion, GgufDownload, VARIANTS, basalt_pack, gguf_pack,
};
use super::recommender::{CandidateDto, GgufFile, PresentBasalt, has_name};
use super::strata_models::{CATALOG, StrataModelRow, StrataRunConfigDto};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Versión del contrato del inventario.
pub const SCHEMA_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Contrato público (camelCase)
// ---------------------------------------------------------------------------

/// Motor del modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelEngine {
    Basalt,
    Strata,
    /// El mismo identificador que en el resto de la app.
    #[serde(rename = "llama-cpp")]
    LlamaCpp,
}

/// De dónde viene un modelo (puede venir de varios sitios a la vez).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelOrigin {
    /// Descargado por la app: `models/{basalt,gguf}/<paquete>/<archivo>` y versión
    /// publicada reconocida.
    AppDownload,
    /// Dentro de la carpeta de modelos de la app, pero no descargado por ella
    /// (o no reconocido): no se borra.
    AppFolder,
    /// Ruta de modelo de un perfil de Basalt o de llama.cpp.
    Profile,
    /// Dentro de una carpeta recordada por el usuario.
    UserFolder,
    /// Run config de Strata, o un `.gguf` que bajó él.
    StrataPlace,
}

/// ¿Coincide con una variante de la tabla A?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IdentificationStatus {
    Identified,
    Unidentified,
}

/// Identificación (plana para que la guarda TS sea simple).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentificationDto {
    pub status: IdentificationStatus,
    pub variant_id: Option<String>,
    /// Etiqueta de la variante (dato de la tabla A).
    pub label: Option<String>,
    /// Nombre del modelo base (dato de la tabla A).
    pub model_name: Option<String>,
    /// Motivo si no se identifica.
    pub reason: Option<UiText>,
}

/// Versión publicada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VersionStatus {
    Current,
    Earlier,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionDto {
    pub status: VersionStatus,
    pub detail: UiText,
}

/// Veredicto de encaje en este equipo (el del recomendador).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FitVerdict {
    Fits,
    DoesNotFit,
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FitDto {
    pub verdict: FitVerdict,
    pub reason: UiText,
}

/// Perfil que usa un modelo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileUseDto {
    pub engine_id: String,
    pub profile_id: String,
    pub profile_name: String,
}

/// Cómo se empieza con un modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StartAction {
    /// «Instalar y empezar» de T2 con el `candidate` de la fila.
    Flow,
    /// Asistente de Engine Studio con el archivo elegido (D10); con un `.gguf`,
    /// un perfil nuevo de llama.cpp.
    Assistant,
}

/// Cómo se actualiza a la versión publicada (D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateAction {
    /// Archivo de la app: se descarga la versión fijada y lo sustituye.
    Replace,
    /// Archivo del usuario: se descarga la versión fijada en la carpeta de
    /// la app; el del usuario no se toca.
    DownloadPublished,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionsDto {
    pub start: Option<StartAction>,
    pub update: Option<UpdateAction>,
    /// Paquete de la tabla para `model_delete`/`model_update` (solo cuando
    /// alguna de las dos aplica).
    pub pack_id: Option<String>,
    pub delete: bool,
    pub hide: bool,
}

/// Tamaño: del archivo, documentado por el autor o desconocido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SizeSource {
    File,
    Documented,
    Unknown,
}

/// Un modelo del inventario.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryModelDto {
    /// Clave estable de la fila.
    pub key: String,
    pub engine: ModelEngine,
    /// Nombre del archivo (Basalt) o de la run config / modelo (Strata).
    pub name: String,
    /// Ruta del `.basalt` o de la run config de Strata.
    pub path: String,
    pub size_bytes: Option<u64>,
    pub size_source: SizeSource,
    pub origins: Vec<ModelOrigin>,
    pub identification: IdentificationDto,
    pub version: VersionDto,
    pub used_by: Vec<ProfileUseDto>,
    /// `None` = no se puede evaluar (no identificado).
    pub fit: Option<FitDto>,
    pub actions: ActionsDto,
    /// Quitado de la lista por el usuario (solo modelos de sus carpetas).
    pub hidden: bool,
    /// Para «Empezar con este» (`start == flow`): la variante evaluada por el
    /// recomendador, apuntando a ESTE archivo.
    pub candidate: Option<CandidateDto>,
}

/// Estado de una carpeta recordada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderStatus {
    Ok,
    /// Ya no existe (o no es una carpeta).
    Missing,
    /// Fuera del ámbito autorizado (p. ej. se convirtió en enlace).
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFolderDto {
    pub path: String,
    pub status: FolderStatus,
    pub reason: Option<UiText>,
}

/// Carpetas recordadas (respuesta de los comandos de carpetas).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFoldersDto {
    pub folders: Vec<ModelFolderDto>,
    pub hidden: Vec<String>,
    pub max_folders: usize,
}

/// Informe completo de `model_inventory`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInventoryDto {
    pub schema_version: u32,
    pub scanned_at_ms: u64,
    pub models: Vec<InventoryModelDto>,
    pub hidden_count: usize,
    pub folders: ModelFoldersDto,
    /// El archivo de carpetas no se pudo leer (se busca sin ellas).
    pub folders_error: Option<UiText>,
    /// Carpeta de modelos de la app (`None` = no se pudo resolver).
    pub app_models_dir: Option<String>,
    /// Avisos parciales de la búsqueda (nunca descartan lo encontrado).
    pub warnings: Vec<UiText>,
    pub truncated: bool,
    pub limits: ModelScanLimits,
}

/// Error de los comandos del inventario.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInventoryError {
    pub code: String,
    pub message: UiText,
}

impl ModelInventoryError {
    fn new(code: &str, message: UiText) -> Self {
        Self {
            code: code.to_string(),
            message,
        }
    }
}

impl From<ModelFoldersError> for ModelInventoryError {
    fn from(error: ModelFoldersError) -> Self {
        Self {
            code: error.code,
            message: error.message,
        }
    }
}

/// Informe de `model_delete`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDeleteReportDto {
    pub pack_id: String,
    pub path: String,
    pub freed_bytes: u64,
    /// El archivo quedó en la papelera propia y se retirará al arrancar.
    pub pending_cleanup: bool,
    pub removed_profiles: Vec<ProfileUseDto>,
    /// Perfiles que lo usaban y se conservan (no se pidió quitarlos).
    pub kept_profiles: Vec<ProfileUseDto>,
    /// Perfiles que se pidió quitar y no se pudieron quitar.
    pub profile_errors: Vec<UiText>,
}

// ---------------------------------------------------------------------------
// Núcleo puro
// ---------------------------------------------------------------------------

/// Perfil de Basalt o de llama.cpp (lo que el inventario necesita).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileProfileRef {
    pub id: String,
    pub name: String,
    pub model_path: PathBuf,
}

/// Perfil de Strata (lo que el inventario necesita).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrataProfileRef {
    pub id: String,
    pub name: String,
    pub family: String,
    pub model: String,
}

/// Entradas del núcleo (todo ya leído del equipo).
pub struct InventoryInput<'a> {
    /// `.basalt` encontrados por la búsqueda.
    pub basalt_files: &'a [ScannedModel],
    /// Los mismos con nombre de paquete de la tabla y su cabecera leída.
    pub present_basalt: &'a [PresentBasalt],
    pub strata_configs: &'a [StrataRunConfigDto],
    pub basalt_profiles: &'a [FileProfileRef],
    pub strata_profiles: &'a [StrataProfileRef],
    /// `.gguf` encontrados, con su cabecera leída.
    pub gguf_files: &'a [GgufFile],
    pub llama_profiles: &'a [FileProfileRef],
    /// Donde guarda Strata lo que descarga.
    pub strata_folder: &'a str,
    /// `<datos>/models` (puede no existir).
    pub app_models_dir: Option<&'a Path>,
    /// Carpetas recordadas utilizables.
    pub user_folders: &'a [String],
    /// Modelos quitados de la lista.
    pub hidden: &'a [String],
    /// Las variantes evaluadas por el recomendador (`ranking`).
    pub ranking: &'a [CandidateDto],
}

fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}

fn same_path(a: &str, b: &str) -> bool {
    path_key(a) == path_key(b)
}

/// Variante de Basalt con este nombre de paquete.
fn basalt_variant(
    stem: &str,
) -> Option<(
    &'static super::model_knowledge::Variant,
    &'static BasaltPackDownload,
)> {
    VARIANTS.iter().find_map(|variant| match &variant.download {
        Download::BasaltPack(pack) if pack.file_stem == stem => Some((variant, pack)),
        _ => None,
    })
}

/// Variante de Strata de una fila del catálogo.
fn strata_variant(row: &StrataModelRow) -> Option<&'static super::model_knowledge::Variant> {
    VARIANTS.iter().find(|variant| {
        matches!(&variant.download, Download::StrataInstaller { family, model, .. }
            if *family == row.family && *model == row.model)
    })
}

fn base_name(variant: &super::model_knowledge::Variant) -> Option<String> {
    super::model_knowledge::BASE_MODELS
        .iter()
        .find(|base| base.id == variant.base)
        .map(|base| base.name.to_string())
}

/// Veredicto de encaje a partir de la evaluación del recomendador: lo que
/// no se puede comprobar queda «sin comprobar»; lo que no sirve, «no cabe».
pub fn fit_of(candidate: &CandidateDto) -> FitDto {
    if candidate.eligible {
        return FitDto {
            verdict: FitVerdict::Fits,
            reason: UiText::new("modelStudio.fit.fits"),
        };
    }
    let reason = candidate
        .exclusion
        .clone()
        .unwrap_or_else(|| UiText::new("modelStudio.fit.notEligible"));
    let verdict = match reason.code {
        "recommender.exclusion.engineUnverified" | "recommender.exclusion.cannotEstimate" => {
            FitVerdict::Unverified
        }
        _ => FitVerdict::DoesNotFit,
    };
    FitDto { verdict, reason }
}

fn identified(variant: &super::model_knowledge::Variant) -> IdentificationDto {
    IdentificationDto {
        status: IdentificationStatus::Identified,
        variant_id: Some(variant.id.to_string()),
        label: Some(variant.label.to_string()),
        model_name: base_name(variant),
        reason: None,
    }
}

fn unidentified(reason: UiText) -> IdentificationDto {
    IdentificationDto {
        status: IdentificationStatus::Unidentified,
        variant_id: None,
        label: None,
        model_name: None,
        reason: Some(reason),
    }
}

/// El candidato de una variante, apuntando a ESTE archivo (el recomendador
/// toma la primera copia que encuentra; «Empezar con este» usa la de la
/// fila).
fn candidate_for(
    ranking: &[CandidateDto],
    variant_id: &str,
    path: Option<&str>,
) -> Option<CandidateDto> {
    let mut candidate = ranking.iter().find(|c| c.variant_id == variant_id)?.clone();
    if let Some(path) = path {
        candidate.present = true;
        candidate.present_path = Some(path.to_string());
        candidate.present_note = None;
    }
    Some(candidate)
}

/// Basalt: identificación + versión de un archivo.
fn identify_basalt(
    file: &ScannedModel,
    present: &[PresentBasalt],
) -> (
    IdentificationDto,
    VersionDto,
    Option<&'static BasaltPackDownload>,
) {
    let unknown = || VersionDto {
        status: VersionStatus::Unknown,
        detail: UiText::new("modelStudio.version.unknownUnidentified"),
    };
    let stem = file
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some((variant, pack)) = basalt_variant(&stem) else {
        return (
            unidentified(UiText::new("modelStudio.unidentified.notInTable")),
            unknown(),
            None,
        );
    };
    let path = file.path.to_string_lossy();
    let header_ok = present
        .iter()
        .find(|p| same_path(&p.path, &path))
        .is_some_and(|p| p.header_verified);
    if !header_ok {
        return (
            unidentified(
                UiText::new("modelStudio.unidentified.header").text("label", variant.label),
            ),
            unknown(),
            Some(pack),
        );
    }
    let Some(size) = file.size_bytes else {
        return (
            unidentified(
                UiText::new("modelStudio.unidentified.sizeUnknown").text("label", variant.label),
            ),
            unknown(),
            Some(pack),
        );
    };
    if size == pack.size_bytes {
        return (
            identified(variant),
            VersionDto {
                status: VersionStatus::Current,
                detail: UiText::new("modelStudio.version.current")
                    .text("commit", short(pack.revision)),
            },
            Some(pack),
        );
    }
    if let Some(version) = pack.earlier_versions.iter().find(|v| v.size_bytes == size) {
        return (
            identified(variant),
            VersionDto {
                status: VersionStatus::Earlier,
                detail: UiText::new("modelStudio.version.earlier")
                    .text("commit", short(version.revision))
                    .text("date", version.date)
                    .text("pinnedCommit", short(pack.revision)),
            },
            Some(pack),
        );
    }
    (
        unidentified(
            UiText::new("modelStudio.unidentified.sizeNotPublished").text("label", variant.label),
        ),
        unknown(),
        Some(pack),
    )
}

/// Ruta en la que la app deja un paquete descargado.
fn app_download_path(app_models_dir: &Path, pack: &BasaltPackDownload) -> PathBuf {
    app_models_dir
        .join("basalt")
        .join(pack.file_stem)
        .join(pack.file)
}

/// Ruta en la que la app deja un GGUF descargado (`gguf_dir` = `models/gguf`).
fn gguf_download_path(gguf_dir: &Path, pack: &GgufDownload) -> PathBuf {
    gguf_dir.join(pack.file_stem).join(pack.file)
}

/// Perfiles que usan este archivo.
fn profiles_using(profiles: &[FileProfileRef], engine_id: &str, path: &str) -> Vec<ProfileUseDto> {
    profiles
        .iter()
        .filter(|p| same_path(&p.model_path.to_string_lossy(), path))
        .map(|p| ProfileUseDto {
            engine_id: engine_id.to_string(),
            profile_id: p.id.clone(),
            profile_name: p.name.clone(),
        })
        .collect()
}

/// De dónde viene un archivo. `download` es donde la app lo habría dejado (solo
/// si está identificado).
fn file_origins(
    input: &InventoryInput<'_>,
    path: &str,
    download: Option<&Path>,
    used_by: &[ProfileUseDto],
) -> Vec<ModelOrigin> {
    let mut origins = Vec::new();
    if download.is_some_and(|expected| same_path(&expected.to_string_lossy(), path)) {
        origins.push(ModelOrigin::AppDownload);
    } else if input
        .app_models_dir
        .is_some_and(|dir| is_inside(path, &dir.to_string_lossy()))
    {
        origins.push(ModelOrigin::AppFolder);
    }
    if !used_by.is_empty() {
        origins.push(ModelOrigin::Profile);
    }
    if input.user_folders.iter().any(|f| is_inside(path, f)) {
        origins.push(ModelOrigin::UserFolder);
    }
    origins
}

/// Variante de la tabla de un `.gguf`, o por qué no es ninguna.
fn identify_gguf(
    found: &GgufFile,
) -> Result<
    (
        &'static super::model_knowledge::Variant,
        &'static GgufDownload,
    ),
    UiText,
> {
    if let Err(problem) = &found.header {
        return Err(super::llama::problem_text(problem.clone()).1);
    }
    let (variant, pack) = VARIANTS
        .iter()
        .find_map(|variant| match &variant.download {
            Download::Gguf(pack) if has_name(&found.file.path, pack.file) => Some((variant, pack)),
            _ => None,
        })
        .ok_or_else(|| UiText::new("modelStudio.unidentified.notInTable"))?;
    if found.is(pack) {
        Ok((variant, pack))
    } else {
        Err(UiText::new("modelStudio.unidentified.sizeNotPublished").text("label", variant.label))
    }
}

/// Fila de un `.gguf` (T7). Como las de Basalt, sin versiones anteriores: la
/// tabla no tiene ninguna.
fn gguf_row(input: &InventoryInput<'_>, found: &GgufFile) -> InventoryModelDto {
    let path = found.file.path.to_string_lossy().into_owned();
    let known = identify_gguf(found);
    let used_by = profiles_using(input.llama_profiles, super::llama::ENGINE_ID, &path);
    let download = match (&known, input.app_models_dir) {
        (Ok((_, pack)), Some(dir)) => Some(gguf_download_path(&dir.join("gguf"), pack)),
        _ => None,
    };
    let mut origins = file_origins(input, &path, download.as_deref(), &used_by);
    if is_inside(&path, input.strata_folder) {
        origins.push(ModelOrigin::StrataPlace);
    }
    let candidate = known
        .as_ref()
        .ok()
        .and_then(|(variant, _)| candidate_for(input.ranking, variant.id, Some(&path)));
    let start = match (&candidate, &known) {
        (Some(candidate), _) if candidate.eligible => Some(StartAction::Flow),
        // Uno dañado o incompleto no se puede poner en marcha.
        (_, Err(_)) if found.header.is_ok() => Some(StartAction::Assistant),
        _ => None,
    };
    let delete = origins.contains(&ModelOrigin::AppDownload);
    let hide = origins == [ModelOrigin::UserFolder];
    InventoryModelDto {
        key: format!("gguf:{}", path_key(&path)),
        engine: ModelEngine::LlamaCpp,
        name: found.file.name.clone(),
        hidden: hide && input.hidden.iter().any(|h| same_path(h, &path)),
        path,
        size_bytes: found.file.size_bytes,
        size_source: if found.file.size_bytes.is_some() {
            SizeSource::File
        } else {
            SizeSource::Unknown
        },
        origins,
        version: match &known {
            Ok((_, pack)) => VersionDto {
                status: VersionStatus::Current,
                detail: UiText::new("modelStudio.version.current")
                    .text("commit", short(pack.revision)),
            },
            Err(_) => VersionDto {
                status: VersionStatus::Unknown,
                detail: UiText::new("modelStudio.version.unknownUnidentified"),
            },
        },
        used_by,
        fit: candidate.as_ref().map(fit_of),
        actions: ActionsDto {
            start,
            update: None,
            pack_id: known
                .as_ref()
                .ok()
                .filter(|_| delete)
                .map(|(_, pack)| pack.file_stem.to_string()),
            delete,
            hide,
        },
        identification: match known {
            Ok((variant, _)) => identified(variant),
            Err(reason) => unidentified(reason),
        },
        candidate: candidate.filter(|_| start == Some(StartAction::Flow)),
    }
}

/// Construye las filas del inventario (PURO).
pub fn build_models(input: &InventoryInput<'_>) -> Vec<InventoryModelDto> {
    let mut rows: Vec<InventoryModelDto> = Vec::new();

    // ── Basalt ──
    let mut basalt_rows: Vec<(InventoryModelDto, Option<&'static BasaltPackDownload>)> = Vec::new();
    for file in input.basalt_files {
        let path = file.path.to_string_lossy().into_owned();
        let (identification, version, pack) = identify_basalt(file, input.present_basalt);
        let is_identified = identification.status == IdentificationStatus::Identified;

        let used_by = profiles_using(input.basalt_profiles, "basalt", &path);
        let expected = input
            .app_models_dir
            .zip(pack)
            .map(|(dir, pack)| app_download_path(dir, pack));
        let origins = file_origins(
            input,
            &path,
            expected.filter(|_| is_identified).as_deref(),
            &used_by,
        );

        let candidate = identification
            .variant_id
            .as_deref()
            .and_then(|id| candidate_for(input.ranking, id, Some(&path)));
        let fit = candidate.as_ref().map(fit_of);
        let start = match (&candidate, is_identified) {
            (Some(c), true) if c.eligible => Some(StartAction::Flow),
            (_, false) => Some(StartAction::Assistant),
            _ => None,
        };
        let delete = origins.contains(&ModelOrigin::AppDownload);
        let hide = origins == [ModelOrigin::UserFolder];
        let hidden = hide && input.hidden.iter().any(|h| same_path(h, &path));
        let row = InventoryModelDto {
            key: format!("basalt:{}", path_key(&path)),
            engine: ModelEngine::Basalt,
            name: file.name.clone(),
            path,
            size_bytes: file.size_bytes,
            size_source: if file.size_bytes.is_some() {
                SizeSource::File
            } else {
                SizeSource::Unknown
            },
            origins,
            identification,
            version,
            used_by,
            fit,
            actions: ActionsDto {
                start,
                update: None,
                pack_id: None,
                delete,
                hide,
            },
            hidden,
            candidate: candidate.filter(|_| start == Some(StartAction::Flow)),
        };
        basalt_rows.push((row, pack));
    }

    // Actualizar (D5): solo versiones anteriores y solo si no hay ya una copia
    // actual de ese paquete en el equipo.
    let current_packs: Vec<&str> = basalt_rows
        .iter()
        .filter(|(row, _)| row.version.status == VersionStatus::Current)
        .filter_map(|(_, pack)| pack.map(|p| p.file_stem))
        .collect();
    for (mut row, pack) in basalt_rows {
        if let Some(pack) = pack {
            if row.version.status == VersionStatus::Earlier
                && !current_packs.contains(&pack.file_stem)
            {
                row.actions.update = Some(if row.origins.contains(&ModelOrigin::AppDownload) {
                    UpdateAction::Replace
                } else {
                    UpdateAction::DownloadPublished
                });
            }
            if row.actions.update.is_some() || row.actions.delete {
                row.actions.pack_id = Some(pack.file_stem.to_string());
            }
        }
        rows.push(row);
    }

    rows.extend(input.gguf_files.iter().map(|file| gguf_row(input, file)));

    // ── Strata ──
    for config in input.strata_configs {
        let single = std::slice::from_ref(config);
        let matching: Vec<&StrataModelRow> = CATALOG
            .iter()
            .filter(|row| super::strata_models::find_run_config_for_row(single, row).is_some())
            .collect();
        let unique = match matching.as_slice() {
            [row] => super::strata_models::find_run_config_for_row(input.strata_configs, row)
                .filter(|found| found.path == config.path)
                .map(|_| *row),
            _ => None,
        };
        let name = config
            .model_name
            .clone()
            .unwrap_or_else(|| config.tag.clone());
        let Some((row, variant)) = unique.and_then(|row| strata_variant(row).map(|v| (row, v)))
        else {
            let reason = if matching.is_empty() {
                UiText::new("modelStudio.unidentified.strataNoMatch")
                    .text("tag", config.tag.clone())
            } else {
                UiText::new("modelStudio.unidentified.strataAmbiguous")
                    .text("tag", config.tag.clone())
            };
            rows.push(InventoryModelDto {
                key: format!("strata:config:{}", path_key(&config.path)),
                engine: ModelEngine::Strata,
                name,
                path: config.path.clone(),
                size_bytes: None,
                size_source: SizeSource::Unknown,
                origins: vec![ModelOrigin::StrataPlace],
                identification: unidentified(reason),
                version: VersionDto {
                    status: VersionStatus::Unknown,
                    detail: UiText::new("modelStudio.version.unknownUnidentified"),
                },
                used_by: Vec::new(),
                fit: None,
                actions: ActionsDto {
                    start: None,
                    update: None,
                    pack_id: None,
                    delete: false,
                    hide: false,
                },
                hidden: false,
                candidate: None,
            });
            continue;
        };
        let used_by: Vec<ProfileUseDto> = input
            .strata_profiles
            .iter()
            .filter(|p| p.family == row.family && p.model == row.model)
            .map(|p| ProfileUseDto {
                engine_id: "strata".to_string(),
                profile_id: p.id.clone(),
                profile_name: p.name.clone(),
            })
            .collect();
        let candidate = candidate_for(input.ranking, variant.id, None);
        let fit = candidate.as_ref().map(fit_of);
        let start = candidate
            .as_ref()
            .filter(|c| c.eligible)
            .map(|_| StartAction::Flow);
        let documented = row
            .download_total_gb()
            .map(|gb| (gb * super::strata_models::GB).round() as u64);
        rows.push(InventoryModelDto {
            key: format!("strata:{}/{}", row.family, row.model),
            engine: ModelEngine::Strata,
            name: row.label.to_string(),
            path: config.path.clone(),
            size_bytes: documented,
            size_source: if documented.is_some() {
                SizeSource::Documented
            } else {
                SizeSource::Unknown
            },
            origins: vec![ModelOrigin::StrataPlace],
            identification: identified(variant),
            version: VersionDto {
                status: VersionStatus::Unknown,
                detail: UiText::new("modelStudio.version.unknownStrata"),
            },
            used_by,
            fit,
            actions: ActionsDto {
                start,
                update: None,
                pack_id: None,
                delete: false,
                hide: false,
            },
            hidden: false,
            candidate: candidate.filter(|_| start.is_some()),
        });
    }

    // Orden estable: visibles antes que quitados, identificados antes, y por
    // nombre.
    rows.sort_by(|a, b| {
        (
            a.hidden,
            a.identification.status == IdentificationStatus::Unidentified,
            a.name.to_lowercase(),
            a.key.clone(),
        )
            .cmp(&(
                b.hidden,
                b.identification.status == IdentificationStatus::Unidentified,
                b.name.to_lowercase(),
                b.key.clone(),
            ))
    });
    rows
}

/// Estado de cada carpeta recordada (E/S de solo lectura).
pub fn folders_dto(file: &ModelFoldersFile) -> ModelFoldersDto {
    ModelFoldersDto {
        folders: file
            .folders
            .iter()
            .map(
                |folder| match super::model_folders::validate_folder(Path::new(folder)) {
                    Ok(()) => ModelFolderDto {
                        path: folder.clone(),
                        status: FolderStatus::Ok,
                        reason: None,
                    },
                    Err(error) => ModelFolderDto {
                        path: folder.clone(),
                        status: if error.code == "notAFolder" {
                            FolderStatus::Missing
                        } else {
                            FolderStatus::Unavailable
                        },
                        reason: Some(error.message),
                    },
                },
            )
            .collect(),
        hidden: file.hidden.clone(),
        max_folders: super::model_folders::MAX_FOLDERS,
    }
}

// ---------------------------------------------------------------------------
// Borrado y uso (E/S con alcance cerrado)
// ---------------------------------------------------------------------------

/// Qué tiene en marcha el supervisor (solo uno, sea de Basalt o de llama.cpp).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunningModel {
    Idle,
    /// En marcha con un perfil: su ruta de modelo.
    Profile {
        name: String,
        model_path: PathBuf,
    },
    /// En marcha sin perfil atribuible (o el perfil ya no existe):
    /// fail-closed, no se toca ningún modelo.
    Unattributed,
}

/// ¿El motor en marcha usa este archivo? (`Some` = bloqueado, con motivo).
pub fn in_use_block(running: &RunningModel, target: &Path) -> Option<UiText> {
    match running {
        RunningModel::Idle => None,
        RunningModel::Profile { name, model_path } => {
            same_path(&model_path.to_string_lossy(), &target.to_string_lossy())
                .then(|| UiText::new("modelStudio.error.inUse").text("profile", name.clone()))
        }
        RunningModel::Unattributed => Some(UiText::new("modelStudio.error.inUseUnattributed")),
    }
}

/// Archivo de la app de un paquete, comprobado: existe, no es un enlace, está
/// dentro del ámbito y es una versión publicada (cabecera + tamaño).
/// Devuelve su tamaño.
pub fn checked_app_download(
    paths: &ModelPaths,
    pack: &BasaltPackDownload,
) -> Result<(PathBuf, u64), ModelInventoryError> {
    let file = paths.basalt_dir.join(pack.file_stem).join(pack.file);
    let published: Vec<u64> = std::iter::once(pack.size_bytes)
        .chain(pack.earlier_versions.iter().map(|v| v.size_bytes))
        .collect();
    let size = check_published_file(&file, &published)?;
    Ok((file, size))
}

/// Comprobación del archivo (separada para probarla con tamaños pequeños):
/// existe, no es un enlace, está en el ámbito, tiene cabecera válida y uno de
/// los tamaños publicados. Devuelve su tamaño.
pub fn check_published_file(
    file: &Path,
    published_sizes: &[u64],
) -> Result<u64, ModelInventoryError> {
    let not_app = || {
        ModelInventoryError::new(
            "notAppDownload",
            UiText::new("modelStudio.error.notAppDownload").text("path", file.to_string_lossy()),
        )
    };
    if super::scope::scope_block(&file, true).is_some() {
        return Err(not_app());
    }
    let meta = match std::fs::symlink_metadata(&file) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ModelInventoryError::new(
                "notFound",
                UiText::new("modelStudio.error.notFound").text("path", file.to_string_lossy()),
            ));
        }
        Err(_) => return Err(not_app()),
    };
    if !meta.is_file() {
        return Err(not_app());
    }
    let size = meta.len();
    let name = file.to_string_lossy();
    let header = super::basalt_model_download::check_model_header(&name, file);
    if !published_sizes.contains(&size) || header != super::system_facts::ModelHeaderCheck::Verified
    {
        return Err(not_app());
    }
    Ok(size)
}

/// Borra un archivo descargado por la app pasando por la papelera propia.
/// Devuelve si quedó pendiente de limpieza (no se pudo borrar ahora).
pub fn delete_via_trash(
    paths: &ModelPaths,
    file: &Path,
    stamp_ms: u64,
) -> Result<bool, ModelInventoryError> {
    let storage = |error: std::io::Error| {
        ModelInventoryError::new(
            "storage",
            UiText::new("modelStudio.error.storage").text("error", error.to_string()),
        )
    };
    let trash = paths.trash_dir();
    std::fs::create_dir_all(&trash).map_err(storage)?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parked = trash.join(format!("{name}.{stamp_ms}.deleting"));
    std::fs::rename(file, &parked).map_err(storage)?;
    // La carpeta del paquete, si quedó vacía (si no, se deja tal cual).
    if let Some(dir) = file.parent() {
        let _ = std::fs::remove_dir(dir);
    }
    Ok(super::install::remove_path_no_follow(&parked).is_err())
}

/// Borra lo que acompañaba a un modelo que ya se ha borrado: solo los archivos de la tabla,
/// a su lado y con el tamaño publicado (T12). Devuelve si quedó algo pendiente y cuánto se
/// ha liberado. Que falle no es un error: el modelo ya no está.
fn delete_companions(
    paths: &ModelPaths,
    model: &Path,
    companions: &[GgufCompanion],
    stamp_ms: u64,
) -> (bool, u64) {
    let (mut pending, mut freed) = (false, 0);
    for companion in companions {
        let file = model.with_file_name(companion.file);
        if !super::companions::is_whole(&file, companion.size_bytes) {
            continue;
        }
        match delete_via_trash(paths, &file, stamp_ms) {
            Ok(left) => {
                pending |= left;
                freed += companion.size_bytes;
            }
            Err(_) => pending = true,
        }
    }
    (pending, freed)
}

/// Vacía la papelera propia de los modelos al arrancar (sin seguir enlaces;
/// solo dentro de `models/.trash`).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
pub fn cleanup_trash(paths: &ModelPaths) -> Vec<String> {
    let trash = paths.trash_dir();
    let mut problems = Vec::new();
    let Ok(entries) = std::fs::read_dir(&trash) else {
        return problems;
    };
    for entry in entries.flatten() {
        if let Err(error) = super::install::remove_path_no_follow(&entry.path()) {
            problems.push(format!("{}: {error}", entry.path().display()));
        }
    }
    problems
}

// ---------------------------------------------------------------------------
// Comandos IPC
// ---------------------------------------------------------------------------

fn task_failed(error: impl std::fmt::Display) -> ModelInventoryError {
    ModelInventoryError::new(
        "internal",
        UiText::new("modelStudio.error.taskFailed").text("error", error.to_string()),
    )
}

/// Los perfiles de llama.cpp, con lo que el inventario necesita.
fn llama_profile_refs(profiles: Vec<super::llama::StoredLlamaProfile>) -> Vec<FileProfileRef> {
    profiles
        .into_iter()
        .map(|stored| FileProfileRef {
            id: stored.profile.id,
            name: stored.profile.name,
            model_path: PathBuf::from(stored.profile.model_path),
        })
        .collect()
}

/// Los perfiles guardados de los tres motores, con lo justo para saber qué
/// modelo usa cada uno.
#[derive(Debug, Clone, Default)]
pub(crate) struct SavedProfiles {
    pub basalt: Vec<FileProfileRef>,
    pub strata: Vec<StrataProfileRef>,
    pub llama: Vec<FileProfileRef>,
    /// Los de Basalt no se pudieron leer.
    pub warning: Option<UiText>,
}

impl SavedProfiles {
    /// Qué modelo del catálogo usa cada perfil.
    pub fn variants(&self) -> Vec<super::recommender::ProfileVariant> {
        let by_file: Vec<(String, PathBuf)> = self
            .basalt
            .iter()
            .chain(&self.llama)
            .map(|p| (p.id.clone(), p.model_path.clone()))
            .collect();
        let strata: Vec<(String, String, String)> = self
            .strata
            .iter()
            .map(|p| (p.id.clone(), p.family.clone(), p.model.clone()))
            .collect();
        super::recommender::profile_variants(&by_file, &strata)
    }
}

/// Los leen por aquí el recomendador y Rendimiento (T6): con los mismos
/// perfiles, cada respuesta cuenta para el mismo modelo en los dos. Uno dañado
/// se salta: lo declara Motores.
pub(crate) fn saved_profiles(
    store: &super::store::ProfileStore,
    strata_store: &super::strata_service::StrataProfileStore,
    llama_store: &super::llama::LlamaProfileStore,
) -> SavedProfiles {
    let (basalt, warning) = match store.scan() {
        Ok(scan) => (
            scan.profiles
                .into_iter()
                .map(|r| FileProfileRef {
                    id: r.profile.id,
                    name: r.profile.name,
                    model_path: r.profile.model_path,
                })
                .collect(),
            None,
        ),
        Err(error) => (
            Vec::new(),
            Some(UiText::new("guided.scan.profilesUnreadable").text("error", error.to_string())),
        ),
    };
    let strata = strata_store
        .scan()
        .map(|scan| {
            scan.profiles
                .into_iter()
                .map(|r| StrataProfileRef {
                    id: r.profile.id,
                    name: r.profile.name,
                    family: r.profile.family,
                    model: r.profile.model,
                })
                .collect()
        })
        .unwrap_or_default();
    SavedProfiles {
        basalt,
        strata,
        llama: llama_store
            .scan()
            .map(|scan| llama_profile_refs(scan.profiles))
            .unwrap_or_default(),
        warning,
    }
}

fn running_model(app: &tauri::AppHandle) -> RunningModel {
    use crate::processes::{Supervisor, SupervisorState};
    use tauri::Manager;
    let supervisor = app.state::<std::sync::Arc<Supervisor>>();
    let status = supervisor.status();
    if !matches!(
        status.state,
        SupervisorState::Starting | SupervisorState::Ready | SupervisorState::Stopping
    ) {
        return RunningModel::Idle;
    }
    if let Some(id) = status
        .run_label
        .as_deref()
        .filter(|id| super::llama::owns(id))
    {
        let store = app.state::<super::llama::LlamaProfileStore>();
        return match store.get(id) {
            Ok(stored) => RunningModel::Profile {
                name: stored.profile.name,
                model_path: PathBuf::from(stored.profile.model_path),
            },
            Err(_) => RunningModel::Unattributed,
        };
    }
    let store = app.state::<super::store::ProfileStore>();
    match status.run_label.as_deref().map(|id| store.get(id)) {
        Some(Ok(stored)) => RunningModel::Profile {
            name: stored.profile.name,
            model_path: stored.profile.model_path,
        },
        _ => RunningModel::Unattributed,
    }
}

/// Lo que el inventario y el catálogo leen del equipo: perfiles, carpetas
/// recordadas, la búsqueda acotada y la evaluación del recomendador de todas
/// las variantes con las respuestas dadas. «Empezar», «Mis modelos» y el
/// catálogo pasan TODOS por aquí (T6): una sola fuente.
pub(crate) struct Evaluation {
    pub gathered: super::recommender::Gathered,
    pub recommendation: super::recommender::RecommendationDto,
    pub basalt_profiles: Vec<FileProfileRef>,
    pub strata_profiles: Vec<StrataProfileRef>,
    pub llama_profiles: Vec<FileProfileRef>,
    pub folders: ModelFoldersDto,
    pub folders_error: Option<UiText>,
    pub app_models_dir: Option<PathBuf>,
    /// Avisos de la lectura de perfiles (los de la búsqueda van en `gathered`).
    pub warnings: Vec<UiText>,
}

/// Evalúa el equipo (solo lectura; la búsqueda, en un hilo bloqueante).
pub(crate) async fn evaluate_here(
    app: &tauri::AppHandle,
    cache: &crate::system::cache::SystemFactsCache,
    store: &super::store::ProfileStore,
    strata_store: &super::strata_service::StrataProfileStore,
    storage: &std::sync::Arc<crate::storage::StorageState>,
    folders_store: &super::model_folders::ModelFoldersStore,
    answers: &super::recommender::Answers,
) -> Result<Evaluation, ModelInventoryError> {
    use tauri::Manager;
    let facts = crate::system::ipc::resolve_system_facts(app, cache, false)
        .await
        .map_err(|message| ModelInventoryError::new("internal", message))?
        .facts;
    let mut warnings: Vec<UiText> = Vec::new();
    let SavedProfiles {
        basalt: basalt_profiles,
        strata: strata_profiles,
        llama: llama_profiles,
        warning,
    } = saved_profiles(
        store,
        strata_store,
        &app.state::<super::llama::LlamaProfileStore>(),
    );
    warnings.extend(warning);
    let (folders_file, folders_error) = match folders_store.load() {
        Ok(file) => (file, None),
        Err(error) => (ModelFoldersFile::default(), Some(error.message)),
    };
    let base = app.path().app_local_data_dir().ok();
    let app_models_dir = base.as_ref().map(|b| b.join("models"));
    let engines_root = super::install::app_installation_root(app);
    let storage = std::sync::Arc::clone(storage);
    let gather_profiles: Vec<(String, PathBuf)> = basalt_profiles
        .iter()
        .map(|p| (p.id.clone(), p.model_path.clone()))
        .collect();
    let gather_llama: Vec<(String, PathBuf)> = llama_profiles
        .iter()
        .map(|p| (p.id.clone(), p.model_path.clone()))
        .collect();
    let gather_strata: Vec<(String, String, String)> = strata_profiles
        .iter()
        .map(|p| (p.id.clone(), p.family.clone(), p.model.clone()))
        .collect();
    let (probed, visited) = (facts.clone(), app.clone());
    let (gathered, folders) = tauri::async_runtime::spawn_blocking(move || {
        let here = super::machine_log::measured_here(&visited, &probed);
        let folders = folders_dto(&folders_file);
        let usable: Vec<PathBuf> = folders
            .folders
            .iter()
            .filter(|f| f.status == FolderStatus::Ok)
            .map(|f| PathBuf::from(&f.path))
            .collect();
        let gathered = super::recommender::gather_local(super::recommender::GatherRequest {
            basalt_profiles: gather_profiles,
            strata_profiles: gather_strata,
            llama_profiles: gather_llama,
            app_local_data: base,
            engines_root,
            speed_rows: storage
                .speed_samples(super::recommender::SPEED_SAMPLES_READ)
                .into_iter()
                .filter(|row| here.includes(row.created_at_ms))
                .collect(),
            usage_rows: storage.answer_counts(),
            user_folders: usable,
        })
        .with_strata_ggufs();
        (gathered, folders)
    })
    .await
    .map_err(task_failed)?;
    let basalt_manifest = super::manifest::load_builtin("basalt").ok().flatten();
    let strata_manifest = super::manifest::load_builtin("strata").ok().flatten();
    let llama_manifest = super::manifest::load_builtin(super::llama::ENGINE_ID)
        .ok()
        .flatten();
    let recommendation = super::recommender::recommend(&gathered.input(
        &facts,
        answers,
        basalt_manifest.as_ref(),
        strata_manifest.as_ref(),
        llama_manifest.as_ref(),
    ));
    Ok(Evaluation {
        gathered,
        recommendation,
        basalt_profiles,
        strata_profiles,
        llama_profiles,
        folders,
        folders_error,
        app_models_dir,
        warnings,
    })
}

/// Comando IPC: el inventario completo. Solo lectura.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_inventory(
    app: tauri::AppHandle,
    cache: tauri::State<'_, crate::system::cache::SystemFactsCache>,
    store: tauri::State<'_, super::store::ProfileStore>,
    strata_store: tauri::State<'_, super::strata_service::StrataProfileStore>,
    storage: tauri::State<'_, std::sync::Arc<crate::storage::StorageState>>,
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
) -> Result<ModelInventoryDto, ModelInventoryError> {
    let Evaluation {
        gathered,
        recommendation,
        basalt_profiles,
        strata_profiles,
        llama_profiles,
        folders,
        folders_error,
        app_models_dir,
        mut warnings,
    } = evaluate_here(
        &app,
        &cache,
        &store,
        &strata_store,
        &storage,
        &folders_store,
        // El inventario no ordena: el encaje no depende de las respuestas.
        &super::recommender::Answers::for_everything(),
    )
    .await?;
    let usable_folders: Vec<String> = folders
        .folders
        .iter()
        .filter(|f| f.status == FolderStatus::Ok)
        .map(|f| f.path.clone())
        .collect();
    let models = build_models(&InventoryInput {
        basalt_files: &gathered.basalt_scan.models,
        present_basalt: &gathered.present_basalt,
        strata_configs: &gathered.strata_scan.run_configs,
        basalt_profiles: &basalt_profiles,
        strata_profiles: &strata_profiles,
        gguf_files: &gathered.gguf_files,
        llama_profiles: &llama_profiles,
        strata_folder: &gathered.strata_scan.data_folder.path,
        app_models_dir: app_models_dir.as_deref(),
        user_folders: &usable_folders,
        hidden: &folders.hidden,
        ranking: &recommendation.ranking,
    });
    warnings.extend(
        gathered
            .basalt_scan
            .warnings
            .iter()
            .map(|w| w.message.clone()),
    );
    warnings.extend(gathered.gguf_warnings.iter().cloned());
    warnings.extend(gathered.strata_scan.warnings.iter().cloned());
    Ok(ModelInventoryDto {
        schema_version: SCHEMA_VERSION,
        scanned_at_ms: super::basalt::now_ms(),
        hidden_count: models.iter().filter(|m| m.hidden).count(),
        models,
        folders,
        folders_error,
        app_models_dir: app_models_dir.map(|d| d.to_string_lossy().into_owned()),
        warnings,
        truncated: gathered.basalt_scan.truncated || gathered.gguf_truncated,
        limits: super::guided::MODEL_SCAN_LIMITS,
    })
}

/// Comando IPC: carpetas recordadas (con su estado).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_folders_list(
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
) -> Result<ModelFoldersDto, ModelInventoryError> {
    let file = folders_store.load()?;
    Ok(folders_dto(&file))
}

/// Comando IPC: recuerda una carpeta elegida con el diálogo nativo.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_folders_add(
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
    path: String,
) -> Result<ModelFoldersDto, ModelInventoryError> {
    let file = folders_store.add_folder(&path)?;
    Ok(folders_dto(&file))
}

/// Comando IPC: deja de buscar en una carpeta (no toca archivos).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_folders_remove(
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
    path: String,
) -> Result<ModelFoldersDto, ModelInventoryError> {
    let file = folders_store.remove_folder(&path)?;
    Ok(folders_dto(&file))
}

/// Comando IPC: quita (o devuelve) un modelo de la lista (no toca archivos).
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_set_hidden(
    folders_store: tauri::State<'_, super::model_folders::ModelFoldersStore>,
    path: String,
    hidden: bool,
) -> Result<ModelFoldersDto, ModelInventoryError> {
    let file = folders_store.set_hidden(&path, hidden)?;
    Ok(folders_dto(&file))
}

/// Libera la plaza compartida al salir.
struct GateHold<'a>(&'a super::operation::OperationGate);

impl Drop for GateHold<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// Comando IPC: borra un paquete descargado por la app (D2, D3). La interfaz
/// solo envía el identificador del paquete.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_delete(
    app: tauri::AppHandle,
    gate: tauri::State<'_, std::sync::Arc<super::operation::OperationGate>>,
    store: tauri::State<'_, super::store::ProfileStore>,
    pack_id: String,
    remove_profiles: bool,
) -> Result<ModelDeleteReportDto, ModelInventoryError> {
    let gguf = gguf_pack(&pack_id);
    let basalt = basalt_pack(&pack_id);
    if gguf.is_none() && basalt.is_none() {
        return Err(ModelInventoryError::new(
            "unknownPack",
            UiText::new("modelStudio.error.unknownPack").text("pack", pack_id.clone()),
        ));
    }
    let paths = super::basalt_model_download::app_model_paths(&app)
        .map_err(|error| ModelInventoryError::new(error.code(), error.text()))?;
    let gate: &super::operation::OperationGate = gate.inner().as_ref();
    gate.try_acquire(super::operation::OperationKind::BasaltModel)
        .map_err(|occupant| {
            ModelInventoryError::new(
                "operationInProgress",
                UiText::new("modelStudio.error.operationInProgress")
                    .ui("operation", occupant.label()),
            )
        })?;
    let _hold = GateHold(gate);
    let (file, mut size) = match (basalt, gguf) {
        (Some(pack), _) => checked_app_download(&paths, pack)?,
        (None, Some(pack)) => {
            let file = gguf_download_path(&paths.gguf_dir(), pack);
            let size = check_published_file(&file, &[pack.size_bytes])?;
            (file, size)
        }
        (None, None) => unreachable!("comprobado arriba"),
    };
    if let Some(reason) = in_use_block(&running_model(&app), &file) {
        return Err(ModelInventoryError::new("inUse", reason));
    }
    let unreadable = |error: UiText| {
        ModelInventoryError::new(
            "profilesUnreadable",
            UiText::new("modelStudio.error.profilesUnreadable").ui("error", error),
        )
    };
    let llama_store = tauri::Manager::state::<super::llama::LlamaProfileStore>(&app);
    let (engine_id, profiles) = if gguf.is_some() {
        let stored = llama_store
            .list()
            .map_err(|error| unreadable(error.text()))?;
        (super::llama::ENGINE_ID, llama_profile_refs(stored))
    } else {
        let refs = store
            .list()
            .map_err(|error| unreadable(error.text()))?
            .into_iter()
            .map(|r| FileProfileRef {
                id: r.profile.id,
                name: r.profile.name,
                model_path: r.profile.model_path,
            })
            .collect();
        ("basalt", refs)
    };
    let users = profiles_using(&profiles, engine_id, &file.to_string_lossy());
    let (pending_cleanup, extra) = {
        let paths = paths.clone();
        let file = file.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let now = super::basalt::now_ms();
            let pending = delete_via_trash(&paths, &file, now)?;
            let (left, extra) = gguf.map_or((false, 0), |pack| {
                delete_companions(&paths, &file, pack.companions, now)
            });
            Ok::<_, ModelInventoryError>((pending || left, extra))
        })
        .await
        .map_err(task_failed)??
    };
    size += extra;
    let mut removed_profiles = Vec::new();
    let mut kept_profiles = Vec::new();
    let mut profile_errors = Vec::new();
    for user in users {
        if !remove_profiles {
            kept_profiles.push(user);
            continue;
        }
        let removed = if gguf.is_some() {
            llama_store
                .delete(&user.profile_id)
                .map(drop)
                .map_err(|e| e.text())
        } else {
            store
                .delete(&user.profile_id)
                .map(drop)
                .map_err(|e| e.text())
        };
        match removed {
            Ok(()) => removed_profiles.push(user),
            Err(error) => profile_errors.push(
                UiText::new("modelStudio.delete.profileNotRemoved")
                    .text("profile", user.profile_name.clone())
                    .ui("error", error),
            ),
        }
    }
    Ok(ModelDeleteReportDto {
        pack_id,
        path: file.to_string_lossy().into_owned(),
        freed_bytes: size,
        pending_cleanup,
        removed_profiles,
        kept_profiles,
        profile_errors,
    })
}

/// Comando IPC: «Actualizar a la versión publicada» de un paquete de la app
/// (D5): descarga la versión fijada y sustituye a la anterior. Mismo
/// progreso, cancelación y errores que `basalt_model_download`.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn model_update(
    app: tauri::AppHandle,
    manager: tauri::State<'_, super::basalt_model_download::BasaltModelDownloadManager>,
    pack_id: String,
    on_progress: tauri::ipc::Channel<BasaltDownloadProgressDto>,
) -> Result<BasaltDownloadReport, BasaltDownloadCommandError> {
    let pack = basalt_pack(&pack_id)
        .ok_or_else(|| BasaltModelDownloadError::UnknownPack(pack_id.clone()))?;
    let spec = PackSpec::from_table(pack)
        .ok_or_else(|| BasaltModelDownloadError::UnknownPack(pack_id.clone()))?;
    let paths = super::basalt_model_download::app_model_paths(&app)?;
    let target = paths.final_file(&spec);
    if let Some(reason) = in_use_block(&running_model(&app), &target) {
        return Err(BasaltDownloadCommandError {
            code: "inUse".to_string(),
            message: reason,
            detail: None,
            resumable: false,
        });
    }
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
    let snapshot = std::sync::Arc::clone(&guard.progress);
    let progress = move |dto: BasaltDownloadProgressDto| {
        if let Ok(mut last) = snapshot.lock() {
            *last = Some(dto.clone());
        }
        let _ = on_progress.send(dto);
    };
    let earlier: Vec<u64> = pack.earlier_versions.iter().map(|v| v.size_bytes).collect();
    let clock = super::basalt::now_ms;
    let http = super::basalt_model_download::HfModelHttp::new();
    let ctx = super::basalt_model_download::DownloadContext {
        http: &http,
        paths: &paths,
        free_bytes,
        cancel: Some(&guard.cancel),
        progress: &progress,
        clock: &clock,
        replace_earlier: &earlier,
    };
    let result = super::basalt_model_download::download_pack(&spec, &ctx).await;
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

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("modelStudio.unidentified.notInTable", &[]),
    UiCode::new(
        "modelStudio.unidentified.header",
        &[("label", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.unidentified.sizeUnknown",
        &[("label", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.unidentified.sizeNotPublished",
        &[("label", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.unidentified.strataNoMatch",
        &[("tag", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.unidentified.strataAmbiguous",
        &[("tag", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.version.current",
        &[("commit", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.version.earlier",
        &[
            ("commit", ParamKind::Text),
            ("date", ParamKind::Text),
            ("pinnedCommit", ParamKind::Text),
        ],
    ),
    UiCode::new("modelStudio.version.unknownStrata", &[]),
    UiCode::new("modelStudio.version.unknownUnidentified", &[]),
    UiCode::new("modelStudio.fit.fits", &[]),
    UiCode::new("modelStudio.fit.notEligible", &[]),
    UiCode::new("modelStudio.error.inUse", &[("profile", ParamKind::Text)]),
    UiCode::new("modelStudio.error.inUseUnattributed", &[]),
    UiCode::new(
        "modelStudio.error.notAppDownload",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new("modelStudio.error.notFound", &[("path", ParamKind::Text)]),
    UiCode::new("modelStudio.error.storage", &[("error", ParamKind::Text)]),
    UiCode::new(
        "modelStudio.error.unknownPack",
        &[("pack", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.error.operationInProgress",
        &[("operation", ParamKind::UiText)],
    ),
    UiCode::new(
        "modelStudio.error.profilesUnreadable",
        &[("error", ParamKind::UiText)],
    ),
    UiCode::new(
        "modelStudio.error.taskFailed",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "modelStudio.delete.profileNotRemoved",
        &[("profile", ParamKind::Text), ("error", ParamKind::UiText)],
    ),
];

#[cfg(test)]
mod tests;
