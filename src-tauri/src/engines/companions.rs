//! Los archivos que acompañan a un modelo (T12): los que su autor publica aparte y el motor abre
//! con él. Uno le adelanta palabras a Gemma 4; otro hace que un modelo vea imágenes (T13).
//!
//! Solo cuentan los de la tabla ([`super::model_knowledge`]) que están junto al modelo y miden lo
//! publicado: uno a medias o de otra versión impediría arrancar.

use std::path::{Path, PathBuf};

use super::model_knowledge::{CompanionRole, Download, GgufDownload, GgufVision, VARIANTS};
use super::recommender::has_name;

/// Los GGUF de la tabla.
fn packs() -> impl Iterator<Item = &'static GgufDownload> {
    VARIANTS
        .iter()
        .filter_map(|variant| match &variant.download {
            Download::Gguf(pack) => Some(pack),
            _ => None,
        })
}

/// El modelo de la tabla que es `model`, que mide `size_bytes`.
fn known(model: &Path, size_bytes: u64) -> Option<&'static GgufDownload> {
    packs().find(|pack| pack.size_bytes == size_bytes && has_name(model, pack.file))
}

/// Con qué ve imágenes un modelo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Vision {
    pub pack: &'static GgufDownload,
    pub known: &'static GgufVision,
    /// Dónde está. `None` = aún no se ha bajado.
    pub file: Option<PathBuf>,
}

/// Lo que hace ver al modelo de `model`, que mide `size_bytes`. Se busca a su lado y, si el modelo no
/// está en la carpeta de ForJalAI, donde lo baja ForJalAI (`models`). `None` = no ve, o no se sabe.
pub(crate) fn vision(model: &Path, size_bytes: u64, models: Option<&Path>) -> Option<Vision> {
    let pack = known(model, size_bytes)?;
    let known = pack.vision.as_ref()?;
    let own = models.map(|models| models.join(pack.file_stem).join(known.file));
    let file = [Some(model.with_file_name(known.file)), own]
        .into_iter()
        .flatten()
        .find(|path| is_whole(path, known.size_bytes));
    Some(Vision { pack, known, file })
}

/// El que cumple `role` para el modelo de `model`, que mide `size_bytes`. `None` = no lleva
/// ninguno, no está, o el modelo no es el de la tabla.
pub(crate) fn beside(model: &Path, size_bytes: u64, role: CompanionRole) -> Option<PathBuf> {
    known(model, size_bytes)?
        .companions
        .iter()
        .filter(|companion| companion.role == role)
        .map(|companion| (model.with_file_name(companion.file), companion.size_bytes))
        .find(|(path, size)| is_whole(path, *size))
        .map(|(path, _)| path)
}

/// ¿Está el archivo, entero?
pub(crate) fn is_whole(path: &Path, size_bytes: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == size_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes::native_tests::TestDir;

    /// Un archivo que dice medir eso, sin escribirlo.
    fn sized(path: &Path, bytes: u64) {
        let file = std::fs::File::create(path).expect("crear");
        file.set_len(bytes).expect("medir");
    }

    #[test]
    fn lo_que_hace_ver_se_busca_junto_al_modelo_y_donde_lo_baja_forjal() {
        let pack = packs().find(|pack| pack.vision.is_some()).expect("uno ve");
        let known = pack.vision.as_ref().expect("ese");
        let dir = TestDir::new("vision");
        let (model, models) = (
            dir.path().join("mio").join(pack.file),
            dir.path().join("gguf"),
        );
        std::fs::create_dir_all(model.parent().expect("carpeta")).expect("crear");
        let found = |size| vision(&model, size, Some(&models)).map(|vision| vision.file);
        // Se sabe que ve, y que le falta.
        assert_eq!(found(pack.size_bytes), Some(None));
        assert_eq!(found(pack.size_bytes + 1), None);
        let own = models.join(pack.file_stem).join(known.file);
        std::fs::create_dir_all(own.parent().expect("carpeta")).expect("crear");
        sized(&own, known.size_bytes - 1);
        assert_eq!(found(pack.size_bytes), Some(None));
        sized(&own, known.size_bytes);
        assert_eq!(found(pack.size_bytes), Some(Some(own)));
        // Mejor el que está con él.
        let beside_it = model.with_file_name(known.file);
        sized(&beside_it, known.size_bytes);
        assert_eq!(found(pack.size_bytes), Some(Some(beside_it)));
        let blind = packs()
            .find(|pack| pack.vision.is_none())
            .expect("uno no ve");
        assert_eq!(
            vision(&dir.path().join(blind.file), blind.size_bytes, None),
            None
        );
    }

    #[test]
    fn solo_vale_el_que_esta_junto_al_modelo_y_entero() {
        let pack = packs()
            .find(|pack| !pack.companions.is_empty())
            .expect("uno de la tabla lleva acompañante");
        let companion = &pack.companions[0];
        let dir = TestDir::new("acompanante");
        let model = dir.path().join(pack.file);
        let beside_it = dir.path().join(companion.file);
        let found = |size| beside(&model, size, companion.role);
        assert_eq!(found(pack.size_bytes), None);
        // A medias.
        sized(&beside_it, companion.size_bytes - 1);
        assert_eq!(found(pack.size_bytes), None);
        sized(&beside_it, companion.size_bytes);
        assert_eq!(found(pack.size_bytes), Some(beside_it));
        // Otro archivo con el mismo nombre: no es el modelo para el que se hizo.
        assert_eq!(found(pack.size_bytes + 1), None);
        assert_eq!(
            beside(
                &dir.path().join("otro.gguf"),
                pack.size_bytes,
                companion.role
            ),
            None
        );
    }
}
