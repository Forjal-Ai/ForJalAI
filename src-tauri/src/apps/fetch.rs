//! Lo que las aplicaciones piden de Internet al instalarse (T9, fase 2b): los archivos
//! que ForJalAI lleva apuntados, con su huella, y qué dice npm o PyPI de un paquete.
//!
//! Solo a sus páginas oficiales, por HTTPS y sin nada del equipo ni del usuario: de lo
//! suyo solo viaja el nombre del paquete que ha pedido instalar.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::Value;

use super::ready::Pinned;
use crate::engines::download::{
    ChunkSink, DownloadError, MAX_REDIRECTS, ProgressObserver, REDIRECT_HOSTS, USER_AGENT,
    map_remote_error, parse_digest,
};
#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

const FILES: [&str; 3] = [
    "https://nodejs.org/",
    "https://registry.npmjs.org/",
    "https://github.com/",
];
const REGISTRIES: [&str; 2] = ["https://registry.npmjs.org/", "https://pypi.org/"];
/// La ficha de un paquete de PyPI lleva todas sus versiones.
const MAX_ABOUT: usize = 16 * 1024 * 1024;

fn client() -> Result<reqwest::Client, UiText> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|_| UiText::new("app.error.noInternet"))
}

/// ¿Es una dirección de una de esas páginas?
fn is_from(url: &str, pages: &[&str]) -> bool {
    pages.iter().any(|page| url.starts_with(page))
}

/// ¿Es una dirección a la que puede mandar una de ellas?
fn allowed(url: &str, hosts: &[&str]) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https" && url.host_str().is_some_and(|host| hosts.contains(&host))
    })
}

/// Baja un archivo de los apuntados y comprueba su huella. Bloquea.
pub(crate) fn fetch(
    file: &Pinned,
    dest: &Path,
    progress: &dyn ProgressObserver,
    cancel: &AtomicBool,
) -> Result<(), UiText> {
    let work = async {
        let expected = parse_digest(&format!("sha256:{}", file.sha256));
        let expected = expected.ok_or(DownloadError::Redirect)?;
        let client = client().map_err(DownloadError::SourceRejected)?;
        let mut sink = ChunkSink::with_progress(dest, file.bytes, Some(progress), Some(cancel))?;
        let mut url = file.url.to_string();
        let mut hops = 0;
        if !is_from(&url, &FILES) {
            return Err(DownloadError::Redirect);
        }
        loop {
            let mut response = client.get(&url).send().await.map_err(map_remote_error)?;
            let status = response.status();
            if status.is_redirection() {
                let to = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|to| to.to_str().ok())
                    .filter(|to| hops < MAX_REDIRECTS && allowed(to, &REDIRECT_HOSTS))
                    .ok_or(DownloadError::Redirect)?;
                url = to.to_string();
                hops += 1;
                continue;
            }
            if !status.is_success() {
                return Err(DownloadError::HttpStatus(status.as_u16()));
            }
            while let Some(chunk) = response.chunk().await.map_err(map_remote_error)? {
                sink.write_chunk(&chunk)?;
            }
            return sink.finish(expected).map(drop);
        }
    };
    tauri::async_runtime::block_on(work).map_err(|error: DownloadError| error.text())
}

/// Lo que se sabe de un paquete antes de instalarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct About {
    /// La versión exacta que se instalaría.
    pub version: String,
    pub publisher: Option<String>,
    pub licence: Option<String>,
    /// Su autor pide que no se use más.
    pub retired: bool,
}

