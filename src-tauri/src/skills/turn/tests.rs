use std::collections::BTreeMap;

use super::*;

fn active(name: &str, body: &str, files: &[(&str, &str)]) -> Active {
    let all: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.as_bytes().to_vec()))
        .collect();
    Active {
        name: name.to_string(),
        description: format!("Hace {name}."),
        body: body.to_string(),
        files: all.keys().cloned().collect(),
        runs: false,
        can_run: false,
        read: Box::new(move |path| all.get(path).cloned()),
    }
}

const CONTEXT: Option<u64> = Some(32_768);

fn turn(on: Vec<Active>, before: &[&str], called: &[&str], ask: bool) -> SkillTurn {
    let own = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    prepare(on, &own(before), &own(called), CONTEXT, true, ask)
        .unwrap()
        .unwrap()
}

fn run(turn: &SkillTurn, name: &str, args: Value) -> ToolOutcome {
    let tool = turn.tools.iter().find(|tool| tool.name == name).unwrap();
    (tool.run)(&args, &AtomicBool::new(false))
}

#[test]
fn sin_ninguna_encendida_no_se_anade_nada() {
    let none = prepare(Vec::new(), &["acta".to_string()], &[], CONTEXT, true, true);
    assert!(none.unwrap().is_none());
}

#[test]
fn la_lista_va_en_las_instrucciones_y_solo_se_cargan_las_encendidas() {
    let turn = turn(
        vec![active("acta", "Uno", &[]), active("abono", "Dos", &[])],
        &[],
        &[],
        false,
    );
    assert!(turn.system.starts_with(LIST));
    assert!(
        turn.system
            .ends_with("\n- acta: Hace acta.\n- abono: Hace abono.")
    );
    assert!(!turn.system.contains("Uno"));
    // Sin archivos, la herramienta de leerlos no se ofrece.
    assert_eq!(turn.tools.len(), 1);
    let parameters = &turn.tools[0].definition["function"]["parameters"];
    assert_eq!(
        parameters["properties"]["name"]["enum"],
        json!(["acta", "abono"])
    );
    assert!(turn.steps.is_empty() && turn.ask_first.is_none());

    let loaded = run(&turn, ACTIVATE, json!({ "name": "acta" }));
    // Su texto va a las instrucciones: como resultado, el modelo no lo seguía.
    assert_eq!(
        loaded.adds.unwrap(),
        format!("{LOADED}\n<skill_content name=\"acta\">\nUno\n</skill_content>")
    );
    assert_eq!((loaded.text.as_str(), loaded.end.error), (DONE, None));
    // Otra vez no trae el texto: ya lo tiene.
    let again = run(&turn, ACTIVATE, json!({ "name": "acta" }));
    assert!(again.text.starts_with("Ya la tienes cargada") && again.end.total.is_none());
    assert!(again.adds.is_none());
    let wrong = run(&turn, ACTIVATE, json!({ "name": "otra" }));
    assert_eq!(wrong.end.error, Some("unknownSkill"));
}

#[test]
fn la_cargada_viaja_con_las_instrucciones_y_sigue_en_la_lista() {
    let on = || vec![active("acta", "Uno", &[]), active("abono", "Dos", &[])];
    let one = turn(on(), &["acta", "quitada"], &[], false);
    assert!(one.system.contains("- acta: Hace acta."));
    assert!(one.system.contains("Ya has cargado esta. Sigue valiendo"));
    assert!(
        one.system
            .ends_with("<skill_content name=\"acta\">\nUno\n</skill_content>")
    );
    // No hay paso nuevo: se cargó en otra pregunta.
    assert!(one.steps.is_empty());
    let again = run(&one, ACTIVATE, json!({ "name": "acta" }));
    assert!(again.text.starts_with("Ya la tienes cargada"));
}

/// Las instrucciones de la pregunta siguiente empiezan como acabaron las de esta: el
/// motor no vuelve a leer la conversación.
#[test]
fn en_la_pregunta_siguiente_las_instrucciones_son_las_mismas() {
    let on = || {
        ["una", "dos", "tres"]
            .map(|name| active(name, &format!("Paso de {name}"), &[]))
            .into()
    };
    // En esta: una venía de antes, el usuario llama a dos y el modelo carga tres.
    let now = turn(on(), &["una"], &["dos"], false);
    let more = run(&now, ACTIVATE, json!({ "name": "tres" })).adds.unwrap();
    let after = turn(on(), &["una", "dos", "tres"], &[], false);
    assert_eq!(format!("{}\n\n{more}", now.system), after.system);
    assert_eq!(after.system.matches(LOADED).count(), 3);
}

