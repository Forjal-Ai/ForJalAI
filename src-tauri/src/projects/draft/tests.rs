use super::*;
use crate::projects::diff::tests::Dice;
use crate::projects::disk::Places;
use crate::projects::disk::tests::TempDir;
use crate::projects::open::open;
use crate::storage::ProjectKind;

fn draft(tag: &str, files: &[(&str, &str)]) -> (TempDir, Draft) {
    let dir = TempDir::new(tag);
    std::fs::create_dir_all(dir.0.join("p")).unwrap();
    for (name, text) in files {
        dir.write(&format!("p/{name}"), text);
    }
    let opened = open(&dir.0.join("p"), ProjectKind::Folder, &Places::default()).unwrap();
    (dir, Draft::new(Arc::new(opened.project)))
}

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap()
}

fn on() -> AtomicBool {
    AtomicBool::new(false)
}

fn change(draft: &Draft, path: &str, old: &str, new: &str) -> Result<Proposal, Refused> {
    draft.change(&rel(path), old, new, false, &on())
}

#[test]
fn proponer_no_toca_el_disco_y_el_modelo_lee_como_quedaria() {
    let (dir, draft) = draft("propone", &[("a.js", "uno\r\ndos\r\ntres\r\n")]);
    let proposal = change(&draft, "a.js", "dos\n", "2\n").unwrap();
    assert_eq!((proposal.position, proposal.path.as_str()), (1, "a.js"));
    assert_eq!((proposal.diff.added, proposal.diff.removed), (1, 1));
    assert_eq!(draft.text(&rel("A.JS"), &on()).unwrap(), "uno\n2\ntres\n");
    let real = std::fs::read(dir.0.join("p/a.js")).unwrap();
    assert_eq!(real, b"uno\r\ndos\r\ntres\r\n");
    // Lo que se escribiría lleva los saltos de línea del archivo.
    assert_eq!(proposal.base, Some(Digest::of(&real)));
    assert_eq!(proposal.result, Digest::of(b"uno\r\n2\r\ntres\r\n"));
}

#[test]
fn varios_cambios_de_un_archivo_son_una_sola_propuesta() {
    let (_dir, draft) = draft("varios", &[("a.js", "uno\ndos\n"), ("b.js", "x\n")]);
    change(&draft, "a.js", "uno", "1").unwrap();
    change(&draft, "b.js", "x", "y").unwrap();
    // Se apoya en el anterior: ese «1» no está en el disco.
    let last = change(&draft, "A.js", "1\ndos", "1\n2").unwrap();
    assert_eq!((last.position, last.edits.len()), (1, 2));
    assert_eq!((last.diff.added, last.diff.removed), (2, 2));
    // Si lo deja como estaba, no queda nada que enseñar.
    let undone = change(&draft, "a.js", "1\n2", "uno\ndos").unwrap();
    assert!(undone.diff.hunks.is_empty());
}

#[test]
fn un_archivo_nuevo_se_lee_se_lista_y_se_puede_corregir() {
    let (_dir, draft) = draft("nuevo", &[("a.js", "x\n")]);
    let made = draft
        .create(&rel("src/util/b.js"), "uno\r\ndos\r\n")
        .unwrap();
    assert_eq!((made.base, made.diff.added), (None, 2));
    let fixed = change(&draft, "src/util/b.js", "dos", "2").unwrap();
    assert_eq!(fixed.position, made.position);
    assert_eq!(fixed.edits.len(), 1);
    assert_eq!(fixed.edits[0].new, "uno\n2\n");
    let listed = |path: &str| {
        let mut names = Vec::new();
        draft
            .walk(&rel(path), &on(), &mut |file, _| {
                names.push(file.to_string());
                true
            })
            .map(|_| names)
    };
    assert_eq!(listed("").unwrap(), ["a.js", "src/util/b.js"]);
    // La carpeta todavía no existe en el disco.
    assert_eq!(listed("src").unwrap(), ["src/util/b.js"]);
    assert_eq!(listed("otra"), Err(Refusal::NotFound));
}

#[test]
fn no_se_crea_encima_de_nada_ni_en_un_sitio_oculto() {
    let (_dir, draft) = draft("encima", &[("a.js", "x\n"), ("src/b.js", "x\n")]);
    let create = |path: &str| draft.create(&rel(path), "x").map(|made| made.path);
    for path in ["a.js", "A.js", "src"] {
        assert_eq!(create(path), Err(Refused::Exists), "{path}");
    }
    for path in [".env", ".git/hooks/pre-commit", "node_modules/x/y.js"] {
        assert_eq!(
            create(path),
            Err(Refused::Unreadable(Refusal::Hidden)),
            "{path}"
        );
    }
    assert_eq!(
        create("a.js/b.js"),
        Err(Refused::Unreadable(Refusal::Unreadable))
    );
    assert!(create("c.js").is_ok());
    assert_eq!(create("C.js"), Err(Refused::Exists));
}

