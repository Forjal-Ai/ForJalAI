use super::*;

fn header(text: &str) -> Header {
    read(text).expect("tiene cabecera")
}

fn description(yaml: &str) -> String {
    header(&format!("---\nname: x\n{yaml}\n---\ntexto"))
        .description
        .unwrap_or_default()
}

#[test]
fn lee_una_corriente() {
    let found = header(
        "---\nname: acta-reunion\ndescription: Redacta el acta. Úsala cuando pidan un acta.\n\
         license: MIT\nmetadata:\n  author: yo\n  version: \"1.0\"\nallowed-tools: Bash(git:*) Read\n\
         compatibility: Necesita Python\n---\n\n# Acta\n\n1. Empieza.\n",
    );
    assert_eq!(found.name.as_deref(), Some("acta-reunion"));
    assert_eq!(
        found.description.as_deref(),
        Some("Redacta el acta. Úsala cuando pidan un acta.")
    );
    assert_eq!(found.compatibility.as_deref(), Some("Necesita Python"));
    assert!(found.asks_tools);
    assert_eq!(found.body, "# Acta\n\n1. Empieza.");
}

#[test]
fn vale_con_la_marca_y_los_saltos_de_windows() {
    let found = header("\u{FEFF}---\r\nname: a\r\ndescription: b\r\n---\r\nuno\r\ndos\r\n");
    assert_eq!(found.description.as_deref(), Some("b"));
    assert_eq!(found.body, "uno\ndos");
}

#[test]
fn sin_cabecera_o_sin_cerrarla_no_vale() {
    for text in [
        "",
        "# Solo texto",
        "name: a\n---\n",
        "---\nname: a\ndescription: b\n",
        " ---\nname: a\n---\n",
    ] {
        assert_eq!(read(text), None, "{text:?}");
    }
    // Una línea `---` dentro del texto no confunde.
    assert_eq!(
        header("---\nname: a\n---\nuno\n\n---\n\ndos").body,
        "uno\n\n---\n\ndos"
    );
    // Lo que falta, falta: no es un texto vacío.
    let empty = header("---\nname:\ndescription: \"\"\n---\nx");
    assert_eq!((empty.name, empty.description), (None, None));
}

#[test]
fn todas_las_formas_de_escribir_un_texto() {
    for (yaml, expected) in [
        ("description: Uno. Dos.", "Uno. Dos."),
        // Mal escrito, y muy frecuente: dos puntos sin comillas.
        (
            "description: Úsala cuando: pidan un PDF",
            "Úsala cuando: pidan un PDF",
        ),
        (
            "description: \"Con: comillas \\\"dentro\\\"\"",
            "Con: comillas \"dentro\"",
        ),
        (
            "description: 'Con ''simples'' # y almohadilla'",
            "Con 'simples' # y almohadilla",
        ),
        ("description: \"\\u00f1u\\x41\\n\\tfin\"", "ñuA\n\tfin"),
        ("description: Uno # un comentario", "Uno"),
        ("description: C# y F#", "C# y F#"),
        ("description: Uno\n  dos\n  tres", "Uno dos tres"),
        ("description:\n  Uno\n  dos", "Uno dos"),
        ("description: \"Uno\n  dos\n\n  tres\"", "Uno dos\ntres"),
        (
            "description: |\n  Uno\n    dos\n\n  tres",
            "Uno\n  dos\n\ntres",
        ),
        ("description: >\n  Uno\n  dos\n\n  tres", "Uno dos\ntres"),
        ("description: >-\n  Uno\n  dos\n", "Uno dos"),
        ("description: |2-  # comentario\n    Uno", "Uno"),
        // Unas comillas que no se cierran: el texto, tal cual.
        ("description: \"Uno", "\"Uno"),
        // Una tubería que no es un bloque.
        ("description: |uno| dos", "|uno| dos"),
    ] {
        assert_eq!(description(yaml), expected, "{yaml:?}");
    }
}

#[test]
fn lo_que_cuelga_de_otra_clave_no_se_confunde() {
    let found = header(
        "---\nmetadata:\n  name: otro\n  description: otra\n# description: comentada\n\
         - description: en una lista\nname: bueno\ndescription: buena\n---\nx",
    );
    assert_eq!(found.name.as_deref(), Some("bueno"));
    assert_eq!(found.description.as_deref(), Some("buena"));
}

/// Cualquier cosa que venga de fuera: ni falla ni se queda dando vueltas.
#[test]
fn con_texto_al_azar_no_falla() {
    let mut dice = crate::projects::diff::tests::Dice(41);
    let pieces = [
        "---\n",
        "name",
        ":",
        " ",
        "\n",
        "\"",
        "'",
        "\\",
        "|",
        ">",
        "#",
        "description",
        "ñ",
        "🍅",
        "\t",
        "u12",
        "\r\n",
        "x",
    ];
    for _ in 0..20_000 {
        let text: String = (0..30).map(|_| pieces[dice.below(pieces.len())]).collect();
        let _ = read(&format!("---\n{text}"));
    }
}

/// Las publicadas de verdad, contra un lector de YAML completo. El archivo lo hace
/// `t9/yaml-js/comparar.mjs`, fuera del repositorio.
#[test]
#[ignore = "necesita FORJAL_CABECERAS, con las habilidades publicadas"]
fn lee_lo_mismo_que_un_lector_completo() {
    let path = std::env::var("FORJAL_CABECERAS").unwrap();
    let all: Vec<[String; 3]> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut wrong = 0;
    for [file, name, description] in &all {
        let found = header(&std::fs::read_to_string(file).unwrap());
        let squash = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        if found.name.unwrap_or_default() != *name
            || squash(&found.description.unwrap_or_default()) != squash(description)
        {
            wrong += 1;
            eprintln!("{file}");
        }
    }
    eprintln!("{} cabeceras, {wrong} distintas", all.len());
    assert_eq!(wrong, 0);
}
