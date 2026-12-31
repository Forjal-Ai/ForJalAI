//! Un `.zip` por dentro, que es lo que son los Word, los Excel, los PowerPoint y los OpenDocument.
//!
//! Se lee en memoria: nada se extrae al disco. Lo que declara un `.zip` no se cree: cuenta lo que
//! de verdad sale al descomprimirlo.

use std::io::{Cursor, Read as _};
use std::sync::Arc;

use crate::documents::Problem;

/// Lo que puede ocupar descomprimida una pieza.
const MAX_PART_BYTES: u64 = 256 * 1024 * 1024;
/// Archivos que puede llevar dentro.
const MAX_ENTRIES: usize = 10_000;

pub(super) struct Package {
    /// El archivo entero, por si lo lee otro.
    bytes: Arc<[u8]>,
    zip: zip::ZipArchive<Cursor<Arc<[u8]>>>,
    /// Con la barra normal y sin la del principio.
    pub names: Vec<String>,
}

impl Package {
    pub(super) fn open(bytes: Vec<u8>) -> Result<Self, Problem> {
        let bytes: Arc<[u8]> = bytes.into();
        let zip = zip::ZipArchive::new(Cursor::new(Arc::clone(&bytes)));
        let zip = zip.map_err(|_| Problem::Damaged)?;
        if zip.len() > MAX_ENTRIES {
            return Err(Problem::TooBig);
        }
        let names = (0..zip.len()).map(|at| match zip.name_for_index(at) {
            Some(Ok(name)) => name.replace('\\', "/").trim_start_matches('/').to_string(),
            _ => String::new(),
        });
        Ok(Self {
            names: names.collect(),
            bytes,
            zip,
        })
    }

    pub(super) fn bytes(&self) -> Vec<u8> {
        self.bytes.to_vec()
    }

    /// La posición de una pieza. Hay programas que cambian las mayúsculas.
    fn find(&self, name: &str) -> Option<usize> {
        let name = name.trim_start_matches('/');
        let mut names = self.names.iter();
        names.position(|known| known.eq_ignore_ascii_case(name))
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    pub(super) fn has_folder(&self, folder: &str) -> bool {
        self.names.iter().any(|name| {
            let start = name.get(..folder.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(folder))
        })
    }

    /// Una pieza entera; `None` si no está.
    pub(super) fn part(&mut self, name: &str) -> Result<Option<Vec<u8>>, Problem> {
        let Some(at) = self.find(name) else {
            return Ok(None);
        };
        self.nth(at, MAX_PART_BYTES).map(Some)
    }

    pub(super) fn nth(&mut self, at: usize, most: u64) -> Result<Vec<u8>, Problem> {
        let file = self.zip.by_index(at).map_err(|error| match error {
            zip::result::ZipError::UnsupportedArchive(why) if why.contains("assword") => {
                Problem::Password
            }
            _ => Problem::Damaged,
        })?;
        let mut bytes = Vec::new();
        file.take(most + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Problem::Damaged)?;
        if bytes.len() as u64 > most {
            return Err(Problem::TooBig);
        }
        Ok(bytes)
    }

    /// Las piezas a las que apunta otra (`_rels/….rels`): su nombre corto, de qué tipo es y dónde está.
    pub(super) fn links(&mut self, name: &str) -> Result<Vec<Link>, Problem> {
        let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
        let Some(xml) = self.part(&format!("{folder}/_rels/{file}.rels"))? else {
            return Ok(Vec::new());
        };
        let mut links = Vec::new();
        super::xml::each(&xml, &mut |tag| {
            if tag.name() == "Relationship"
                && let (Some(id), Some(target)) = (tag.get("Id"), tag.get("Target"))
            {
                links.push(Link {
                    id,
                    kind: tag.get("Type").unwrap_or_default(),
                    target: resolve(folder, &target),
                });
            }
        })?;
        Ok(links)
    }
}

pub(super) struct Link {
    pub id: String,
    pub kind: String,
    pub target: String,
}

/// `ppt/slides` y `../charts/a.xml` son `ppt/charts/a.xml`.
fn resolve(folder: &str, target: &str) -> String {
    if let Some(whole) = target.strip_prefix('/') {
        return whole.to_string();
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in target.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            part => parts.push(part),
        }
    }
    parts.join("/")
}