#[test]
fn llamarla_por_su_nombre_la_carga_ya_y_vale_sin_herramientas() {
    let on = || vec![active("acta", "Uno", &[]), active("abono", "Dos", &[])];
    let called = turn(on(), &[], &["acta"], true);
    assert!(called.system.contains("Uno") && !called.system.contains("Dos"));
    assert_eq!(called.steps.len(), 1);
    let step = &called.steps[0];
    assert_eq!(
        (step.position, step.tool.as_str(), step.target.as_deref()),
        (1, CALLED, Some("acta"))
    );
    // El usuario ya ha dicho cuál: no se pregunta.
    assert!(called.ask_first.is_none());
    // Si ya estaba, no se vuelve a decir.
    assert!(turn(on(), &["acta"], &["acta"], true).steps.is_empty());

    let names = ["acta".to_string()];
    let plain = prepare(on(), &[], &names, CONTEXT, false, true)
        .unwrap()
        .unwrap();
    assert!(plain.tools.is_empty() && plain.ask_first.is_none());
    // Sin herramientas no puede cargar ninguna: la lista sobraría.
    assert!(!plain.system.contains(LIST) && plain.system.contains("Uno"));
}

#[test]
fn se_pregunta_antes_en_programar_y_con_muchas_y_solo_si_falta_alguna() {
    let many =
        |n: usize| -> Vec<Active> { (0..n).map(|n| active(&format!("h{n}"), "x", &[])).collect() };
    let asks = |on, before: &[&str], ask| turn(on, before, &[], ask).ask_first;
    let ask = asks(many(2), &["h0"], true).unwrap();
    assert_eq!(ask.options, ["h1"]);
    assert_eq!(
        (ask.tool, ask.argument, ask.none),
        (ACTIVATE, "name", "ninguna")
    );
    assert!(asks(many(2), &["h0", "h1"], true).is_none());
    assert!(asks(many(MANY), &[], false).is_none());
    assert!(asks(many(MANY + 1), &[], false).is_some());
}

/// En 8.192 tokens caben 6.144, y las habilidades pueden ocupar la mitad: 3.072.
#[test]
fn todas_juntas_ocupan_como_mucho_la_mitad() {
    let big = |name: &str, tokens: usize| active(name, &"x".repeat(tokens * 3), &[]);
    let on = || vec![big("una", 2_000), big("otra", 2_000), big("poca", 200)];
    let small = |before: &[&str], called: &[&str]| {
        let own = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        prepare(on(), &own(before), &own(called), Some(8_192), true, false)
    };
    let turn = small(&[], &[]).unwrap().unwrap();
    // Se deja sitio para la más larga de las que faltan.
    assert!((2_000..2_100).contains(&turn.spare), "{}", turn.spare);
    assert!(
        run(&turn, ACTIVATE, json!({ "name": "una" }))
            .end
            .error
            .is_none()
    );
    let second = run(&turn, ACTIVATE, json!({ "name": "otra" }));
    assert_eq!(second.end.error, Some("noRoom"));
    assert!(
        second.text.contains("no te cabe: ocupa unos 20"),
        "{}",
        second.text
    );
    assert!(
        run(&turn, ACTIVATE, json!({ "name": "poca" }))
            .end
            .error
            .is_none()
    );

    // Si la llama el usuario y no cabe, no se empieza.
    let no = small(&["una"], &["una", "otra"]).err().unwrap();
    assert_eq!(no.name, "otra");
    assert!(no.tokens > no.room);
    // La que se cargó con un modelo con más sitio: se dice y se sigue.
    let turn = small(&["una", "otra"], &[]).unwrap().unwrap();
    assert_eq!(turn.steps.len(), 1);
    assert_eq!(turn.steps[0].tool, ACTIVATE);
    assert_eq!(turn.steps[0].error.as_deref(), Some("noRoom"));
    assert_eq!(turn.steps[0].status, StepStatus::Failed);
}

