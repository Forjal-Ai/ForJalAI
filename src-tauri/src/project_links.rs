//! Abrir en el navegador las páginas de ForJalAI: su código, sus versiones y dónde donar (T16).
//!
//! La ventana dice cuál de ellas, nunca una dirección: así nada de lo que se vea en ella, tampoco lo
//! que escriba un modelo, puede hacer que se abra otra. Las direcciones van escritas en el programa, en
//! `project-links.json`, que es también lo que lee la interfaz.

use serde::Deserialize;

use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

const LINKS: &str = include_str!("../project-links.json");

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectPage {
    Repository,
    Donations,
    /// Donde se baja la última versión.
    Download,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Links {
    repository: Option<String>,
    donations: Option<String>,
}

/// La del código, que es también donde se publican las versiones.
pub(crate) fn repository() -> Option<String> {
    address(LINKS, ProjectPage::Repository)
}

/// La de una página, si ya tiene.
fn address(links: &str, page: ProjectPage) -> Option<String> {
    let links: Links = serde_json::from_str(links).ok()?;
    let address = match page {
        ProjectPage::Repository => links.repository,
        ProjectPage::Donations => links.donations,
        ProjectPage::Download => links
            .repository
            .map(|it| format!("{}/releases/latest", it.trim_end_matches('/'))),
    }?;
    // Solo páginas seguras: con lo mismo, Windows abriría también un programa.
    address.starts_with("https://").then_some(address)
}

/// Se la da a Windows, que la abre con el navegador de quien usa ForJalAI.
#[cfg(windows)]
fn open(address: &str) -> bool {
    use std::ptr::null;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide: Vec<u16> = address.encode_utf16().chain([0]).collect();
    // SAFETY: los textos acaban en cero y viven hasta que vuelve.
    let answer = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    // Hasta el 32 son errores.
    answer as isize > 32
}

#[cfg(not(windows))]
fn open(_: &str) -> bool {
    false
}

/// Comando IPC. Sin `async`, para que corra en el hilo de la ventana: es lo que pide `ShellExecuteW`.
#[tauri::command]
pub fn project_page_open(page: ProjectPage) -> Result<(), UiText> {
    let address = address(LINKS, page).ok_or_else(|| UiText::new("projectPage.error.none"))?;
    if open(&address) {
        return Ok(());
    }
    Err(UiText::new("projectPage.error.open").text("address", address))
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("projectPage.error.none", &[]),
    UiCode::new("projectPage.error.open", &[("address", ParamKind::Text)]),
];

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: &str = r#"{ "repository": "https://example.com/codigo", "donations": "https://example.com/apoyo" }"#;

    fn page(name: &str) -> Result<ProjectPage, serde_json::Error> {
        serde_json::from_value(serde_json::Value::from(name))
    }

    #[test]
    fn cada_pagina_abre_la_suya() {
        let of = |name: &str| address(BOTH, page(name).unwrap());
        assert_eq!(
            of("repository").as_deref(),
            Some("https://example.com/codigo")
        );
        assert_eq!(
            of("donations").as_deref(),
            Some("https://example.com/apoyo")
        );
    }

    #[test]
    fn la_ventana_no_puede_pedir_otra() {
        for other in ["https://example.com/otra", "Donations", "calc.exe", ""] {
            assert!(page(other).is_err(), "{other}");
        }
    }

    #[test]
    fn solo_paginas_seguras() {
        for wrong in [
            "http://example.com",
            "calc.exe",
            r"C:\\Windows\\notepad.exe",
            "ftp://a",
            "",
        ] {
            let links = format!(r#"{{ "repository": null, "donations": "{wrong}" }}"#);
            assert_eq!(address(&links, ProjectPage::Donations), None, "{wrong}");
        }
    }

    #[test]
    fn las_versiones_se_bajan_de_donde_esta_el_codigo() {
        let download = |links| address(links, ProjectPage::Download);
        assert_eq!(
            download(BOTH).as_deref(),
            Some("https://example.com/codigo/releases/latest")
        );
        let none = r#"{ "repository": null, "donations": "https://example.com/apoyo" }"#;
        assert_eq!(download(none), None);
        assert!(page("download").is_ok());
    }

    /// Las que van en el programa: vacías, o seguras y sin el correo de nadie.
    #[test]
    fn las_direcciones_del_programa_valen() {
        let written: serde_json::Value = serde_json::from_str(LINKS).unwrap();
        for (name, page) in [
            ("repository", ProjectPage::Repository),
            ("donations", ProjectPage::Donations),
        ] {
            let address = address(LINKS, page);
            assert_eq!(address.as_deref(), written[name].as_str(), "{name}");
            assert!(!address.is_some_and(|it| shows_an_email(&it)), "{name}");
        }
    }

    /// El enlace de un botón de donar puede llevar dentro el correo de quien lo creó, y el programa
    /// se reparte a cualquiera.
    fn shows_an_email(address: &str) -> bool {
        address.contains('@') || address.to_ascii_lowercase().contains("%40")
    }

    #[test]
    fn los_enlaces_de_donar_de_paypal_se_abren_enteros() {
        for (link, private) in [
            ("https://paypal.me/ejemplo", false),
            (
                "https://www.paypal.com/donate/?hosted_button_id=EJEMPLO123",
                false,
            ),
            (
                "https://www.paypal.com/donate/?business=EJEMPLO123&currency_code=EUR",
                false,
            ),
            (
                "https://www.paypal.com/donate/?business=yo%40example.com",
                true,
            ),
            (
                "https://www.paypal.com/donate/?business=yo@example.com",
                true,
            ),
        ] {
            let links = format!(r#"{{ "repository": null, "donations": "{link}" }}"#);
            assert_eq!(
                address(&links, ProjectPage::Donations).as_deref(),
                Some(link)
            );
            assert_eq!(shows_an_email(link), private, "{link}");
        }
    }
}
