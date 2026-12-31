//! Una copia del proyecto en la que ejecutar (T10, fase 1).
//!
//! Lleva lo mismo que ve el modelo: lo que hay en el disco con sus cambios encima, y sin
//! lo oculto (`.env`, `.git`, `node_modules`…). Un programa que falla, o que borra algo, lo
//! hace aquí: al proyecto no llega nunca. Es también lo que permite probar un cambio
//! antes de que el usuario lo aplique.
//!
//! Cada vez se hace una nueva. Un programa puede dejar en su carpeta un enlace a otra del
//! usuario; si ForJalAI volviera a escribir en ella, escribiría allí. Lo único que se guarda de
//! una vez para otra son los paquetes instalados, que no puede cambiar ([`super::packages`]).

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::apps::turn::visible;
use crate::projects::disk::Refusal;
use crate::projects::draft::Draft;
use crate::projects::names::RelPath;

/// Con más, copiarlo tardaría más que lo que se quiere probar.
const MAX_FILES: usize = 5_000;
const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// La carpeta en la que nace el programa.
pub(super) const PROJECT: &str = "proyecto";
/// La que le hace de carpeta personal.
pub(super) const HOME: &str = "casa";
/// Partes de un proyecto con su propio `package.json`, como mucho.
const MAX_PLACES: usize = 200;

/// Por qué no se ha podido hacer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BenchProblem {
    TooBig,
    /// Lo ha parado el usuario.
    Stopped,
    NoSpace,
    Failed(String),
}

impl From<std::io::Error> for BenchProblem {
    fn from(error: std::io::Error) -> Self {
        if error.kind() == std::io::ErrorKind::StorageFull {
            Self::NoSpace
        } else {
            Self::Failed(error.to_string())
        }
    }
}

/// La copia. Se borra al soltarla.
pub(crate) struct Bench {
    folder: PathBuf,
    /// Lo que se ha copiado, para saber después qué hay de más.
    copied: HashSet<String>,
    /// Donde puede haber paquetes: la del proyecto, y las que tienen su `package.json`.
    places: Vec<RelPath>,
    /// La carpeta del usuario. El modelo no la ve: si un programa la dice, se quita.
    pub yours: Option<PathBuf>,
}

impl Bench {
    /// Una vacía. Los permisos se le dan ahora: lo que se copie después ya nace con ellos.
    pub(crate) fn empty(folder: PathBuf) -> Result<Self, BenchProblem> {
        // La que dejara un ForJalAI que se cerró a la fuerza.
        if folder.exists() {
            std::fs::remove_dir_all(&folder)?;
        }
        if let Some(place) = folder.parent() {
            std::fs::create_dir_all(place)?;
        }
        std::fs::create_dir(&folder)?;
        let bench = Self {
            folder,
            copied: HashSet::new(),
            places: vec![RelPath::default()],
            yours: None,
        };
        std::fs::create_dir(bench.project())?;
        std::fs::create_dir(bench.home())?;
        Ok(bench)
    }

    /// Copia en ella lo que ve el modelo.
    pub(crate) fn fill(&mut self, draft: &Draft, cancel: &AtomicBool) -> Result<(), BenchProblem> {
        self.fill_up_to(MAX_FILES, MAX_BYTES, draft, cancel)
    }

    fn fill_up_to(
        &mut self,
        max_files: usize,
        max_bytes: u64,
        draft: &Draft,
        cancel: &AtomicBool,
    ) -> Result<(), BenchProblem> {
        let project = self.project();
        let (mut files, mut bytes) = (0, 0);
        let mut problem = None;
        let walked = draft.walk(&RelPath::default(), cancel, &mut |path, size| {
            files += 1;
            bytes += size.unwrap_or(0);
            self.copied.insert(path.key());
            if let Some((last, folder)) = path.parts().split_last()
                && !folder.is_empty()
                && last.eq_ignore_ascii_case("package.json")
                && self.places.len() < MAX_PLACES
            {
                self.places.push(RelPath::from_parts(folder.to_vec()));
            }
            let done = if files > max_files || bytes > max_bytes {
                Err(BenchProblem::TooBig)
            } else {
                put(&project, path, max_bytes, draft, cancel)
            };
            problem = done.err();
            problem.is_none()
        });
        match (problem, walked) {
            _ if cancel.load(Ordering::Relaxed) => Err(BenchProblem::Stopped),
            (Some(problem), _) => Err(problem),
            (None, Ok(walked)) if walked.cut => Err(BenchProblem::TooBig),
            (None, Ok(_)) => Ok(()),
            (None, Err(refusal)) => Err(BenchProblem::Failed(format!("{refusal:?}"))),
        }
    }