/// Lo proponía, y al aplicarlo no se podía: donde iba la carpeta estaba el archivo.
#[test]
fn donde_se_propone_una_carpeta_no_se_propone_un_archivo_ni_al_reves() {
    let (_dir, draft) = draft("choque", &[]);
    draft.create(&rel("lib/a.js"), "a").unwrap();
    assert_eq!(draft.create(&rel("lib"), "x"), Err(Refused::Clash));
    assert_eq!(draft.create(&rel("LIB"), "x"), Err(Refused::Clash));
    draft.create(&rel("notas"), "x").unwrap();
    assert_eq!(draft.create(&rel("notas/b.md"), "b"), Err(Refused::Clash));
    assert_eq!(draft.create(&rel("Notas/b.md"), "b"), Err(Refused::Clash));
    // Parecido no es lo mismo, y al lado se puede.
    draft.create(&rel("lib2"), "x").unwrap();
    draft.create(&rel("lib/b.js"), "b").unwrap();
}

#[test]
fn lo_que_no_se_puede_leer_tampoco_se_puede_cambiar() {
    let (dir, draft) = draft("oculto", &[(".env", "CLAVE=1\n")]);
    std::fs::write(dir.0.join("p/foto.png"), b"\x89PNG\0\0").unwrap();
    // Un UTF-16 al que le sobra un byte se lee, pero no saldría igual.
    std::fs::write(dir.0.join("p/raro.txt"), b"\xFF\xFEh\0o\0x").unwrap();
    let refused = |path: &str| change(&draft, path, "h", "j").unwrap_err();
    assert_eq!(refused(".env"), Refused::Unreadable(Refusal::Hidden));
    assert_eq!(refused("no.js"), Refused::Unreadable(Refusal::NotFound));
    assert_eq!(refused("foto.png"), Refused::Unreadable(Refusal::NotText));
    assert_eq!(refused("raro.txt"), Refused::Unreadable(Refusal::NotText));
}

#[test]
fn si_no_cabe_en_la_codificacion_del_archivo_se_dice() {
    let (dir, draft) = draft("codificacion", &[]);
    std::fs::write(dir.0.join("p/viejo.txt"), b"canci\xF3n\r\n").unwrap();
    assert_eq!(
        change(&draft, "viejo.txt", "canción", "canción →").unwrap_err(),
        Refused::Build(BuildProblem::Encoding)
    );
    let good = change(&draft, "viejo.txt", "canción", "año €").unwrap();
    assert_eq!(good.result, Digest::of(b"a\xF1o \x80\r\n"));
}

fn here(old: &str, new: &str) -> Found {
    Found::Here(Edit {
        old: old.to_string(),
        new: new.to_string(),
        all: false,
    })
}

/// Los errores de copia que se han visto a los modelos de verdad.
#[test]
fn encuentra_el_texto_con_los_errores_de_copia_conocidos() {
    let text = "a();\n  if (x) {\n    b( 1 );\n  }\nconst r = /^\\/x$/;\nc();\n";
    let found = |old: &str, new: &str| find(text, old, new, false);
    // Tal cual, también a mitad de línea.
    assert_eq!(found("b( 1 )", "b(2)"), here("b( 1 )", "b(2)"));
    // Con lo que pone `read_lines` delante, entero o solo su tabulador.
    let wanted = here("  if (x) {\n    b( 1 );", "  if (y) {\n    b( 1 );");
    for (one, two) in [("2", "3"), ("", "")] {
        let numbered = |first: &str| format!("{one}\t  {first}\n{two}\t    b( 1 );");
        assert_eq!(found(&numbered("if (x) {"), &numbered("if (y) {")), wanted);
    }
    // Con las barras dobles, como en JSON.
    assert_eq!(
        found("/^\\\\/x$/", "/^\\\\/x\\\\/y$/"),
        here("/^\\/x$/", "/^\\/x\\/y$/")
    );
    // Con otros espacios dentro, y sin la sangría del bloque.
    assert_eq!(
        found("    b(1);\n", "    b(2);\n"),
        here("    b( 1 );", "    b(2);")
    );
    assert_eq!(
        found("if (x) {\n  b(1);\n}", "if (y) {\n  b(1);\n\n  d();\n}"),
        here(
            "  if (x) {\n    b( 1 );\n  }",
            "  if (y) {\n    b(1);\n\n    d();\n  }"
        )
    );
    // Quitar una línea no deja una vacía.
    assert_eq!(found("b(1);", ""), here("    b( 1 );\n", ""));
}

