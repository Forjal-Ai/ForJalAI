//! Política de ÁMBITO AUTORIZADO de las rutas consultadas (compartida).
//!
//! Origen: el ámbito endurecido del descubrimiento de instalaciones (T1.2),
//! extraído a este módulo compartido para que cualquier lectura de rutas del
//! equipo (descubrimiento, comprobación de dependencias de T1.4C) aplique la
//! MISMA política sin duplicar lógica. El descubrimiento (T1.2) fue el primer
//! consumidor y sigue siéndolo; la comprobación de dependencias (T1.4C) lo
//! reutiliza tal cual.
//!
//! Reglas (idénticas a las documentadas en T1.2):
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
//!
//! **Límite de concurrencia del sistema de archivos (declarado, heredado de
//! T1.2)**: la comprobación previa NO constituye una garantía atómica frente
//! a sustituciones simultáneas de rutas (un proceso externo podría sustituir
//! un componente entre la comprobación y la consulta). Quien consulta declara
//! lo que observó en el momento de la comprobación.

use std::path::{Path, PathBuf};

use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Atributo Win32 `FILE_ATTRIBUTE_REPARSE_POINT` (junctions y enlaces
/// simbólicos): nunca se desciende a través de él.
pub(crate) const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// Tipos de unidad de `GetDriveTypeW`. Solo los tipos demostrablemente locales
/// (`REMOVABLE`, `FIXED`, `CDROM`, `RAMDISK`) pasan la comprobación de ámbito;
/// `REMOTE` es red y `UNKNOWN`/`NO_ROOT_DIR` (y cualquier otro valor) no son
/// demostrablemente locales: se rechazan (fail-closed).
const DRIVE_UNKNOWN: u32 = 0;
const DRIVE_NO_ROOT_DIR: u32 = 1;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

/// Tipos de unidad considerados localmente demostrables.
const LOCAL_DRIVE_TYPES: [u32; 4] = [DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK];

/// Motivo por el cual una ruta queda fuera del ámbito autorizado. El ámbito
/// nunca consulta el motivo: solo declara.
#[derive(Debug)]
pub(crate) enum ScopeBlock {
    /// Ruta relativa: no hay ámbito local demostrable.
    RelativePath,
    /// Ruta de red (UNC): no se consultan recursos remotos.
    Network,
    /// La ruta reside en una unidad remota (no se consultan recursos remotos).
    RemoteDrive,
    /// La unidad no es demostrablemente local (tipo desconocido, sin raíz de
    /// unidad consultable o tipo no previsto): fail-closed.
    UnknownDrive,
    /// Componente de la ruta que es un punto de reanálisis (junction, enlace
    /// simbólico u otro tipo de reparse point): atravesarlo permitiría salir
    /// del ámbito autorizado.
    ReparsePoint(PathBuf),
    /// Componente de la ruta cuyo estado no pudo comprobarse de forma segura
    /// (fallo del sistema que no permite afirmar que no es un enlace):
    /// fail-closed.
    Unverifiable(PathBuf),
}

impl ScopeBlock {
    /// Motivo del bloqueo como texto con código (T3b): lo redacta el front.
    pub(crate) fn ui_reason(&self) -> UiText {
        match self {
            Self::RelativePath => UiText::new("scope.reason.relative"),
            Self::Network => UiText::new("scope.reason.network"),
            Self::RemoteDrive => UiText::new("scope.reason.remoteDrive"),
            Self::UnknownDrive => UiText::new("scope.reason.unknownDrive"),
            Self::ReparsePoint(component) => {
                UiText::new("scope.reason.link").text("path", component.to_string_lossy())
            }
            Self::Unverifiable(component) => {
                UiText::new("scope.reason.unverifiable").text("path", component.to_string_lossy())
            }
        }
    }
}

/// Registro de los textos de este módulo (T3b, 4b-2).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("scope.reason.relative", &[]),
    UiCode::new("scope.reason.network", &[]),
    UiCode::new("scope.reason.remoteDrive", &[]),
    UiCode::new("scope.reason.unknownDrive", &[]),
    UiCode::new("scope.reason.link", &[("path", ParamKind::Text)]),
    UiCode::new("scope.reason.unverifiable", &[("path", ParamKind::Text)]),
];

