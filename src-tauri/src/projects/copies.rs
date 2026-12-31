//! Las copias de lo que había en un archivo antes de cambiarlo (T8, fase 3b).
//!
//! Van fuera del proyecto, con los datos de ForJalAI, y cada una se llama como su
//! SHA-256: así se sabe si sigue entera, y dos iguales ocupan una vez. «Deshacer»
//! las necesita, también tras reiniciar.
//!
//! Se quedan [`KEPT`] y ocupan como mucho [`MAX_BYTES`]; si hace falta sitio, se van
//! las más antiguas. Se mira al guardar otra: en reposo nada toca el disco.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::write::Digest;

/// Lo mismo que la copia de la base antes de actualizarla (decisión 123).
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const MAX_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Copies {
    folder: PathBuf,
}

impl Copies {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn path(&self, digest: Digest) -> PathBuf {
        self.folder.join(digest.to_string())
    }

    /// Guarda una copia y comprueba que se puede leer.
    pub(crate) fn save(&self, bytes: &[u8]) -> std::io::Result<Digest> {
        let digest = Digest::of(bytes);
        let path = self.path(digest);
        if self.read(digest).is_some() {
            // Ya está: que cuente desde hoy.
            let file = std::fs::OpenOptions::new().write(true).open(&path)?;
            file.set_modified(SystemTime::now())?;
            return Ok(digest);
        }
        std::fs::create_dir_all(&self.folder)?;
        let partial = path.with_extension("parcial");
        let written = std::fs::File::create(&partial).and_then(|mut file| {
            std::io::Write::write_all(&mut file, bytes)?;
            file.sync_all()
        });
        if let Err(error) = written.and_then(|()| std::fs::rename(&partial, &path)) {
            let _ = std::fs::remove_file(&partial);
            return Err(error);
        }
        if self.read(digest).is_none() {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        self.prune(digest, SystemTime::now(), MAX_BYTES);
        Ok(digest)
    }

    /// La copia, si está y sigue entera.
    pub(crate) fn read(&self, digest: Digest) -> Option<Vec<u8>> {
        let bytes = std::fs::read(self.path(digest)).ok()?;
        (Digest::of(&bytes) == digest).then_some(bytes)
    }

    /// Quita las que sobran. La que se acaba de guardar se queda siempre.
    fn prune(&self, just_saved: Digest, now: SystemTime, max: u64) {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return;
        };
        let mut copies: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter(|entry| is_ours(&entry.path()))
            .filter_map(|entry| {
                let data = entry.metadata().ok()?;
                Some((data.modified().ok()?, data.len(), entry.path()))
            })
            .collect();
        let own = self.path(just_saved);
        let mut kept: u64 = copies
            .iter()
            .filter(|(_, _, path)| *path == own)
            .map(|(_, bytes, _)| bytes)
            .sum();
        copies.retain(|(_, _, path)| *path != own);
        // Primero las más nuevas.
        copies.sort_by_key(|(saved, _, _)| std::cmp::Reverse(*saved));
        for (saved, bytes, path) in copies {
            let old = now.duration_since(saved).is_ok_and(|age| age > KEPT);
            if !old && kept + bytes <= max {
                kept += bytes;
            } else {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// Solo lo que ha puesto ForJalAI: un SHA-256, o uno a medias.
fn is_ours(path: &Path) -> bool {
    path.extension().is_none_or(|kind| kind == "parcial")
        && path
            .file_stem()
            .and_then(|name| name.to_str())
            .is_some_and(|name| Digest::parse(name).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::disk::tests::TempDir;

    fn aged(copies: &Copies, digest: Digest, days: u64) {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(copies.path(digest))
            .unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60))
            .unwrap();
    }

    #[test]
    fn guarda_y_devuelve_byte_a_byte() {
        let dir = TempDir::new("copias");
        let copies = Copies::new(dir.0.join("no/existe/aun"));
        let every: Vec<u8> = (0..=255).collect();
        let digest = copies.save(&every).unwrap();
        assert_eq!(copies.read(digest).unwrap(), every);
        assert_eq!(copies.save(&every).unwrap(), digest);
        assert_eq!(std::fs::read_dir(&copies.folder).unwrap().count(), 1);
        assert_eq!(copies.read(Digest::of(b"otra")), None);
    }

    #[test]
    fn una_copia_estropeada_no_se_devuelve_y_se_vuelve_a_guardar() {
        let dir = TempDir::new("copias-mal");
        let copies = Copies::new(dir.0.clone());
        let digest = copies.save(b"bien").unwrap();
        std::fs::write(copies.path(digest), "mal").unwrap();
        assert_eq!(copies.read(digest), None);
        copies.save(b"bien").unwrap();
        assert_eq!(copies.read(digest).unwrap(), b"bien");
    }

    #[test]
    fn a_los_treinta_dias_se_van_y_las_de_antes_no() {
        let dir = TempDir::new("copias-viejas");
        for name in ["notas.txt", "notas", "apuntes.parcial"] {
            dir.write(name, "no es una copia");
        }
        let copies = Copies::new(dir.0.clone());
        let old = copies.save(b"vieja").unwrap();
        let recent = copies.save(b"reciente").unwrap();
        aged(&copies, old, 31);
        aged(&copies, recent, 29);
        // Aunque sean muy viejos, los que no ha puesto ForJalAI se quedan.
        for name in ["notas", "apuntes.parcial"] {
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(dir.0.join(name))
                .unwrap();
            file.set_modified(SystemTime::now() - 3 * KEPT).unwrap();
        }
        copies.save(b"otra").unwrap();
        assert_eq!(copies.read(old), None);
        assert!(copies.read(recent).is_some());
        for name in ["notas.txt", "notas", "apuntes.parcial"] {
            assert!(dir.0.join(name).exists(), "{name}");
        }
        // Volver a guardar la misma cuenta desde hoy.
        aged(&copies, recent, 29);
        copies.save(b"reciente").unwrap();
        copies.prune(
            recent,
            SystemTime::now() + Duration::from_secs(29 * 24 * 60 * 60),
            MAX_BYTES,
        );
        assert!(copies.read(recent).is_some());
    }

    #[test]
    fn si_ocupan_demasiado_se_van_las_mas_antiguas() {
        let dir = TempDir::new("copias-muchas");
        let copies = Copies::new(dir.0.clone());
        let saved: Vec<Digest> = (0..4u8)
            .map(|n| {
                let digest = copies.save(&[n; 100]).unwrap();
                aged(&copies, digest, 10 - u64::from(n));
                digest
            })
            .collect();
        copies.prune(saved[0], SystemTime::now(), 300);
        let left: Vec<bool> = saved
            .iter()
            .map(|digest| copies.read(*digest).is_some())
            .collect();
        // La primera es la más antigua, pero es la que se acaba de guardar.
        assert_eq!(left, [true, false, true, true]);
    }
}