    pub(crate) fn places(&self) -> &[RelPath] {
        &self.places
    }

    /// Los archivos que ha dejado un programa y no estaban, hasta `max`. No sigue enlaces, ni
    /// cuenta lo que deje entre los paquetes.
    pub(crate) fn left(&self, max: usize) -> Vec<String> {
        let mut found = Vec::new();
        let mut pending = vec![(self.project(), RelPath::default())];
        while let Some((folder, path)) = pending.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string())
                else {
                    continue;
                };
                let inner = path.join(&name);
                if kind.is_dir() {
                    if name != super::packages::MODULES {
                        pending.push((entry.path(), inner));
                    }
                } else if kind.is_file() && !self.copied.contains(&inner.key()) {
                    found.push(inner.to_string());
                    if found.len() >= max {
                        return found;
                    }
                }
            }
        }
        found.sort();
        found
    }

    /// Lo que llevan los primeros archivos de texto de esos, o su principio. Son datos de un
    /// programa: si uno es un enlace, no se sigue.
    pub(crate) fn show(&self, left: &[String], max: usize, bytes: usize) -> Vec<(String, String)> {
        let read = |name: &String| {
            let path = self.project().join(name.replace('/', "\\"));
            if !std::fs::symlink_metadata(&path).ok()?.is_file() {
                return None;
            }
            let mut start = Vec::new();
            std::fs::File::open(&path)
                .ok()?
                .take(bytes as u64 + 1)
                .read_to_end(&mut start)
                .ok()?;
            let more = start.len() > bytes;
            start.truncate(bytes);
            if start.contains(&0) {
                return None;
            }
            let mut text = String::from_utf8_lossy(&start).trim_end().to_string();
            if more {
                text.push_str("\n(…)");
            }
            (!text.is_empty()).then(|| (name.clone(), visible(&text)))
        };
        left.iter().filter_map(read).take(max).collect()
    }

    /// Todo: lo que puede leer el programa.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn project(&self) -> PathBuf {
        self.folder.join(PROJECT)
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.folder.join(HOME)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // No sigue los enlaces que haya dejado el programa.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn put(
    project: &Path,
    path: &RelPath,
    max: u64,
    draft: &Draft,
    cancel: &AtomicBool,
) -> Result<(), BenchProblem> {
    let bytes = match draft.bytes(path, max, cancel) {
        Ok(bytes) => bytes,
        // Uno que no se puede leer, o en el que ha aparecido una clave, falta en la copia
        // como faltaría para el modelo.
        Err(Refusal::TooBig) => return Err(BenchProblem::TooBig),
        Err(_) => return Ok(()),
    };
    let to = path
        .parts()
        .iter()
        .fold(project.to_path_buf(), |to, part| to.join(part));
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    Ok(std::fs::write(to, bytes)?)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::projects::disk::Places;
    use crate::projects::disk::tests::{TempDir, junction};
    use crate::projects::open::open;
    use crate::storage::ProjectKind;

    static NEVER: AtomicBool = AtomicBool::new(false);
    /// Inventada, con lo que hace falta para que se la reconozca.
    const KEY: &str = "-----BEGIN PRIVATE KEY-----\n\
        MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj\n";

    fn draft_of(folder: &Path) -> Draft {
        let opened = open(folder, ProjectKind::Folder, &Places::default()).expect("abrir");
        Draft::new(Arc::new(opened.project))
    }

    fn make(place: &Path, draft: &Draft, cancel: &AtomicBool) -> Result<Bench, BenchProblem> {
        let mut bench = Bench::empty(place.join("copia"))?;
        bench.fill(draft, cancel).map(|()| bench)
    }

    fn files_in(folder: &Path) -> Vec<String> {
        let mut found = Vec::new();
        let mut pending = vec![folder.to_path_buf()];
        while let Some(at) = pending.pop() {
            for entry in std::fs::read_dir(at).expect("leer").flatten() {
                if entry.path().is_dir() {
                    pending.push(entry.path());
                } else {
                    let path = entry.path();
                    let inside = path.strip_prefix(folder).expect("dentro");
                    found.push(inside.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        found.sort();
        found
    }

    #[test]
    fn lleva_lo_que_ve_el_modelo_y_no_toca_el_proyecto() {
        let dir = TempDir::new("banco");
        let project = dir.0.join("mío");
        for (name, text) in [
            ("a.js", "uno\r\n"),
            ("src/b.js", "dos"),
            (".env", "CLAVE=1"),
            ("node_modules/x/index.js", "x"),
            (".git/config", "x"),
            ("notas.txt", KEY),
        ] {
            let path = project.join(name);
            std::fs::create_dir_all(path.parent().expect("carpeta")).expect("crear");
            std::fs::write(path, text).expect("escribir");
        }
        std::fs::write(project.join("foto.png"), [0u8, 159, 146, 150]).expect("escribir");
        let draft = draft_of(&project);
        let path = |text: &str| RelPath::parse(text).expect("ruta");
        draft
            .change(&path("a.js"), "uno", "UNO", false, &NEVER)
            .expect("proponer");
        draft.create(&path("nuevo/c.js"), "tres").expect("proponer");

        let place = dir.0.join("banco");
        let bench = make(&place, &draft, &NEVER).expect("copiar");
        assert_eq!(
            files_in(&bench.project()),
            ["a.js", "foto.png", "nuevo/c.js", "src/b.js"]
        );
        // Con el cambio propuesto, y con sus saltos de línea.
        let read = |name: &str| std::fs::read(bench.project().join(name)).expect("leer");
        assert_eq!(read("a.js"), b"UNO\r\n");
        assert_eq!(read("foto.png"), [0u8, 159, 146, 150]);
        assert_eq!(
            std::fs::read(project.join("a.js")).expect("leer"),
            b"uno\r\n"
        );
        assert!(!project.join("nuevo").exists());
        assert_eq!(bench.left(9), Vec::<String>::new());
        std::fs::create_dir(bench.project().join("sale")).expect("crear");
        std::fs::write(bench.project().join("sale/x.csv"), "1").expect("escribir");
        assert_eq!(bench.left(9), ["sale/x.csv"]);

        // De lo que deja se ve lo que lleva, si es texto, hasta donde quepa.
        std::fs::write(bench.project().join("sale/b.bin"), [1, 0, 2]).expect("escribir");
        std::fs::write(bench.project().join("sale/c.txt"), "ñ".repeat(9)).expect("escribir");
        let left = bench.left(9);
        assert_eq!(left, ["sale/b.bin", "sale/c.txt", "sale/x.csv"]);
        let shown = |max, bytes| bench.show(&left, max, bytes);
        let text = |name: &str, text: &str| (name.to_string(), text.to_string());
        assert_eq!(
            shown(9, 18),
            [text("sale/c.txt", &"ñ".repeat(9)), text("sale/x.csv", "1")]
        );
        assert_eq!(shown(1, 4), [text("sale/c.txt", "ññ\n(…)")]);

        // Cada vez, una nueva, aunque la otra se quedara a medias; y al soltarla no queda nada.
        std::fs::write(bench.project().join("a.js"), "roto").expect("escribir");
        std::mem::forget(bench);
        let again = make(&place, &draft, &NEVER).expect("copiar");
        assert_eq!(
            files_in(&again.project()),
            ["a.js", "foto.png", "nuevo/c.js", "src/b.js"]
        );
        assert_eq!(
            std::fs::read(again.project().join("a.js")).expect("leer"),
            b"UNO\r\n"
        );
        drop(again);
        assert_eq!(files_in(&place), Vec::<String>::new());
        assert_eq!(std::fs::read_dir(&place).expect("leer").count(), 0);
    }

    #[test]
    fn sabe_que_carpetas_pueden_tener_paquetes() {
        let dir = TempDir::new("banco-partes");
        let project = dir.0.join("mío");
        // La del proyecto, siempre: puede tenerlos sin decirlo.
        for name in ["partes/una/package.json", "partes/otra/a.js"] {
            let path = project.join(name);
            std::fs::create_dir_all(path.parent().expect("carpeta")).expect("crear");
            std::fs::write(path, "{}").expect("escribir");
        }
        let bench = make(&dir.0.join("banco"), &draft_of(&project), &NEVER).expect("copiar");
        let mut places: Vec<String> = bench.places().iter().map(ToString::to_string).collect();
        places.sort();
        assert_eq!(places, ["", "partes/una"]);
        // Lo que un programa deje entre los paquetes no se cuenta.
        std::fs::create_dir_all(bench.project().join("partes/una/node_modules/x")).expect("crear");
        std::fs::write(bench.project().join("partes/una/node_modules/x/a.txt"), "1")
            .expect("escribir");
        assert_eq!(bench.left(9), Vec::<String>::new());
    }

    /// Un programa puede dejar en su carpeta un acceso a otra. Al borrarla, lo de detrás
    /// no se toca.
    #[test]
    fn al_borrarla_no_se_sigue_un_enlace() {
        let dir = TempDir::new("banco-enlace");
        let mine = dir.0.join("documentos");
        std::fs::create_dir_all(&mine).expect("crear");
        std::fs::write(mine.join("importante.txt"), "x").expect("escribir");
        let project = dir.0.join("vacío");
        std::fs::create_dir_all(&project).expect("crear");
        let bench = make(&dir.0.join("banco"), &draft_of(&project), &NEVER);
        let bench = bench.expect("copiar");
        let link = bench.project().join("enlace");
        junction(&link, &mine);
        assert!(link.join("importante.txt").exists(), "el enlace funciona");
        // Ni se enseña lo que hay detrás.
        assert_eq!(bench.left(9), Vec::<String>::new());
        let behind = ["enlace/importante.txt".to_string(), "enlace".to_string()];
        assert_eq!(bench.show(&behind[1..], 9, 99), []);
        let folder = bench.folder().to_path_buf();
        drop(bench);
        assert!(!folder.exists());
        assert!(mine.join("importante.txt").exists());
    }

    #[test]
    fn uno_enorme_no_se_copia_y_detener_lo_corta() {
        let dir = TempDir::new("banco-grande");
        let project = dir.0.join("grande");
        std::fs::create_dir_all(&project).expect("crear");
        let place = dir.0.join("banco");
        let draft = draft_of(&project);
        let stop = AtomicBool::new(true);
        std::fs::write(project.join("a.txt"), "x").expect("escribir");
        let stopped = make(&place, &draft, &stop).err();
        assert_eq!(stopped, Some(BenchProblem::Stopped));
        // Tampoco deja nada a medias.
        assert_eq!(std::fs::read_dir(&place).expect("leer").count(), 0);

        // Entre todos, y contándolos.
        std::fs::write(project.join("b.txt"), "yy").expect("escribir");
        for (files, bytes, fits) in [(2, 3, true), (1, 3, false), (2, 2, false)] {
            let mut bench = Bench::empty(place.join("copia")).expect("crear");
            let done = bench.fill_up_to(files, bytes, &draft, &NEVER);
            let expected = if fits {
                Ok(())
            } else {
                Err(BenchProblem::TooBig)
            };
            assert_eq!(done, expected, "{files} archivos y {bytes} bytes");
        }
    }
}