fn ask(url: &str) -> Result<Value, UiText> {
    let missing = || UiText::new("app.error.noPackage");
    let offline = || UiText::new("app.error.noInternet");
    if !is_from(url, &REGISTRIES) {
        return Err(missing());
    }
    tauri::async_runtime::block_on(async {
        let mut response = client()?.get(url).send().await.map_err(|_| offline())?;
        if response.status().as_u16() == 404 {
            return Err(missing());
        }
        if !response.status().is_success() {
            return Err(offline());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| offline())? {
            if body.len() + chunk.len() > MAX_ABOUT {
                return Err(missing());
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| missing())
    })
}

fn short(text: &str) -> Option<String> {
    let text = super::config::clean_name(text);
    (!text.is_empty()).then_some(text)
}

pub(crate) fn about_npm(package: &str, wanted: Option<&str>) -> Result<About, UiText> {
    let wanted = wanted.unwrap_or("latest");
    read_npm(&ask(&format!(
        "https://registry.npmjs.org/{package}/{wanted}"
    ))?)
}

fn read_npm(json: &Value) -> Result<About, UiText> {
    let version = json["version"].as_str().unwrap_or_default();
    if !super::config::is_version(version) {
        return Err(UiText::new("app.error.noPackage"));
    }
    // Quien lo publica es una cuenta; el repositorio dice más.
    let repository = json["repository"]["url"].as_str().and_then(|url| {
        let path = url.split_once("github.com").map(|(_, path)| path)?;
        path.trim_start_matches([':', '/']).split('/').next()
    });
    let account = json["maintainers"][0]["name"].as_str();
    Ok(About {
        version: version.to_string(),
        publisher: repository.or(account).and_then(short),
        licence: json["license"].as_str().and_then(short),
        retired: json["deprecated"]
            .as_str()
            .is_some_and(|why| !why.is_empty()),
    })
}

pub(crate) fn about_pypi(package: &str, wanted: Option<&str>) -> Result<About, UiText> {
    // Los extras no son parte del nombre.
    let name = package.split('[').next().unwrap_or(package);
    let place = match wanted {
        Some(version) => format!("https://pypi.org/pypi/{name}/{version}/json"),
        None => format!("https://pypi.org/pypi/{name}/json"),
    };
    read_pypi(&ask(&place)?)
}

fn read_pypi(json: &Value) -> Result<About, UiText> {
    let info = &json["info"];
    let version = info["version"].as_str().unwrap_or_default();
    if !super::config::is_version(version) {
        return Err(UiText::new("app.error.noPackage"));
    }
    let filled = |key: &str| info[key].as_str().filter(|text| !text.is_empty());
    let author = filled("author").or_else(|| {
        // «Nombre <correo>»: el correo no hace falta.
        filled("author_email").map(|text| text.split('<').next().unwrap_or(text))
    });
    // Hay quien pega ahí la licencia entera.
    let licence = filled("license_expression")
        .or_else(|| filled("license").filter(|text| text.len() < 60 && !text.contains('\n')));
    Ok(About {
        version: version.to_string(),
        publisher: author.and_then(short),
        licence: licence.and_then(short),
        retired: info["yanked"] == true,
    })
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("app.error.noInternet", &[]),
    UiCode::new("app.error.noPackage", &[]),
];

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn solo_va_a_las_paginas_oficiales() {
        for good in [
            "https://nodejs.org/dist/x.zip",
            "https://registry.npmjs.org/a/-/a.tgz",
        ] {
            assert!(is_from(good, &FILES), "{good}");
        }
        for bad in [
            "http://nodejs.org/dist/x.zip",
            "https://nodejs.org.ejemplo.test/x.zip",
            "https://ejemplo.test/nodejs.org",
            "https://yo@ejemplo.test/x",
            "file:///C:/x",
            "no",
        ] {
            assert!(!is_from(bad, &FILES), "{bad}");
            assert!(!allowed(bad, &REDIRECT_HOSTS), "{bad}");
        }
        assert!(!is_from("https://nodejs.org/x", &REGISTRIES));
    }

    #[test]
    fn lee_la_ficha_de_un_paquete() {
        let npm = read_npm(&json!({
            "version": "1.2.3", "license": "MIT",
            "repository": { "url": "git+https://github.com/upstash/context7.git" },
            "maintainers": [{ "name": "mdogan" }],
            "deprecated": "usa otro",
        }));
        let npm = npm.unwrap();
        assert_eq!(
            (npm.version.as_str(), npm.publisher.as_deref()),
            ("1.2.3", Some("upstash"))
        );
        assert!(npm.retired && npm.licence.as_deref() == Some("MIT"));
        let alone = read_npm(&json!({ "version": "1.0.0", "maintainers": [{ "name": "ana" }] }));
        assert_eq!(alone.unwrap().publisher.as_deref(), Some("ana"));
        // Una versión rara acabaría en una orden.
        for version in ["", "1.0 && x", "../1"] {
            let read = read_npm(&json!({ "version": version }));
            assert_eq!(read.unwrap_err().code, "app.error.noPackage", "{version}");
        }
        let pypi = read_pypi(&json!({ "info": {
            "version": "0.8.0", "author": "", "author_email": "Ana Pérez <ana@ejemplo.test>",
            "license": "MIT License\n\nCopyright…", "license_expression": null,
        } }));
        let pypi = pypi.unwrap();
        assert_eq!(pypi.publisher.as_deref(), Some("Ana Pérez"));
        assert_eq!(pypi.licence, None);
    }
}