/// Comprueba el ámbito autorizado de una ruta antes de cualquier consulta:
/// relatividad, red (UNC), tipo de unidad y componentes de la ruta.
///
/// El orden importa y es deliberado:
/// 1. La relatividad y la red se deciden sin tocar el disco.
/// 2. El tipo de unidad se consulta localmente (`GetDriveTypeW`, sin E/S de
///    red): una unidad remota o no demostrablemente local se rechaza antes
///    que cualquier consulta a su contenido.
/// 3. Los componentes se recorren **de la raíz hacia el destino**: consultar
///    un descendiente primero haría que Windows atravesara una junction
///    intermedia antes de detectarla. Al detenerse el recorrido (enlace,
///    ancestro no comprobable de forma segura o ruta muerta), no se consulta
///    nada por debajo.
///
/// `include_final` indica si el último componente también se comprueba (las
/// raíces sí; el archivo final de un ejecutable candidato se comprueba aparte
/// con sus metadatos).
pub(crate) fn scope_block(path: &Path, include_final: bool) -> Option<ScopeBlock> {
    // Rutas relativas: fuera del ámbito (no hay unidad ni ámbito demostrable).
    if !path.is_absolute() {
        return Some(ScopeBlock::RelativePath);
    }
    // Recursos de red (UNC, también en forma verbatim): no se consultan.
    if is_unc(path) {
        return Some(ScopeBlock::Network);
    }
    // Tipo de unidad: remota o no demostrablemente local, fuera.
    if let Some(block) = drive_block(path) {
        return Some(block);
    }
    // Componentes de la raíz hacia el destino.
    match reparse_component_walk(path, include_final) {
        ComponentWalk::Clear => None,
        ComponentWalk::ReparsePoint(component) => Some(ScopeBlock::ReparsePoint(component)),
        ComponentWalk::Unverifiable(component) => Some(ScopeBlock::Unverifiable(component)),
    }
}

/// Resultado del recorrido de los componentes de una ruta (de la raíz hacia
/// el destino).
enum ComponentWalk {
    /// Sin puntos de reanálisis: la ruta es comprobable (o está muerta: un
    /// componente que no puede existir corta el recorrido y no hay escape que
    /// comprobar; el estado lo declara la verificación normal).
    Clear,
    /// Detenido en un componente que es un punto de reanálisis.
    ReparsePoint(PathBuf),
    /// Detenido en un componente cuyo estado no pudo comprobarse de forma
    /// segura (fail-closed: no se puede afirmar que no sea un enlace).
    Unverifiable(PathBuf),
}

/// Recorre los componentes de una ruta **de la raíz hacia el destino**,
/// deteniéndose en el primer punto de reanálisis (junction, enlace simbólico
/// u otro reparse point) o en el primer componente cuyo estado no pueda
/// comprobarse de forma segura. Tras detenerse, no se consulta nada por
/// debajo: consultar descendientes primero haría que el sistema atravesara la
/// junction intermedia antes de detectarla.
///
/// Un componente que no puede existir (`NotFound` o nombre inválido,
/// `InvalidFilename`) corta el recorrido como «limpio»: la ruta está muerta y
/// no hay escape posible a través de ella (el estado lo declara la
/// verificación normal). Con `include_final` se comprueba también el último
/// componente; si no, solo los ancestros (el archivo final se verifica con sus
/// metadatos en cada fuente).
fn reparse_component_walk(path: &Path, include_final: bool) -> ComponentWalk {
    let components: Vec<std::path::Component> = path.components().collect();
    let last_index = components.len().saturating_sub(1);
    let mut current = PathBuf::new();
    for (index, component) in components.into_iter().enumerate() {
        if !include_final && index == last_index {
            break;
        }
        match component {
            std::path::Component::Prefix(prefix) => {
                current.push(prefix.as_os_str());
                // Forma raíz con separador final: «C:\» en lugar de «C:»
                // (que sería relativo al directorio actual de la unidad).
                let text = current.to_string_lossy();
                if !text.ends_with('\\') && !text.ends_with('/') {
                    current.push("\\");
                }
            }
            other => current.push(other.as_os_str()),
        }
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if is_reparse_point(&metadata) => {
                return ComponentWalk::ReparsePoint(current);
            }
            Ok(_) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    || error.kind() == std::io::ErrorKind::InvalidFilename =>
            {
                // El componente no puede existir: la ruta está muerta y no hay
                // escape que comprobar.
                return ComponentWalk::Clear;
            }
            Err(_) => return ComponentWalk::Unverifiable(current),
        }
    }
    ComponentWalk::Clear
}

