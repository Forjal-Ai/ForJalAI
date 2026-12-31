//! Los cambios que propone el modelo mientras contesta a una pregunta (T8, fase
//! 3a). Aquí no se escribe nada en el disco.
//!
//! Dentro de la pregunta, el modelo lee los archivos como quedarían: así un cambio
//! puede apoyarse en el anterior, y todos los de un archivo acaban en una sola
//! propuesta, que el usuario acepta o no entera.
//!
//! De una propuesta se guarda qué texto se quita y cuál se pone, no el archivo
//! entero. Con eso y lo que haya en el disco se vuelve a hacer cuando el usuario
//! decide ([`build`]), aunque sea días después.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::diff::{Diff, diff, plain, restore};
use super::disk::Refusal;
use super::names::RelPath;
use super::text::{Encoding, encode};
use super::write::Digest;
use super::{MAX_FILE_BYTES, Project, Walked, locked};

/// Líneas que se le enseñan al modelo cuando lo que quiere quitar no está.
const MAX_SHOWN_LINES: usize = 20;

/// Un archivo que se puede cambiar, como está en el disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Original {
    /// Con sus saltos de línea.
    pub text: String,
    pub encoding: Encoding,
    pub digest: Digest,
}

/// Quitar un texto y poner otro en su sitio. Los dos, con `\n`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Edit {
    /// Vacío en un archivo nuevo: no se quita nada.
    pub old: String,
    pub new: String,
    /// En todos los sitios donde aparece, no solo en uno.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
}

/// Por qué unos cambios no se pueden hacer en un archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuildProblem {
    /// El texto que hay que quitar ya no está, o está más veces.
    Unfit,
    /// Lleva un carácter que ese archivo no puede guardar.
    Encoding,
    TooBig,
}

/// Cómo queda un archivo con unos cambios.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Built {
    /// Lo que hay que escribir.
    pub bytes: Vec<u8>,
    /// Lo que lee el modelo.
    pub text: String,
    pub digest: Digest,
}

/// Hace los cambios, uno detrás de otro. Sin `original`, es un archivo nuevo.
pub(crate) fn build(original: Option<&Original>, edits: &[Edit]) -> Result<Built, BuildProblem> {
    let before = original.map_or_else(String::new, |original| plain(&original.text));
    let mut text = before;
    for edit in edits {
        text = apply(&text, edit).ok_or(BuildProblem::Unfit)?;
    }
    let bytes = match original {
        None => text.clone().into_bytes(),
        Some(original) => encode(&restore(&original.text, &text), original.encoding)
            .ok_or(BuildProblem::Encoding)?,
    };
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(BuildProblem::TooBig);
    }
    Ok(Built {
        digest: Digest::of(&bytes),
        bytes,
        text,
    })
}

fn apply(text: &str, edit: &Edit) -> Option<String> {
    if edit.old.is_empty() {
        return text.is_empty().then(|| edit.new.clone());
    }
    let times = text.matches(&edit.old).count();
    match times {
        0 => None,
        1 => Some(text.replacen(&edit.old, &edit.new, 1)),
        _ => edit.all.then(|| text.replace(&edit.old, &edit.new)),
    }
}

/// Lo que se propone para un archivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposal {
    /// Su número dentro de la respuesta, desde 1.
    pub position: i64,
    pub path: String,
    /// Lo que había en el archivo; `None` si es nuevo.
    pub base: Option<Digest>,
    pub result: Digest,
    pub edits: Vec<Edit>,
    /// Vacía si el modelo ha deshecho lo que proponía.
    pub diff: Diff,
}

/// Dónde cae el texto que el modelo quiere quitar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    /// En un sitio, o en todos si los quiere todos.
    Here(Edit),
    Many(usize),
    /// Tal cual no está. Si se reconoce el sitio, lo que hay ahí: su primera línea
    /// (desde 1) y el texto.
    Nowhere(Option<(usize, String)>),
}

