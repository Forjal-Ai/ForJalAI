//! Dónde se guarda lo que se ha leído, y las imágenes: una carpeta por conversación, que se borra con
//! ella.
//!
//! Mientras se escribe la pregunta está en `pending`, y pasa a la de su conversación al enviarla. Al
//! abrir ForJalAI se vacía `pending` y se quita lo que ya no sea de nadie: si se cerró a medias, no
//! queda nada suelto. El archivo del usuario no se guarda nunca; de una imagen, la copia reducida que
//! ha escrito la ventana.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

use super::Reading;

pub(crate) const FOLDER: &str = "attachments";
const PENDING: &str = "pending";
/// Una lectura guardada no pasa de lo que puede contestar el lector.
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Cómo acaban una lectura y una imagen.
const READING: &str = "json";
const PICTURE: &str = "img";

pub(crate) struct Shelf {
    folder: PathBuf,
}

/// Un identificador es parte de una ruta: solo letras, cifras y guiones.
fn is_plain(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// La carpeta de una conversación. Su identificador lo pone la interfaz: aquí, solo su huella.
fn key(conversation: &str) -> String {
    let digest = Sha256::digest(conversation.as_bytes());
    digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidInput.into()
}

impl Shelf {
    pub(crate) fn new(data: &Path) -> Self {
        Self {
            folder: data.join(FOLDER),
        }
    }

    fn pending(&self, file: &str) -> PathBuf {
        self.folder.join(PENDING).join(file)
    }

    fn own(&self, conversation: &str, file: &str) -> PathBuf {
        self.folder.join(key(conversation)).join(file)
    }

    /// Guarda lo leído hasta que se envíe la pregunta.
    pub(crate) fn keep(&self, id: &str, reading: &Reading) -> io::Result<()> {
        self.put(id, READING, &serde_json::to_vec(reading)?)
    }

    /// Guarda una imagen, igual.
    pub(crate) fn keep_picture(&self, id: &str, bytes: &[u8]) -> io::Result<()> {
        self.put(id, PICTURE, bytes)
    }

    fn put(&self, id: &str, kind: &str, whole: &[u8]) -> io::Result<()> {
        if !is_plain(id) {
            return Err(invalid());
        }
        let folder = self.folder.join(PENDING);
        fs::create_dir_all(&folder)?;
        // Con otro nombre hasta que esté entero.
        let partial = folder.join(format!("{id}.partial"));
        let done = fs::write(&partial, whole)
            .and_then(|()| fs::rename(&partial, self.pending(&file_of(id, kind))));
        if done.is_err() {
            let _ = fs::remove_file(&partial);
        }
        done
    }

    /// El usuario lo quita antes de enviar.
    pub(crate) fn drop_pending(&self, id: &str) {
        if is_plain(id) {
            for kind in [READING, PICTURE] {
                let _ = fs::remove_file(self.pending(&file_of(id, kind)));
            }
        }
    }

    /// Pasa a ser de esa conversación. `false` = no está en ninguna parte.
    pub(crate) fn claim(&self, conversation: &str, id: &str) -> io::Result<bool> {
        if !is_plain(id) {
            return Err(invalid());
        }
        for kind in [READING, PICTURE] {
            let file = file_of(id, kind);
            let (from, to) = (self.pending(&file), self.own(conversation, &file));
            if to.is_file() {
                return Ok(true);
            }
            if !from.is_file() {
                continue;
            }
            if let Some(folder) = to.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::rename(from, to)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Lo que se leyó; `None` = ya no está, o está dañado.
    pub(crate) fn read(&self, conversation: &str, id: &str) -> Option<Reading> {
        serde_json::from_slice(&self.bytes(conversation, id, READING)?).ok()
    }

    /// Una imagen, tal como la escribió la ventana.
    pub(crate) fn picture(&self, conversation: &str, id: &str) -> Option<Vec<u8>> {
        self.bytes(conversation, id, PICTURE)
    }

    fn bytes(&self, conversation: &str, id: &str, kind: &str) -> Option<Vec<u8>> {
        if !is_plain(id) {
            return None;
        }
        let file = file_of(id, kind);
        [self.own(conversation, &file), self.pending(&file)]
            .iter()
            .find_map(|path| {
                let is_fair = fs::metadata(path).is_ok_and(|facts| facts.len() <= MAX_BYTES);
                is_fair.then(|| fs::read(path).ok()).flatten()
            })
    }

    /// Se ha borrado la conversación.
    pub(crate) fn forget(&self, conversation: &str) {
        let _ = fs::remove_dir_all(self.folder.join(key(conversation)));
    }

    /// Al abrir ForJalAI: lo que se dejó sin enviar.
    pub(crate) fn clear_pending(&self) {
        let _ = fs::remove_dir_all(self.folder.join(PENDING));
    }

    /// Al abrir ForJalAI: quita lo que no es de ninguna pregunta. `known`, las parejas de conversación
    /// y adjunto que hay en la base.
    pub(crate) fn sweep(&self, known: &[(String, String)]) {
        let known: HashSet<(String, String)> = known
            .iter()
            .flat_map(|(conversation, id)| {
                [READING, PICTURE].map(|kind| (key(conversation), file_of(id, kind)))
            })
            .collect();
        let name = |entry: &fs::DirEntry| entry.file_name().to_string_lossy().into_owned();
        for folder in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let owner = name(&folder);
            // Solo lo que hace ForJalAI: la carpeta es suya, pero podría haber algo más.
            let is_own = owner.len() == 32 && owner.bytes().all(|byte| byte.is_ascii_hexdigit());
            if !is_own || !folder.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            for file in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
                if !known.contains(&(owner.clone(), name(&file))) {
                    let _ = fs::remove_file(file.path());
                }
            }
            // Solo si se ha quedado vacía.
            let _ = fs::remove_dir(folder.path());
        }
    }
}

fn file_of(id: &str, kind: &str) -> String {
    format!("{id}.{kind}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::{Document, Format, Unit};

    struct Folder(PathBuf);

    impl Folder {
        fn new(tag: &str) -> (Self, Shelf) {
            let path =
                std::env::temp_dir().join(format!("forjal-estante-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            let shelf = Shelf::new(&path);
            (Self(path), shelf)
        }

        /// Todos los archivos que hay, por su ruta.
        fn files(&self) -> Vec<String> {
            let mut found = Vec::new();
            for folder in fs::read_dir(self.0.join(FOLDER)).unwrap().flatten() {
                for file in fs::read_dir(folder.path()).unwrap().flatten() {
                    let (folder, file) = (folder.file_name(), file.file_name());
                    found.push(format!("{}/{}", folder.display(), file.display()));
                }
            }
            found.sort();
            found
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn reading(text: &str) -> Reading {
        let mut document = Document::new(Format::Pdf, Unit::Page);
        document.parts.push(text.to_string());
        Reading {
            documents: vec![document],
            skipped: Vec::new(),
        }
    }

    #[test]
    fn pasa_a_su_conversacion_al_enviarla_y_se_va_con_ella() {
        let (folder, shelf) = Folder::new("ciclo");
        shelf.keep("a-1", &reading("uno")).unwrap();
        shelf.keep("a-2", &reading("dos")).unwrap();
        // Antes de enviarla ya se puede ver.
        assert_eq!(shelf.read("c", "a-1"), Some(reading("uno")));
        assert!(shelf.claim("c", "a-1").unwrap());
        assert_eq!(
            folder.files(),
            [format!("{}/a-1.json", key("c")), "pending/a-2.json".into()]
        );
        // Otra vez, por si se reintenta. Y uno que no existe.
        assert!(shelf.claim("c", "a-1").unwrap());
        assert!(!shelf.claim("c", "a-3").unwrap());
        assert_eq!(shelf.read("c", "a-1"), Some(reading("uno")));
        assert_eq!(shelf.read("otra", "a-1"), None);
        shelf.drop_pending("a-2");
        shelf.forget("c");
        assert!(folder.files().is_empty());
    }

    #[test]
    fn una_imagen_se_guarda_y_se_va_igual() {
        let (folder, shelf) = Folder::new("imagen");
        shelf.keep_picture("a-1", b"una imagen").unwrap();
        shelf.keep_picture("a-2", b"otra").unwrap();
        assert_eq!(
            shelf.picture("c", "a-1").as_deref(),
            Some(&b"una imagen"[..])
        );
        // No es una lectura.
        assert_eq!(shelf.read("c", "a-1"), None);
        assert!(shelf.claim("c", "a-1").unwrap() && shelf.claim("c", "a-1").unwrap());
        shelf.drop_pending("a-2");
        assert_eq!(folder.files(), [format!("{}/a-1.img", key("c"))]);
        shelf.sweep(&[("c".to_string(), "a-1".to_string())]);
        assert_eq!(
            shelf.picture("c", "a-1").as_deref(),
            Some(&b"una imagen"[..])
        );
        assert_eq!(shelf.picture("otra", "a-1"), None);
        assert_eq!(shelf.picture("c", "../a-1"), None);
        shelf.sweep(&[]);
        assert!(folder.files().is_empty());
    }

    #[test]
    fn un_nombre_no_saca_de_la_carpeta() {
        let (_folder, shelf) = Folder::new("nombres");
        for id in [
            "",
            "..",
            "../a",
            r"..\a",
            "a/b",
            "a.b",
            "C:a",
            "año",
            &"x".repeat(65),
        ] {
            assert!(shelf.keep(id, &reading("x")).is_err(), "{id}");
            assert!(shelf.claim("c", id).is_err(), "{id}");
            assert_eq!(shelf.read("c", id), None, "{id}");
            shelf.drop_pending(id);
        }
        // El de la conversación puede ser cualquier cosa: se usa su huella.
        shelf.keep("a", &reading("x")).unwrap();
        assert!(shelf.claim("../../fuera", "a").unwrap());
        assert_eq!(shelf.read("../../fuera", "a"), Some(reading("x")));
        assert_eq!(key("../../fuera").len(), 32);
    }

    #[test]
    fn al_abrir_solo_queda_lo_que_es_de_alguien() {
        let (folder, shelf) = Folder::new("barrer");
        for id in ["a", "b", "c", "suelto"] {
            shelf.keep(id, &reading(id)).unwrap();
        }
        shelf.claim("una", "a").unwrap();
        shelf.claim("una", "b").unwrap();
        shelf.claim("borrada", "c").unwrap();
        let mine = folder.0.join(FOLDER).join("mio");
        fs::create_dir_all(&mine).unwrap();
        fs::write(mine.join("nota.txt"), "x").unwrap();
        let known = [("una".to_string(), "a".to_string())];
        shelf.sweep(&known);
        // Lo que se acaba de adjuntar no se toca: se barre mientras ya se puede escribir.
        let mine = format!("{}/a.json", key("una"));
        assert_eq!(
            folder.files(),
            [&mine, "mio/nota.txt", "pending/suelto.json"]
        );
        shelf.clear_pending();
        assert_eq!(folder.files(), [&mine, "mio/nota.txt"]);
        // Sin carpeta no hay nada que barrer.
        fs::remove_dir_all(folder.0.join(FOLDER)).unwrap();
        shelf.sweep(&known);
    }

    #[test]
    fn uno_danado_es_como_si_no_estuviera() {
        let (folder, shelf) = Folder::new("danado");
        shelf.keep("a", &reading("x")).unwrap();
        fs::write(folder.0.join(FOLDER).join(PENDING).join("a.json"), "{roto").unwrap();
        assert_eq!(shelf.read("c", "a"), None);
    }
}
