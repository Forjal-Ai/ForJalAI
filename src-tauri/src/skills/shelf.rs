//! Las habilidades que guarda ForJalAI (T9, fase 1a).
//!
//! Cada una en su carpeta, `<nombre>/`, con sus archivos tal como se añadieron; al
//! lado, su ficha, `<nombre>.json`: de dónde salió y el SHA-256 de cada archivo. Con
//! la ficha se sabe si alguien ha tocado la copia por fuera: entonces no se le da al
//! modelo hasta que el usuario la mire.
//!
//! Una nueva se escribe aparte y solo al final ocupa su sitio. Si algo se corta a la
//! mitad queda la de antes ([`Shelf::mend`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{MAIN_FILE, Skill, Warning, fingerprint, read};
use crate::projects::disk::Root;
use crate::projects::names::RelPath;
use crate::projects::write::Digest;
use crate::projects::{Project, Source};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Versión del formato de la ficha.
const SCHEMA: u32 = 1;
/// Lo que se está escribiendo, y lo que se acaba de sustituir.
const NEW: &str = ".nueva";
const OLD: &str = ".vieja";

/// De dónde salió.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Origin {
    /// Se escribió en ForJalAI.
    Written,
    /// De una carpeta de este equipo.
    Folder { path: String },
    /// De un `.zip`, y de qué carpeta suya.
    Zip { path: String, inside: String },
}

/// La ficha de una habilidad guardada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Card {
    pub schema: u32,
    pub name: String,
    pub description: String,
    pub compatibility: Option<String>,
    pub origin: Origin,
    pub added_at_ms: i64,
    /// El SHA-256 de cada archivo, por su ruta.
    pub files: BTreeMap<String, String>,
    pub warnings: Vec<Warning>,
    pub left_out: usize,
    /// Un cambio del original que el usuario ha preferido no traer, por su huella.
    #[serde(default)]
    pub ignored: Option<String>,
}