/// Busca el texto que el modelo dice que hay.
///
/// Casi siempre lo copia bien, pero de 20 encargos a gpt-oss 20B, en 2 se atascó
/// repitiendo el mismo error de copia: uno tardó 166 segundos en vez de 37
/// (2026-12-23). Esos errores tienen arreglo sin adivinar nada, y solo se aplican si
/// después el texto está en un sitio: ver [`repaired`] y [`loose`]. El usuario ve
/// siempre qué cambia de verdad. Si aun así no está, se le enseña lo que hay donde
/// parece que miraba.
pub(crate) fn find(text: &str, old: &str, new: &str, all: bool) -> Found {
    let mut tries = vec![(old.to_string(), new.to_string())];
    tries.extend(repaired(old, new));
    for (old, new) in &tries {
        match text.matches(old.as_str()).count() {
            0 => {}
            times if times > 1 && !all => return Found::Many(times),
            times => {
                return Found::Here(Edit {
                    old: old.clone(),
                    new: new.clone(),
                    all: times > 1,
                });
            }
        }
    }
    tries
        .iter()
        .find_map(|(old, new)| loose(text, old, new))
        .unwrap_or_else(|| Found::Nowhere(similar(text, old)))
}

/// El mismo cambio sin dos errores de copia conocidos: el número de línea, o solo su
/// tabulador, que `read_lines` pone delante de cada línea; y las barras `\\` escritas
/// dos veces, que es como se escriben en JSON.
fn repaired(old: &str, new: &str) -> Vec<(String, String)> {
    let mut tries = Vec::new();
    if let Some(bare) = without_numbers(old) {
        let new = without_numbers(new).unwrap_or_else(|| new.to_string());
        tries.push((bare, new));
    }
    if old.contains("\\\\") {
        let single = |text: &str| text.replace("\\\\", "\\");
        tries.push((single(old), single(new)));
    }
    tries
}

/// El texto sin lo que `read_lines` pone delante de cada línea, si lo llevan todas.
fn without_numbers(text: &str) -> Option<String> {
    let mut any = false;
    let lines: Option<Vec<&str>> = text
        .split('\n')
        .map(|line| match line.split_once('\t') {
            Some((number, rest)) if number.trim().bytes().all(|b| b.is_ascii_digit()) => {
                any = true;
                Some(rest)
            }
            _ => line.trim().is_empty().then_some(line),
        })
        .collect();
    lines.filter(|_| any).map(|lines| lines.join("\n"))
}

/// Compara línea a línea sin contar los espacios. Solo vale si hay un único sitio y
/// a todas las líneas les falta la misma sangría, que se le pone también a lo nuevo:
/// en Python, por ejemplo, un espacio de más cambia lo que hace el programa.
fn loose(text: &str, old: &str, new: &str) -> Option<Found> {
    let squash = |line: &str| -> String { line.split_whitespace().collect() };
    let wanted = trimmed(old);
    if wanted.is_empty() {
        return None;
    }
    let keys: Vec<String> = wanted.iter().map(|line| squash(line)).collect();
    let lines: Vec<&str> = text.split('\n').collect();
    let real: Vec<String> = lines.iter().map(|line| squash(line)).collect();
    let mut places =
        (0..=lines.len().checked_sub(keys.len())?).filter(|&at| real[at..at + keys.len()] == keys);
    let (at, None) = (places.next()?, places.next()) else {
        return None;
    };
    let there = &lines[at..at + keys.len()];
    let mut missing: Option<&str> = None;
    for (real, wrote) in there.iter().zip(&wanted) {
        if real.trim().is_empty() {
            continue;
        }
        let lacks = indent(real).strip_suffix(indent(wrote))?;
        if missing.is_some_and(|before| before != lacks) {
            return None;
        }
        missing = Some(lacks);
    }
    let missing = missing.unwrap_or_default();
    let fresh: Vec<String> = trimmed(new)
        .iter()
        .map(|line| match line.trim() {
            "" => String::new(),
            _ => format!("{missing}{line}"),
        })
        .collect();
    let (mut old, new) = (there.join("\n"), fresh.join("\n"));
    // Quitar una línea se lleva también su salto.
    if new.is_empty() && at + keys.len() < lines.len() {
        old.push('\n');
    }
    // Suelto podría estar además dentro de otra línea.
    (text.matches(&old).count() == 1).then_some(Found::Here(Edit {
        old,
        new,
        all: false,
    }))
}

