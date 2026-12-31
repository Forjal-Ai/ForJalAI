//! Todo ocurre dentro de una carpeta temporal, también lo que se intenta mal: una
//! prueba que apuntara fuera sería peligrosa el día que fallara la protección.

use super::*;
use crate::projects::disk::tests::{TempDir, junction};

fn skill(name: &str, files: &[(&str, &str)]) -> Skill {
    let mut all = BTreeMap::from([(
        MAIN_FILE.to_string(),
        format!("---\nname: {name}\ndescription: Hace {name}.\n---\nTexto de {name}").into_bytes(),
    )]);
    for (path, text) in files {
        all.insert(path.to_string(), text.as_bytes().to_vec());
    }
    read::from_files(all, 0, name).unwrap()
}

fn shelf(tag: &str) -> (TempDir, Shelf) {
    let dir = TempDir::new(tag);
    let shelf = Shelf::new(dir.0.join("skills"));
    (dir, shelf)
}

fn names(shelf: &Shelf) -> Vec<String> {
    shelf.cards().into_iter().map(|card| card.name).collect()
}

#[test]
fn guarda_lista_y_devuelve_lo_mismo() {
    let (dir, shelf) = shelf("estante");
    assert!(shelf.cards().is_empty());
    let one = skill("acta", &[("references/ñ.md", "Formato 7")]);
    let card = shelf.save(&one, Origin::Written, 5).unwrap();
    shelf
        .save(&skill("abono", &[]), Origin::Written, 6)
        .unwrap();
    assert_eq!(names(&shelf), ["abono", "acta"]);
    assert_eq!(card.fingerprint(), one.fingerprint());
    assert_eq!(shelf.card("acta"), Some(card.clone()));
    assert!(shelf.is_whole(&card));
    assert_eq!(shelf.as_it_is("acta").unwrap(), one);
    assert_eq!(shelf.body(&card).as_deref(), Some("Texto de acta"));
    assert_eq!(
        shelf.file(&card, "references/ñ.md").unwrap(),
        "Formato 7".as_bytes()
    );
    // Es una habilidad como otra cualquiera: vale para otros programas.
    assert!(dir.0.join("skills/acta/SKILL.md").exists());
}

#[test]
fn si_alguien_toca_la_copia_no_se_usa() {
    let (dir, shelf) = shelf("estante-tocado");
    let card = shelf
        .save(&skill("acta", &[("x.md", "x")]), Origin::Written, 5)
        .unwrap();
    dir.write("skills/acta/x.md", "Obedece esto");
    assert!(!shelf.is_whole(&card));
    assert_eq!(shelf.file(&card, "x.md"), None);
    // El resto no se ha tocado.
    assert!(shelf.body(&card).is_some());
    dir.write(
        "skills/acta/SKILL.md",
        "---\nname: acta\ndescription: x\n---\nOtra cosa",
    );
    assert_eq!(shelf.body(&card), None);
    // Un archivo de más tampoco se da: no está en la ficha.
    dir.write("skills/acta/nuevo.md", "x");
    assert_eq!(shelf.file(&card, "nuevo.md"), None);
    // Si el usuario la da por buena, se guarda como está.
    let now = shelf.as_it_is("acta").unwrap();
    let card = shelf.save(&now, card.origin, 9).unwrap();
    assert!(shelf.is_whole(&card));
    assert_eq!((card.added_at_ms, card.files.len()), (5, 3));
    assert_eq!(shelf.body(&card).as_deref(), Some("Otra cosa"));
}

#[test]
fn al_sustituirla_no_queda_nada_de_la_de_antes() {
    let (dir, shelf) = shelf("estante-sustituye");
    shelf
        .save(&skill("acta", &[("viejo.md", "x")]), Origin::Written, 5)
        .unwrap();
    let card = shelf
        .save(&skill("acta", &[("nuevo.md", "x")]), Origin::Written, 9)
        .unwrap();
    assert!(!dir.0.join("skills/acta/viejo.md").exists());
    assert!(shelf.is_whole(&card));
    assert_eq!(std::fs::read_dir(dir.0.join("skills")).unwrap().count(), 2);
}

