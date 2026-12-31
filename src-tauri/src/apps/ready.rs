//! Lo que ForJalAI ofrece ya preparado (T9, fase 2b): las tres aplicaciones probadas aquí,
//! y Node y Python por si el equipo no los tiene. Todo con versión exacta y huella.
//!
//! Se probaron encerradas, con gpt-oss y con MiniCPM5, el 2026-12-23.
//! Cambiar una versión es volver a probarla.

use super::cards::Which;
use crate::engines::manifest::ArchiveKind;

/// Un archivo que se baja, siempre el mismo.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pinned {
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    pub kind: ArchiveKind,
}

/// Con qué se ejecutan las que no son un programa entero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Runtime {
    Node,
    Python,
}

pub(crate) const NODE_VERSION: &str = "26.15.1";
/// La que incluye soporte largo a 2026-12-23, de nodejs.org.
pub(crate) const NODE: Pinned = Pinned {
    url: "https://nodejs.org/dist/v26.15.1/node-v26.15.1-win-x64.zip",
    sha256: "d2547f11d5f9b9d227c73ae32ce7c47ea9acfdf1fe77421268909c5e0c37de1e",
    bytes: 41_382_715,
    kind: ArchiveKind::Zip,
};
/// Con una más antigua, los servidores oficiales no arrancan.
pub(crate) const OLDEST_NODE: u32 = 20;

pub(crate) const UV_VERSION: &str = "0.14.0";
/// Instala las de Python, y Python mismo, que comprueba con las huellas que lleva dentro.
pub(crate) const UV: Pinned = Pinned {
    url: "https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip",
    sha256: "4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f",
    bytes: 15_809_813,
    kind: ArchiveKind::Zip,
};
pub(crate) const PYTHON_VERSION: &str = "3.13";
/// Lo que ocupan en el disco, y lo que se baja, medido. Python son 22 MB más.
pub(crate) const PYTHON_DOWNLOAD: u64 = UV.bytes + 22_000_000;

/// Los paquetes publicados después no se miran: se instala lo que se probó.
pub(crate) const TESTED_ON: &str = "2026-12-24";

/// Una de las tres.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ready {
    pub which: Which,
    pub package: &'static str,
    pub version: &'static str,
    /// Si es un programa entero, su archivo: no hace falta npm.
    pub file: Option<Pinned>,
    pub publisher: &'static str,
    pub licence: &'static str,
    /// Lo que ocupa instalada, sin contar Node ni Python.
    pub disk: u64,
    pub runtime: Option<Runtime>,
    pub internet: bool,
    /// Sin una carpeta no sirve de nada.
    pub folder: bool,
    pub args: &'static [&'static str],
    /// Las que vienen ya elegidas.
    pub tools: &'static [&'static str],
}

/// Se cambia por cada carpeta de la aplicación.
pub(crate) const FOLDER: &str = "{carpeta}";

pub(crate) const ALL: [Ready; 3] = [
    Ready {
        which: Which::Documents,
        package: "@sylphx/anymd-win32-x64-msvc",
        version: "8.5.19",
        // Su lanzador de Node abre el programa de verdad, y encerrado no puede: se usa
        // directamente el programa.
        file: Some(Pinned {
            url: "https://registry.npmjs.org/@sylphx/anymd-win32-x64-msvc/-/anymd-win32-x64-msvc-8.5.19.tgz",
            sha256: "4a86e1982311803e746b122adbc75b598ff408e09ff2b6c37d2b8541dae3c95d",
            bytes: 12_541_137,
            kind: ArchiveKind::TarGz,
        }),
        publisher: "SylphxAI",
        licence: "MIT",
        disk: 30_300_000,
        runtime: None,
        internet: false,
        folder: true,
        args: &["mcp", "--allow-dir={carpeta}"],
        tools: &["read", "search"],
    },
    Ready {
        which: Which::Internet,
        package: "duckduckgo-mcp-server",
        version: "0.8.0",
        file: None,
        publisher: "Nick Clyde",
        licence: "MIT",
        disk: 51_000_000,
        runtime: Some(Runtime::Python),
        internet: true,
        folder: false,
        args: &[],
        tools: &["search", "fetch_content"],
    },
    Ready {
        which: Which::Context7,
        package: "@upstash/context7-mcp",
        version: "4.9.19",
        file: None,
        publisher: "Upstash",
        licence: "MIT",
        disk: 43_000_000,
        runtime: Some(Runtime::Node),
        internet: true,
        folder: false,
        args: &[],
        tools: &["resolve-library-id", "query-docs"],
    },
];

pub(crate) fn find(which: Which) -> &'static Ready {
    // Están las tres: lo comprueba una prueba.
    ALL.iter()
        .find(|ready| ready.which == which)
        .unwrap_or(&ALL[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estan_las_tres_y_todo_lo_que_se_baja_lleva_su_huella() {
        for which in [Which::Documents, Which::Internet, Which::Context7] {
            assert_eq!(find(which).which, which);
        }
        let files = ALL.iter().filter_map(|ready| ready.file.as_ref());
        for file in files.chain([&NODE, &UV]) {
            assert!(file.url.starts_with("https://"), "{}", file.url);
            let digest = format!("sha256:{}", file.sha256);
            assert!(crate::engines::download::parse_digest(&digest).is_some());
            assert!(file.bytes > 1_000_000);
        }
        assert!(NODE.url.contains(NODE_VERSION) && UV.url.contains(UV_VERSION));
    }
}