/// Comprobación de la unidad de una ruta absoluta: `None` si es
/// demostrablemente local; `Some(motivo)` si es remota o su tipo no lo es.
///
/// La consulta del tipo de unidad (`GetDriveTypeW`) es una operación local del
/// sistema (no hay E/S de red): una unidad remota desconectada también se
/// detecta. Solo los tipos `LOCAL_DRIVE_TYPES` pasan; `DRIVE_REMOTE` se declara
/// como red y el resto (`DRIVE_UNKNOWN`, `DRIVE_NO_ROOT_DIR` u otros) se
/// rechaza de forma fail-closed. Una ruta absoluta sin raíz de unidad
/// consultable (p. ej. un prefijo verbatim sin designador de unidad) tampoco es
/// demostrable: se rechaza. El prefijo verbatim con unidad («\\?\C:\») sí es
/// demostrable: `GetDriveTypeW` admite esa forma.
pub(crate) fn drive_block(path: &Path) -> Option<ScopeBlock> {
    let Some(drive_root) = drive_root(path) else {
        return Some(ScopeBlock::UnknownDrive);
    };
    let mut wide: Vec<u16> = drive_root.encode_utf16().collect();
    wide.push(0); // terminador NUL de la cadena wide
    // SAFETY: `wide` apunta a memoria válida durante la llamada y el puntero
    // solo se usa para lectura (GetDriveTypeW no muta la cadena).
    let drive_type =
        unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) };
    match drive_type {
        DRIVE_REMOTE => Some(ScopeBlock::RemoteDrive),
        local if LOCAL_DRIVE_TYPES.contains(&local) => None,
        DRIVE_UNKNOWN | DRIVE_NO_ROOT_DIR => Some(ScopeBlock::UnknownDrive),
        // Cualquier otro tipo no previsto: no es demostrablemente local.
        _ => Some(ScopeBlock::UnknownDrive),
    }
}

/// Raíz de la unidad de una ruta (p. ej. `C:\` para `C:\carpeta\archivo`),
/// lista para `GetDriveTypeW`. `None` si la ruta no tiene raíz de unidad
/// consultable (rutas relativas o prefijos sin designador de unidad).
fn drive_root(path: &Path) -> Option<String> {
    let mut components = path.components();
    let prefix = components.next()?;
    let std::path::Component::Prefix(prefix) = prefix else {
        return None;
    };
    let prefix_text = prefix.as_os_str().to_string_lossy().into_owned();
    // Prefijos de unidad con designador: «C:». Los demás (UNC, de dispositivo)
    // no tienen raíz de unidad consultable y ya fueron filtrados antes.
    if !prefix_text.ends_with(':') || prefix_text.len() < 2 {
        return None;
    }
    Some(format!("{prefix_text}\\"))
}

/// `true` para rutas de red (UNC, también en su forma verbatim `\\?\UNC\`):
/// fuera del ámbito autorizado.
pub(crate) fn is_unc(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.starts_with("\\\\") || text.starts_with("\\\\?\\UNC\\")
}

/// `true` si los metadatos declaran un punto de reanálisis (reparse point:
/// junction o enlace simbólico): nunca se desciende a través de él.
pub(crate) fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    // Prueba de la política de ámbito, MOVIDA de discovery.rs junto con las
    // funciones que comprueba (T1.4C: el ámbito es política compartida).
    #[test]
    fn la_raiz_de_unidad_y_las_rutas_relativas_se_comprueban() {
        // La raíz de una unidad se deriva correctamente para GetDriveTypeW.
        assert_eq!(
            drive_root(Path::new("C:\\carpeta\\archivo")).as_deref(),
            Some("C:\\")
        );
        assert_eq!(drive_root(Path::new("D:\\")).as_deref(), Some("D:\\"));
        // El prefijo verbatim se analiza junto con la unidad: su raíz es
        // consultable («\\?\C:\») y GetDriveTypeW la admite (tipo local
        // demostrable).
        assert_eq!(
            drive_root(Path::new("\\\\?\\C:\\carpeta")).as_deref(),
            Some("\\\\?\\C:\\")
        );
        assert!(drive_block(Path::new("\\\\?\\C:\\carpeta")).is_none());
        // Sin raíz de unidad consultable (relativa o prefijo verbatim sin
        // unidad): no hay tipo de unidad demostrable.
        assert_eq!(drive_root(Path::new("carpeta\\archivo")), None);
        // La unidad local del equipo de pruebas es demostrablemente local.
        assert!(drive_block(Path::new("C:\\carpeta")).is_none());
        // Un prefijo sin unidad consultable no es demostrablemente local: se
        // rechaza (fail-closed).
        assert!(matches!(
            drive_block(Path::new("\\\\?\\sin-unidad")),
            Some(ScopeBlock::UnknownDrive)
        ));
        // Las rutas relativas se rechazan antes que cualquier consulta al disco.
        assert!(matches!(
            scope_block(Path::new("carpeta\\archivo"), true),
            Some(ScopeBlock::RelativePath)
        ));
    }

    #[test]
    fn las_rutas_de_red_quedan_fuera_del_ambito() {
        // UNC (normal y verbatim): fuera del ámbito sin consultar el disco.
        assert!(matches!(
            scope_block(Path::new("\\\\servidor\\recurso"), true),
            Some(ScopeBlock::Network)
        ));
        assert!(matches!(
            scope_block(Path::new("\\\\?\\UNC\\servidor\\recurso"), true),
            Some(ScopeBlock::Network)
        ));
        assert!(is_unc(Path::new("\\\\servidor\\recurso")));
        assert!(!is_unc(Path::new("C:\\local")));
    }
}