/// Las líneas de un texto, sin las vacías de los extremos.
fn trimmed(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.split('\n').collect();
    let blank = |line: &&&str| line.trim().is_empty();
    let start = lines.iter().take_while(blank).count();
    let end = lines[start..].iter().rev().take_while(blank).count();
    lines[start..lines.len() - end].to_vec()
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// El único sitio que empieza por la misma línea, sin contar los espacios ni un
/// número de línea copiado de `read_lines`.
fn similar(text: &str, old: &str) -> Option<(usize, String)> {
    let squash = |line: &str| -> String { line.split_whitespace().collect() };
    let bare = |line: &str| match line.split_once('\t') {
        Some((number, rest)) if number.trim().parse::<usize>().is_ok() => squash(rest),
        _ => squash(line),
    };
    let wanted: Vec<String> = old
        .split('\n')
        .map(bare)
        .skip_while(String::is_empty)
        .collect();
    let first = wanted.first().filter(|line| line.len() > 3)?;
    let lines: Vec<&str> = text.split('\n').collect();
    let mut places = (0..lines.len()).filter(|&at| squash(lines[at]) == *first);
    let (at, None) = (places.next()?, places.next()) else {
        return None;
    };
    let end = (at + wanted.len().min(MAX_SHOWN_LINES)).min(lines.len());
    Some((at + 1, lines[at..end].join("\n")))
}

struct DraftFile {
    path: RelPath,
    position: i64,
    base: Option<Original>,
    edits: Vec<Edit>,
    /// Como quedaría, con `\n`.
    text: String,
}

/// Lo que ha pasado al proponer algo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refused {
    /// No se puede leer, así que tampoco cambiar.
    Unreadable(Refusal),
    /// Se quería crear y ya existe.
    Exists,
    /// Sería a la vez un archivo y una carpeta.
    Clash,
    Many(usize),
    Nowhere(Option<(usize, String)>),
    /// Lo nuevo es igual que lo viejo.
    Same,
    Build(BuildProblem),
}

/// Un proyecto como lo ve el modelo mientras contesta: el del disco con lo que ha
/// propuesto encima.
pub(crate) struct Draft {
    project: Arc<Project>,
    files: Mutex<BTreeMap<String, DraftFile>>,
}

impl Draft {
    pub(crate) fn new(project: Arc<Project>) -> Self {
        Self {
            project,
            files: Mutex::default(),
        }
    }

    /// La carpeta del usuario; `None` si es un `.zip`.
    pub(crate) fn root(&self) -> Option<&super::disk::Root> {
        self.project.root()
    }

    pub(crate) fn text(&self, path: &RelPath, cancel: &AtomicBool) -> Result<String, Refusal> {
        if let Some(file) = locked(&self.files).get(&path.key()) {
            return Ok(file.text.clone());
        }
        self.project.text(path, cancel)
    }

