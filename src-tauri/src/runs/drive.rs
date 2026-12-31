//! Una letra de unidad para la copia, solo mientras se ejecuta algo (T10, fase 2).
//!
//! Encerrado, un programa no puede mirar `C:\`: Windows no se lo deja ni para saber que está.
//! Muchas herramientas empiezan por ahí para buscar un archivo o para saber cuál es una ruta
//! de verdad, y se rinden: Vite 5, `tsup`, Angular, pnpm… Con la copia en la raíz de una
//! unidad suya, lo ven todo desde arriba. De 40 órdenes probadas, así van las 40; sin ella,
//! 35, y con remiendos distintos para cada una (2026-12-25).
//!
//! Es lo mismo que hace `subst`: no hace falta ser administrador, solo la ve este usuario y
//! se quita al acabar. No se avisa a Windows de que está: el Explorador no abre nada.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{
    DDD_EXACT_MATCH_ON_REMOVE, DDD_NO_BROADCAST_SYSTEM, DDD_RAW_TARGET_PATH, DDD_REMOVE_DEFINITION,
    DefineDosDeviceW, GetLogicalDrives, QueryDosDeviceW,
};

use crate::projects::disk::wide;

/// Por este orden. Las de la red suelen ir de la Z hacia atrás, y los discos, de la C hacia
/// delante: lo de en medio casi siempre está libre.
const LETTERS: &str = "VUTSRQPONMLKJIWHGXFYZED";
/// Así se llama por dentro lo que hay detrás de una letra que lleva a una carpeta.
const INSIDE: &str = r"\??\";

/// La unidad. Se quita al soltarla.
#[derive(Debug)]
pub(crate) struct Drive {
    letter: char,
    target: String,
}

impl Drive {
    /// La primera letra libre, o `wanted` si lo está. `None`: no queda ninguna, o Windows no
    /// ha querido.
    pub(crate) fn map(folder: &Path, wanted: Option<char>) -> Option<Self> {
        let target = format!("{INSIDE}{}", folder.to_str()?.trim_end_matches('\\'));
        // SAFETY: no recibe nada.
        let used = unsafe { GetLogicalDrives() };
        let free = |letter: &char| {
            used & (1 << (u32::from(*letter) - u32::from('A'))) == 0 && behind(*letter).is_none()
        };
        wanted
            .into_iter()
            .chain(LETTERS.chars())
            .filter(free)
            .find(|letter| define(*letter, &target, 0))
            .map(|letter| Self { letter, target })
    }

    #[cfg(test)]
    pub(crate) fn letter(&self) -> char {
        self.letter
    }

    /// `V:\`
    pub(crate) fn root(&self) -> PathBuf {
        root(self.letter)
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        remove(self.letter, &self.target);
    }
}

/// `V:\`
pub(crate) fn root(letter: char) -> PathBuf {
    PathBuf::from(format!(r"{letter}:\"))
}

/// Quita las que dejara un ForJalAI que se cerró a la fuerza: las que llevan ahí dentro.
pub(crate) fn sweep(place: &Path) {
    let Some(place) = place.to_str() else { return };
    let place = format!("{INSIDE}{}\\", place.trim_end_matches('\\')).to_lowercase();
    for letter in LETTERS.chars() {
        if let Some(target) = behind(letter)
            && target.to_lowercase().starts_with(&place)
        {
            remove(letter, &target);
        }
    }
}

fn define(letter: char, target: &str, more: u32) -> bool {
    let name = wide(std::ffi::OsStr::new(&format!("{letter}:")));
    let target = wide(std::ffi::OsStr::new(target));
    let flags = DDD_RAW_TARGET_PATH | DDD_NO_BROADCAST_SYSTEM | more;
    // SAFETY: las dos cadenas acaban en NUL y viven durante la llamada.
    unsafe { DefineDosDeviceW(flags, name.as_ptr(), target.as_ptr()) != 0 }
}

/// Solo la que lleva a ese sitio: si alguien ha puesto otra encima, no se toca.
fn remove(letter: char, target: &str) {
    define(
        letter,
        target,
        DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE,
    );
}

/// Lo que hay detrás de una letra; `None` si no hay nada.
fn behind(letter: char) -> Option<String> {
    let name = wide(std::ffi::OsStr::new(&format!("{letter}:")));
    let mut found = [0u16; 1024];
    // SAFETY: el nombre acaba en NUL y `found` es memoria propia de ese tamaño.
    let length =
        unsafe { QueryDosDeviceW(name.as_ptr(), found.as_mut_ptr(), found.len() as u32) } as usize;
    // Puede haber varias, una detrás de otra: manda la primera.
    let first = found[..length].split(|unit| *unit == 0).next()?;
    (!first.is_empty()).then(|| String::from_utf16_lossy(first))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::disk::tests::TempDir;

    #[test]
    fn lleva_a_la_carpeta_y_se_quita_al_soltarla() {
        let dir = TempDir::new("unidad con espacios y ñ");
        std::fs::write(dir.0.join("a.txt"), "x").expect("escribir");
        let drive = Drive::map(&dir.0, None).expect("una letra libre");
        let root = drive.root();
        assert_eq!(std::fs::read(root.join("a.txt")).expect("leer"), b"x");
        std::fs::write(root.join("b.txt"), "y").expect("escribir");
        assert_eq!(std::fs::read(dir.0.join("b.txt")).expect("leer"), b"y");

        // La misma letra no se da dos veces, ni aunque se pida.
        let other = Drive::map(&dir.0, Some(drive.letter())).expect("otra letra");
        assert_ne!(drive.letter(), other.letter());
        drop(drive);
        assert!(!root.exists());
        // Y si está libre, la que se pide.
        let letter = other.letter();
        drop(other);
        let again = Drive::map(&dir.0, Some(letter)).expect("la de antes");
        assert_eq!(again.letter(), letter);
    }

    #[test]
    fn al_empezar_se_quitan_solo_las_que_quedaron() {
        let dir = TempDir::new("unidad-olvidada");
        let (mine, other) = (dir.0.join("banco"), dir.0.join("banco de otro"));
        for folder in [mine.join("uno"), other.clone()] {
            std::fs::create_dir_all(folder).expect("crear");
        }
        let forgotten = Drive::map(&mine.join("uno"), None).expect("letra");
        let letter = forgotten.letter();
        std::mem::forget(forgotten);
        let kept = Drive::map(&other, None).expect("letra");
        sweep(&mine);
        assert!(!root(letter).exists());
        assert!(kept.root().exists());
    }
}