impl Card {
    /// La huella de lo que se guardó: es lo que se enciende.
    pub(crate) fn fingerprint(&self) -> String {
        fingerprint(
            self.files
                .iter()
                .map(|(path, digest)| (path.as_str(), digest.clone())),
        )
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Shelf {
    folder: PathBuf,
}

fn failed(error: std::io::Error) -> UiText {
    if error.kind() == std::io::ErrorKind::StorageFull {
        UiText::new("skill.error.noSpace")
    } else {
        UiText::new("skill.error.save").text("error", error.to_string())
    }
}

impl Shelf {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// El nombre viene siempre de una ficha o de [`super::slug`], pero la carpeta es
    /// un sitio de verdad: no se usa uno que pudiera salirse de ella.
    fn place(&self, name: &str) -> Option<PathBuf> {
        (super::slug(name).as_deref() == Some(name)).then(|| self.folder.join(name))
    }

    fn card_path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }

    /// Las guardadas, por orden alfabético.
    pub(crate) fn cards(&self) -> Vec<Card> {
        self.mend();
        let entries = std::fs::read_dir(&self.folder).into_iter().flatten();
        let mut cards: Vec<Card> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                self.card(name.strip_suffix(".json")?)
            })
            .collect();
        cards.sort_by(|one, other| one.name.cmp(&other.name));
        cards
    }

    /// La ficha de una; `None` si no está o no se entiende.
    pub(crate) fn card(&self, name: &str) -> Option<Card> {
        self.place(name)?;
        let bytes = std::fs::read(self.card_path(name)).ok()?;
        let card: Card = serde_json::from_slice(&bytes).ok()?;
        (card.schema == SCHEMA && card.name == name).then_some(card)
    }

    /// Termina o deshace una escritura que se cortó.
    fn mend(&self) {
        let entries = std::fs::read_dir(&self.folder).into_iter().flatten();
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let path = entry.path();
            if let Some(name) = name.strip_suffix(OLD) {
                // Se quedó sin la suya: vuelve la de antes, que es la de la ficha.
                let place = self.folder.join(name);
                if !place.exists() && std::fs::rename(&path, &place).is_ok() {
                    continue;
                }
                let _ = std::fs::remove_dir_all(&path);
            } else if name.ends_with(NEW) {
                let _ = std::fs::remove_dir_all(&path);
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    /// Guarda una habilidad. Si ya había una con ese nombre, la sustituye.
    pub(crate) fn save(&self, skill: &Skill, origin: Origin, now_ms: i64) -> Result<Card, UiText> {
        let place = self
            .place(&skill.name)
            .ok_or_else(|| UiText::new("skill.error.noName"))?;
        self.mend();
        let before = self.card(&skill.name);
        let card = Card {
            schema: SCHEMA,
            name: skill.name.clone(),
            description: skill.description.clone(),
            compatibility: skill.compatibility.clone(),
            origin,
            added_at_ms: before.map_or(now_ms, |card| card.added_at_ms),
            files: skill
                .files
                .iter()
                .map(|(path, bytes)| (path.clone(), Digest::of(bytes).to_string()))
                .collect(),
            warnings: skill.warnings.clone(),
            left_out: skill.left_out,
            ignored: None,
        };
        let aside = |suffix: &str| self.folder.join(format!("{}{suffix}", skill.name));
        let (new, old) = (aside(NEW), aside(OLD));
        let work = || -> std::io::Result<()> {
            for (path, bytes) in &skill.files {
                let file = new.join(path.replace('/', "\\"));
                std::fs::create_dir_all(file.parent().unwrap_or(&new))?;
                std::fs::write(file, bytes)?;
            }
            if place.exists() {
                std::fs::rename(&place, &old)?;
            }
            std::fs::rename(&new, &place)?;
            self.write_card(&card)
        };
        if let Err(error) = work() {
            // Vuelve la de antes, si la había.
            if old.exists() {
                let _ = std::fs::remove_dir_all(&place);
            }
            self.mend();
            return Err(failed(error));
        }
        let _ = std::fs::remove_dir_all(&old);
        Ok(card)
    }

    fn write_card(&self, card: &Card) -> std::io::Result<()> {
        let text = serde_json::to_vec_pretty(card)?;
        let path = self.card_path(&card.name);
        let partial = self.folder.join(format!("{}.json{NEW}", card.name));
        std::fs::write(&partial, text)?;
        std::fs::rename(partial, path)
    }

    /// No volver a ofrecer esa versión del original.
    pub(crate) fn ignore(&self, name: &str, fingerprint: String) -> Result<(), UiText> {
        let mut card = self
            .card(name)
            .ok_or_else(|| UiText::new("skill.error.gone"))?;
        card.ignored = Some(fingerprint);
        self.write_card(&card).map_err(failed)
    }

    /// Quita una habilidad: su ficha y los archivos que dice la ficha, de uno en uno.
    /// Si alguien ha dejado otra cosa en esa carpeta, ahí se queda.
    pub(crate) fn remove(&self, name: &str) -> Result<(), UiText> {
        let gone = || UiText::new("skill.error.gone");
        let card = self.card(name).ok_or_else(gone)?;
        let place = self.place(name).ok_or_else(gone)?;
        // Primero la ficha: sin ella ya no es una habilidad, aunque quede algo.
        std::fs::remove_file(self.card_path(name)).map_err(failed)?;
        let Ok(root) = Root::own(&place) else {
            return Ok(());
        };
        let mut folders: Vec<RelPath> = Vec::new();
        for path in card
            .files
            .keys()
            .filter_map(|path| RelPath::parse(path).ok())
        {
            root.discard(&path, false);
            for depth in 1..path.parts().len() {
                folders.push(RelPath::from_parts(path.parts()[..depth].to_vec()));
            }
        }
        // De dentro hacia fuera, y solo las que se han quedado vacías.
        folders.sort_by_key(|folder| std::cmp::Reverse(folder.parts().len()));
        for folder in &folders {
            root.discard(folder, true);
        }
        let _ = std::fs::remove_dir(&place);
        Ok(())
    }

    /// La copia tal como está ahora en el disco, aunque la hayan tocado.
    pub(crate) fn as_it_is(&self, name: &str) -> Result<Skill, UiText> {
        let gone = || UiText::new("skill.error.gone");
        let place = self.place(name).ok_or_else(gone)?;
        let root = Root::own(&place).map_err(|_| gone())?;
        read::read(
            &Project::new(Source::Folder(root)),
            &RelPath::default(),
            name,
        )
    }

    /// Un archivo de la copia, si sigue siendo el que se guardó.
    pub(crate) fn file(&self, card: &Card, path: &str) -> Option<Vec<u8>> {
        let expected = card.files.get(path)?;
        let place = self.place(&card.name)?;
        let path = RelPath::parse(path).ok()?;
        let project = Project::new(Source::Folder(Root::own(&place).ok()?));
        let never = std::sync::atomic::AtomicBool::new(false);
        let bytes = project.bytes(&path, read::MAX_FILE_BYTES, &never).ok()?;
        (Digest::of(&bytes).to_string() == *expected).then_some(bytes)
    }

    /// ¿Está la copia como se guardó? Mira todos los archivos.
    pub(crate) fn is_whole(&self, card: &Card) -> bool {
        self.as_it_is(&card.name)
            .is_ok_and(|skill| skill.fingerprint() == card.fingerprint())
    }

    /// Sus instrucciones, sin la cabecera, si la copia no se ha tocado.
    pub(crate) fn body(&self, card: &Card) -> Option<String> {
        let bytes = self.file(card, MAIN_FILE)?;
        let (text, _) = crate::projects::text::read(&bytes)?;
        super::header::read(&text).map(|header| header.body)
    }
}

/// De dónde salió, leído otra vez; `None` si ya no está o se escribió aquí.
pub(crate) fn original(origin: &Origin, name: &str) -> Option<Skill> {
    let (project, folder) = match origin {
        Origin::Written => return None,
        Origin::Folder { path } => (
            Project::new(Source::Folder(Root::own(Path::new(path)).ok()?)),
            RelPath::default(),
        ),
        Origin::Zip { path, inside } => {
            crate::projects::disk::check_file(Path::new(path)).ok()?;
            let archive = crate::projects::archive::Archive::open(
                Path::new(path),
                &read::zip_limits(),
                &std::sync::atomic::AtomicBool::new(false),
            )
            .ok()?;
            (
                Project::new(Source::Zip(archive)),
                RelPath::parse(inside).ok()?,
            )
        }
    };
    let fallback = folder.parts().last().map_or(name, String::as_str);
    read::read(&project, &folder, fallback).ok()
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("skill.error.gone", &[]),
    UiCode::new("skill.error.noSpace", &[]),
    UiCode::new("skill.error.save", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