    /// Lo que se escribiría en el disco si se aplicara lo propuesto; de lo que no se
    /// cambia, lo que hay (T10, fase 1).
    pub(crate) fn bytes(
        &self,
        path: &RelPath,
        max: u64,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, Refusal> {
        if let Some(file) = locked(&self.files).get(&path.key()) {
            return build(file.base.as_ref(), &file.edits)
                .map(|built| built.bytes)
                .map_err(|_| Refusal::Unreadable);
        }
        self.project.bytes(path, max, cancel)
    }

    /// [`Project::walk`], y además los archivos nuevos que ha propuesto.
    pub(crate) fn walk(
        &self,
        path: &RelPath,
        cancel: &AtomicBool,
        visit: &mut dyn FnMut(&RelPath, Option<u64>) -> bool,
    ) -> Result<Walked, Refusal> {
        let new: Vec<(RelPath, u64)> = locked(&self.files)
            .values()
            .filter(|file| file.base.is_none() && file.path.is_within(path))
            .map(|file| (file.path.clone(), file.text.len() as u64))
            .collect();
        let mut going = true;
        let walked = self.project.walk(path, cancel, &mut |file, size| {
            going = visit(file, size);
            going
        });
        let walked = match walked {
            // Una carpeta que solo existe en lo que ha propuesto.
            Err(Refusal::NotFound) if !new.is_empty() => Walked::default(),
            walked => walked?,
        };
        for (file, size) in new {
            if walked.stopped || !going {
                break;
            }
            going = visit(&file, Some(size));
        }
        Ok(walked)
    }

    /// Propone un archivo que no existe.
    pub(crate) fn create(&self, path: &RelPath, content: &str) -> Result<Proposal, Refused> {
        if locked(&self.files).contains_key(&path.key()) {
            return Err(Refused::Exists);
        }
        // Ni una carpeta donde ha propuesto un archivo, ni al revés: al aplicarlos, el
        // segundo no podría escribirse.
        if locked(&self.files).values().any(|file| {
            file.base.is_none() && (path.is_within(&file.path) || file.path.is_within(path))
        }) {
            return Err(Refused::Clash);
        }
        match self.project.can_create(path) {
            Ok(()) => {}
            Err(Refusal::WrongKind) => return Err(Refused::Exists),
            Err(refusal) => return Err(Refused::Unreadable(refusal)),
        }
        let edit = Edit {
            old: String::new(),
            new: plain(content),
            all: false,
        };
        self.keep(path, None, vec![edit])
    }

    /// Propone quitar un texto y poner otro.
    pub(crate) fn change(
        &self,
        path: &RelPath,
        old: &str,
        new: &str,
        all: bool,
        cancel: &AtomicBool,
    ) -> Result<Proposal, Refused> {
        let known = locked(&self.files)
            .get(&path.key())
            .map(|file| (file.base.clone(), file.edits.clone(), file.text.clone()));
        let (base, mut edits, text) = match known {
            Some(known) => known,
            None => {
                let original = self
                    .project
                    .original(path, cancel)
                    .map_err(Refused::Unreadable)?;
                let text = plain(&original.text);
                (Some(original), Vec::new(), text)
            }
        };
        let edit = match find(&text, &plain(old), &plain(new), all) {
            Found::Here(edit) if edit.old == edit.new => return Err(Refused::Same),
            Found::Here(edit) => edit,
            Found::Many(times) => return Err(Refused::Many(times)),
            Found::Nowhere(place) => return Err(Refused::Nowhere(place)),
        };
        if base.is_none() {
            // De un archivo nuevo se guarda cómo queda, no cómo se ha llegado.
            let text = apply(&text, &edit).ok_or(Refused::Nowhere(None))?;
            edits = vec![Edit {
                old: String::new(),
                new: text,
                all: false,
            }];
        } else {
            edits.push(edit);
        }
        self.keep(path, base, edits)
    }

    fn keep(
        &self,
        path: &RelPath,
        base: Option<Original>,
        edits: Vec<Edit>,
    ) -> Result<Proposal, Refused> {
        let built = build(base.as_ref(), &edits).map_err(Refused::Build)?;
        let before = base.as_ref().map_or("", |original| &original.text);
        let mut files = locked(&self.files);
        let next = files.len() as i64 + 1;
        let position = files.get(&path.key()).map_or(next, |file| file.position);
        let proposal = Proposal {
            position,
            path: path.to_string(),
            base: base.as_ref().map(|original| original.digest),
            result: built.digest,
            edits: edits.clone(),
            diff: diff(before, &built.text),
        };
        files.insert(
            path.key(),
            DraftFile {
                path: path.clone(),
                position,
                base,
                edits,
                text: built.text,
            },
        );
        Ok(proposal)
    }
}

#[cfg(test)]
mod tests;