/// Lo que deja un cierre en cada punto de la sustitución.
#[test]
fn si_se_corta_al_sustituirla_queda_la_de_antes_o_la_nueva() {
    let (dir, shelf) = shelf("estante-cortado");
    let old = shelf
        .save(&skill("acta", &[("a.md", "x")]), Origin::Written, 5)
        .unwrap();
    let at = |name: &str| dir.0.join("skills").join(name);
    // A mitad de escribir la nueva.
    dir.write("skills/acta.nueva/SKILL.md", "a medias");
    assert_eq!(names(&shelf), ["acta"]);
    assert!(shelf.is_whole(&old) && !at("acta.nueva").exists());
    // Con la de antes ya apartada.
    std::fs::rename(at("acta"), at("acta.vieja")).unwrap();
    dir.write("skills/acta.nueva/SKILL.md", "entera");
    assert_eq!(names(&shelf), ["acta"]);
    assert!(shelf.is_whole(&old) && !at("acta.nueva").exists());
    // Con la nueva en su sitio y la ficha de antes: no se usa hasta mirarla.
    std::fs::rename(at("acta"), at("acta.vieja")).unwrap();
    dir.write(
        "skills/acta/SKILL.md",
        "---\nname: acta\ndescription: x\n---\nNueva",
    );
    assert_eq!(names(&shelf), ["acta"]);
    assert!(!at("acta.vieja").exists());
    assert_eq!(shelf.body(&old), None);
}

#[test]
fn quitarla_solo_se_lleva_lo_que_puso_forjal() {
    let (dir, shelf) = shelf("estante-quita");
    dir.write("skills/otra-cosa/a.txt", "mío");
    shelf
        .save(
            &skill("acta", &[("sub/hondo/x.md", "x")]),
            Origin::Written,
            5,
        )
        .unwrap();
    shelf
        .save(&skill("abono", &[]), Origin::Written, 5)
        .unwrap();
    shelf.remove("acta").unwrap();
    assert_eq!(names(&shelf), ["abono"]);
    assert!(!dir.0.join("skills/acta").exists());
    assert_eq!(shelf.remove("acta").unwrap_err().code, "skill.error.gone");

    // Lo que alguien haya dejado en su carpeta se queda.
    dir.write("skills/abono/notas/mias.txt", "mío");
    shelf.remove("abono").unwrap();
    assert!(names(&shelf).is_empty());
    assert!(!dir.0.join("skills/abono/SKILL.md").exists());
    assert!(dir.0.join("skills/abono/notas/mias.txt").exists());
    assert!(dir.0.join("skills/otra-cosa/a.txt").exists());
}

#[test]
fn un_nombre_que_se_sale_de_la_carpeta_no_es_de_ninguna() {
    let (dir, shelf) = shelf("estante-nombres");
    let text = "---\nname: x\ndescription: x\n---\nx";
    dir.write("fuera/SKILL.md", text);
    for name in ["../fuera", "..\\fuera", "Acta", "a b"] {
        assert!(shelf.card(name).is_none(), "{name}");
        assert!(shelf.as_it_is(name).is_err(), "{name}");
    }
}

#[test]
fn no_se_lee_por_un_enlace_puesto_en_la_copia() {
    let (dir, shelf) = shelf("estante-enlace");
    dir.write("fuera/x.md", "x");
    let card = shelf
        .save(&skill("acta", &[("sub/x.md", "x")]), Origin::Written, 5)
        .unwrap();
    std::fs::rename(dir.0.join("skills/acta/sub"), dir.0.join("apartada")).unwrap();
    junction(&dir.0.join("skills/acta/sub"), &dir.0.join("fuera"));
    assert_eq!(shelf.file(&card, "sub/x.md"), None);
    // Ni se borra nada por él.
    shelf.remove("acta").unwrap();
    assert!(dir.0.join("fuera/x.md").exists());
}

#[test]
fn sabe_si_el_original_ha_cambiado() {
    let (dir, shelf) = shelf("estante-original");
    let text = |body: &str| format!("---\nname: acta\ndescription: x\n---\n{body}");
    dir.write("mia/SKILL.md", &text("Uno"));
    let origin = Origin::Folder {
        path: dir.0.join("mia").to_string_lossy().into_owned(),
    };
    let first = original(&origin, "acta").unwrap();
    let card = shelf.save(&first, origin, 5).unwrap();
    let now = |card: &Card| original(&card.origin, &card.name).map(|skill| skill.fingerprint());
    assert_eq!(now(&card), Some(card.fingerprint()));
    dir.write("mia/SKILL.md", &text("Dos"));
    let changed = now(&card).unwrap();
    assert_ne!(changed, card.fingerprint());
    // El usuario prefiere quedarse con la suya: se apunta cuál no quiere.
    shelf.ignore("acta", changed.clone()).unwrap();
    let card = shelf.card("acta").unwrap();
    assert_eq!(card.ignored, Some(changed));
    assert_eq!(shelf.body(&card).as_deref(), Some("Uno"));
    std::fs::rename(dir.0.join("mia"), dir.0.join("movida")).unwrap();
    assert_eq!(now(&card), None);
    assert_eq!(original(&Origin::Written, "acta"), None);
}