/// Los pequeños que nombran sus instrucciones van ya con ella: una vuelta menos, y un
/// modelo sin herramientas no los podría leer.
#[test]
fn los_archivos_que_nombra_van_con_ella_si_caben() {
    let long = "x".repeat(40_000);
    let files = [
        ("a/formato.md", "Uno\r\nDos"),
        ("b/largo.md", long.as_str()),
        ("b/otro.md", "no se nombra"),
        ("scripts/x.py", "print(1)"),
    ];
    let body = "Lee a/formato.md y b/largo.md, y ejecuta scripts/x.py";
    let text = |context: u64, tools: bool| {
        let names = ["mia".to_string()];
        prepare(
            vec![active("mia", body, &files)],
            &[],
            &names,
            Some(context),
            tools,
            false,
        )
        .unwrap()
        .unwrap()
        .system
    };
    let shown = text(32_768, true);
    assert!(shown.contains("\n<skill_file path=\"a/formato.md\">\nUno\nDos\n</skill_file>"));
    // El que no cabe, el que no se nombra y un programa se pueden pedir.
    for file in ["b/largo.md", "b/otro.md", "scripts/x.py"] {
        assert!(shown.contains(&format!("\n- {file}")), "{file}");
        assert!(!shown.contains(&format!("path=\"{file}\"")), "{file}");
    }
    assert!(!shown.contains("\n- a/formato.md"));

    // Sin herramientas no los puede pedir: lo sabe, y así no se los inventa.
    let plain = text(32_768, false);
    assert!(plain.contains("Uno\nDos") && !plain.contains("read_skill_file"));
    assert!(plain.contains("no puedes leer: b/largo.md, b/otro.md, scripts/x.py."));

    // Con más sitio cabe más.
    let tokens = |context, tools| active("mia", body, &files).tokens(Reach::of(context, tools));
    assert!(tokens(262_144, true) < 40_000 / 3);
    let small = [("a.md", "y".repeat(2_000))];
    let small = small.each_ref().map(|(path, text)| (*path, text.as_str()));
    let tokens = |context| active("mia", "Lee a.md", &small).tokens(Reach::of(context, true));
    assert!(tokens(32_768) > tokens(8_192) + 500);
}

#[test]
fn lee_sus_archivos_solo_cargada_y_solo_los_suyos() {
    let files = [("references/tarifas.md", "Hora: 23 €\r\nMetro: 5 €")];
    let turn = turn(
        vec![
            active("jardin", "Lee las tarifas", &files),
            active("otra", "x", &[]),
        ],
        &[],
        &[],
        false,
    );
    let read = |path: &str| run(&turn, READ_FILE, json!({ "path": path, "skill": "jardin" }));
    let early = read("references/tarifas.md");
    assert_eq!(early.end.error, Some("notLoaded"));
    let text = run(&turn, ACTIVATE, json!({ "name": "jardin" }))
        .adds
        .unwrap();
    assert!(text.contains("\n- references/tarifas.md"));
    let good = read(".\\references\\tarifas.md");
    assert_eq!(
        good.text,
        "references/tarifas.md, de «jardin»:\nHora: 23 €\nMetro: 5 €"
    );
    for path in ["../otra/SKILL.md", "SKILL.md", "C:\\Windows\\win.ini", ""] {
        assert_eq!(read(path).end.error, Some("notFound"), "{path}");
    }
    // La herramienta solo admite las que tienen archivos.
    let tool = turn
        .tools
        .iter()
        .find(|tool| tool.name == READ_FILE)
        .unwrap();
    let parameters = &tool.definition["function"]["parameters"];
    assert_eq!(parameters["properties"]["skill"]["enum"], json!(["jardin"]));
}

#[test]
fn uno_cambiado_binario_o_enorme_se_dice() {
    let mut own = active("a", "x", &[("grande.md", &"ñ".repeat(20_000))]);
    own.files
        .extend(["cambiado.md".to_string(), "foto.png".to_string()]);
    let read = own.read;
    own.read = Box::new(move |path| match path {
        "cambiado.md" => None,
        "foto.png" => Some(b"\x89PNG\0\0".to_vec()),
        path => read(path),
    });
    let turn = turn(vec![own], &["a"], &[], false);
    let read = |path: &str| run(&turn, READ_FILE, json!({ "path": path, "skill": "a" }));
    assert_eq!(read("cambiado.md").end.error, Some("changed"));
    assert_eq!(read("foto.png").end.error, Some("notText"));
    let big = read("grande.md");
    assert!(big.end.cut && big.text.ends_with("solo se ve el principio)"));
    assert!(big.text.len() < 17_000);
}

#[test]
fn si_pide_ejecutar_algo_el_modelo_lo_sabe_y_queda_apuntado() {
    // En Programar puede ejecutar, pero no lo que trae la habilidad (T10, fase 1).
    for (can_run, note) in [
        (false, "ForJalAI no ejecuta programas"),
        (true, "Los del proyecto sí, con run_command"),
    ] {
        let mut asks = active("medir", "Ejecuta scripts/x.py", &[]);
        (asks.runs, asks.can_run) = (true, can_run);
        let turn = turn(vec![asks], &[], &[], false);
        let loaded = run(&turn, ACTIVATE, json!({ "name": "medir" }));
        assert!(loaded.adds.unwrap().contains(note), "{note}");
        assert!(loaded.end.cut);
    }
}