#[test]
fn si_hay_duda_no_adivina_y_ensena_lo_que_hay() {
    let text = "a();\n  if (x) {\n    b( 1 );\n  }\na();\n";
    let found = |old: &str| find(text, old, "z", false);
    let near = |line: usize, there: &str| Found::Nowhere(Some((line, there.to_string())));
    assert_eq!(found("a();"), Found::Many(2));
    // La primera línea se reconoce y las demás no.
    assert_eq!(
        found("if (x) {\n  c();"),
        near(2, "  if (x) {\n    b( 1 );")
    );
    // La sangría no encaja de ninguna manera: en Python cambiaría el programa.
    let python = "if x:\n    abre()\n    cierra()\n";
    assert_eq!(
        find(
            python,
            "  abre( )\n      cierra()",
            "  abre()\n  c()",
            false
        ),
        near(2, "    abre()\n    cierra()")
    );
    // A una línea le falta sangría y a la otra no.
    assert_eq!(
        find(
            python,
            "  abre( )\n    cierra()",
            "  abre()\n    c()",
            false
        ),
        near(2, "    abre()\n    cierra()")
    );
    // Dos sitios que solo se distinguen por los espacios.
    assert_eq!(
        find("b( 1 );\nx();\n  b(1 );\n", "b(1);", "z", false),
        Found::Nowhere(None)
    );
    // Donde no se sabe, no se dice nada.
    for old in ["nada de esto", "a( );", "]  ", "  \n\n"] {
        assert_eq!(found(old), Found::Nowhere(None), "{old:?}");
    }
    // De un trozo largo, el principio.
    let long: String = (0..50).map(|n| format!("linea {n}\n")).collect();
    let other = long.replace("linea 49", "otra");
    let Found::Nowhere(Some((1, there))) = find(&long, &other, "z", false) else {
        panic!("no lo reconoce");
    };
    assert_eq!(there.lines().count(), MAX_SHOWN_LINES);
}

/// Con textos al azar: lo que encuentra está una vez, y lo que no se pide cambiar no
/// cambia.
#[test]
fn buscar_con_otros_espacios_solo_toca_lo_pedido() {
    let mut dice = Dice(99);
    let pieces = ["a", "b(1)", "  b( 1 )", "if x:", "    c", "\tc", "", "}"];
    let mut hits = 0;
    for _ in 0..4_000 {
        let lines: Vec<&str> = (0..12).map(|_| pieces[dice.below(pieces.len())]).collect();
        let text = lines.join("\n");
        let from = dice.below(10);
        let wanted: Vec<String> = lines[from..from + 2]
            .iter()
            .map(|line| line.replace("( 1 )", "(1)").trim_end().to_string())
            .collect();
        if let Found::Here(edit) = find(&text, &wanted.join("\n"), "NUEVO", false) {
            hits += 1;
            assert_eq!(text.matches(&edit.old).count(), 1, "{text:?}");
            let after = apply(&text, &edit).unwrap();
            let at = text.find(&edit.old).unwrap();
            assert_eq!(after[..at], text[..at]);
            assert!(after.ends_with(&text[at + edit.old.len()..]));
        }
    }
    assert!(hits > 500, "{hits}");
}

#[test]
fn cambiar_todas_las_veces_hay_que_pedirlo() {
    let (_dir, draft) = draft("todas", &[("a.js", "euros(1);\neuros(2);\nnada\n")]);
    assert_eq!(
        change(&draft, "a.js", "euros", "enEuros").unwrap_err(),
        Refused::Many(2)
    );
    let path = rel("a.js");
    let all = draft
        .change(&path, "euros", "enEuros", true, &on())
        .unwrap();
    assert_eq!(all.diff.added, 2);
    assert!(all.edits[0].all);
    // Con uno solo, pedirlos todos es lo mismo.
    let one = draft.change(&path, "nada", "algo", true, &on()).unwrap();
    assert!(!one.edits[1].all);
}

#[test]
fn una_propuesta_se_rehace_si_el_archivo_ha_cambiado_en_otro_sitio() {
    let original = |text: &str| Original {
        text: text.to_string(),
        encoding: Encoding::Utf8,
        digest: Digest::of(text.as_bytes()),
    };
    let edits = [Edit {
        old: "dos".to_string(),
        new: "2".to_string(),
        all: false,
    }];
    let built = |text: &str| build(Some(&original(text)), &edits).map(|built| built.text);
    assert_eq!(built("uno\ndos\n").unwrap(), "uno\n2\n");
    assert_eq!(built("mío\nuno\ndos\n").unwrap(), "mío\nuno\n2\n");
    assert_eq!(built("uno\n"), Err(BuildProblem::Unfit));
    assert_eq!(built("dos\ndos\n"), Err(BuildProblem::Unfit));
}

#[test]
fn un_archivo_no_pasa_de_un_mega() {
    let (_dir, draft) = draft("grande", &[]);
    let big = "x".repeat(MAX_FILE_BYTES as usize + 1);
    assert_eq!(
        draft.create(&rel("a.txt"), &big).unwrap_err(),
        Refused::Build(BuildProblem::TooBig)
    );
    assert!(draft.create(&rel("a.txt"), &big[1..]).is_ok());
}
