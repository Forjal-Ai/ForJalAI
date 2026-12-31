//! Dónde está WebView2, la pieza de Microsoft con la que ForJalAI dibuja su ventana (T16).
//!
//! Viene con Windows 11, y el instalador la pone donde falta. Pero en el Espacio aislado de Windows
//! está sin apuntar en el registro, que es donde se la busca, y allí no deja instalarla otra vez. Es
//! donde mucha gente prueba un programa que no conoce, así que se le dice en qué carpeta está.

use std::path::{Path, PathBuf};

/// Con esta variable deja Microsoft decir la carpeta.
const FOLDER: &str = "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER";
/// Lo que se abre dentro de la carpeta de una versión. Lo mismo mira el instalador (`hooks.nsh`).
const INSIDE: &str = r"EBWebView\x64\EmbeddedBrowserWebView.dll";

/// Antes de crear la ventana. Si Windows ya la encuentra, no cambia nada.
pub(crate) fn find() {
    if tauri::webview_version().is_ok() {
        return;
    }
    let Some(programs) = std::env::var_os("ProgramFiles(x86)") else {
        return;
    };
    let versions = Path::new(&programs).join(r"Microsoft\EdgeWebView\Application");
    if let Some(folder) = newest(&versions) {
        // SAFETY: en Windows se puede siempre, haya los hilos que haya.
        unsafe { std::env::set_var(FOLDER, folder) };
    }
}

/// La versión más nueva de las que hay en esa carpeta y están enteras.
fn newest(versions: &Path) -> Option<PathBuf> {
    let found = std::fs::read_dir(versions).ok()?.flatten();
    let whole = found.filter_map(|entry| {
        let version = numbers(entry.file_name().to_str()?)?;
        let folder = entry.path();
        folder.join(INSIDE).is_file().then_some((version, folder))
    });
    whole.max().map(|(_, folder)| folder)
}

/// «159.0.4402.78» en números: como texto, la 99 iría detrás de la 100.
fn numbers(name: &str) -> Option<[u32; 4]> {
    let parts: Option<Vec<u32>> = name.split('.').map(|part| part.parse().ok()).collect();
    parts?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::disk::tests::TempDir;

    fn versions(whole: &[&str], broken: &[&str]) -> TempDir {
        let folder = TempDir::new("webview");
        for name in whole {
            folder.write(&format!(r"{name}\{INSIDE}"), "x");
        }
        for name in broken {
            folder.write(&format!(r"{name}\msedge.dll"), "x");
        }
        folder
    }

    #[test]
    fn vale_la_version_mas_nueva_de_las_que_estan_enteras() {
        let folder = versions(
            &["99.0.1.2", "159.0.4402.78", "159.0.4402.9", "Extras", "7.1"],
            &["160.0.0.1", "SetupMetrics"],
        );
        assert_eq!(newest(&folder.0), Some(folder.0.join("159.0.4402.78")));
    }

    /// Si uno la da por buena y el otro no la encuentra, ForJalAI se instala y no se abre.
    #[test]
    fn el_instalador_mira_en_el_mismo_sitio() {
        let hooks = include_str!("../installer/hooks.nsh");
        assert!(hooks.contains(&format!(r"\Microsoft\EdgeWebView\Application\$2\{INSIDE}")));
        assert!(hooks.contains(r"SOFTWARE\WOW6432Node\${FORJAL_WEBVIEW}"));
    }

    #[test]
    fn sin_ninguna_entera_no_se_dice_nada() {
        let folder = versions(&[], &["159.0.4402.78"]);
        assert_eq!(newest(&folder.0), None);
        assert_eq!(newest(&folder.0.join("no está")), None);
    }
}
