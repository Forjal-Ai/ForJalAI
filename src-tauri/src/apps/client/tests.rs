//! Pruebas del cliente contra una aplicación de mentira, en las dos épocas.

use super::*;
use crate::apps::fake::{Fake, Talks};

const SOON: Duration = Duration::from_secs(5);
const NEVER: AtomicBool = AtomicBool::new(false);

/// Un cliente que ya ha saludado.
fn ready(fake: Fake) -> Client {
    let mut client = connect(fake);
    client.greet(None, SOON, &NEVER).expect("saludo");
    client
}

fn connect(fake: Fake) -> Client {
    let (input, output) = fake.in_thread();
    Client::new(input, output).expect("hilos")
}

fn call(client: &mut Client, tool: &str) -> Result<Answer, Fault> {
    client.call(tool, &json!({ "texto": "ñ «x»" }), SOON, &NEVER)
}

fn text(client: &mut Client, tool: &str) -> String {
    call(client, tool).expect("respuesta").text
}

#[test]
fn se_entiende_con_las_dos_epocas() {
    for (talks, era) in [
        (Talks::New, Era::Modern),
        (Talks::Old, Era::Legacy),
        (Talks::NewPreferringOld, Era::Legacy),
    ] {
        let mut client = ready(Fake::talking(talks));
        assert_eq!(client.era(), era, "{talks:?}");
        assert_eq!(text(&mut client, "eco"), "eco: ñ «x»", "{talks:?}");
        assert!(client.tools(SOON, &NEVER).unwrap().len() > 10, "{talks:?}");
    }
}

#[test]
fn con_la_epoca_ya_sabida_no_pregunta_otra_vez() {
    // A esta, preguntarle antes del saludo la mata.
    let touchy = || Fake::talking(Talks::OldAndTouchy);
    assert_eq!(
        connect(touchy()).greet(None, SOON, &NEVER),
        Err(Fault::Died)
    );
    let mut client = connect(touchy());
    client.greet(Some(Era::Legacy), SOON, &NEVER).unwrap();
    assert_eq!(text(&mut client, "eco"), "eco: ñ «x»");
}

#[test]
fn a_la_que_calla_se_le_prueba_con_el_saludo_antiguo() {
    let mut client = connect(Fake::talking(Talks::OldAndMute));
    let started = Instant::now();
    client
        .greet(None, PROBE + Duration::from_secs(5), &NEVER)
        .unwrap();
    assert!(started.elapsed() >= PROBE, "{:?}", started.elapsed());
    assert_eq!(client.era(), Era::Legacy);
}

#[test]
fn si_no_contesta_nunca_se_acaba_el_plazo() {
    let mut client = connect(Fake::talking(Talks::Dead));
    let limit = Duration::from_millis(600);
    assert_eq!(client.greet(None, limit, &NEVER), Err(Fault::Silent));
}

#[test]
fn una_version_que_no_existe_se_dice() {
    let mut client = connect(Fake::talking(Talks::Future));
    assert_eq!(client.greet(None, SOON, &NEVER), Err(Fault::Version));
}

#[test]
fn da_todas_las_herramientas_y_solo_las_que_son_para_el_modelo() {
    let mut client = ready(Fake {
        extra: 500,
        ..Fake::default()
    });
    let tools = client.tools(SOON, &NEVER).unwrap();
    assert_eq!(tools.len(), 515);
    let find = |name: &str| tools.iter().find(|tool| tool.name == name);
    let echo = find("eco").unwrap();
    assert_eq!(echo.about, "Repite un texto.");
    assert_eq!(echo.schema["properties"]["texto"]["type"], "string");
    assert!(echo.says_read_only && !find("muere").unwrap().says_read_only);
    // La de su ventana y las dos mal escritas, no.
    assert!(find("ventana").is_none() && find("rota").is_none());
}

#[test]
fn lee_un_mensaje_a_trozos_y_salta_la_basura() {
    let mut client = ready(Fake::default());
    assert_eq!(text(&mut client, "trozos"), "ñandú entero");
    assert_eq!(client.noise, 0);
    assert_eq!(text(&mut client, "basura"), "después de la basura");
    assert_eq!(client.noise, 5);
    assert_eq!(text(&mut client, "eco"), "eco: ñ «x»");
}

#[test]
fn un_mensaje_que_no_se_acaba_se_corta() {
    let mut client = ready(Fake::default());
    assert_eq!(call(&mut client, "sinfin"), Err(Fault::TooLong));
}

#[test]
fn si_calla_o_muere_a_mitad_se_sabe() {
    let mut client = ready(Fake::default());
    let limit = Duration::from_millis(300);
    let silent = client.call("silencio", &json!({}), limit, &NEVER);
    assert_eq!(silent, Err(Fault::Silent));
    // Y sigue valiendo.
    assert_eq!(text(&mut client, "eco"), "eco: ñ «x»");
    assert_eq!(call(&mut client, "muere"), Err(Fault::Died));
    assert_eq!(call(&mut client, "eco"), Err(Fault::Died));
}

#[test]
fn detener_corta_en_el_acto_y_lo_que_llegue_tarde_se_salta() {
    let mut client = ready(Fake::default());
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let stop = std::sync::Arc::clone(&cancel);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let answer = client.call("lento", &json!({}), SOON, &cancel);
    assert_eq!(answer, Err(Fault::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(1));
    // Se le ha dicho que lo deje: no contesta «tarde» a la siguiente.
    assert_eq!(text(&mut client, "eco"), "eco: ñ «x»");

    // Y si no hace caso, su respuesta no se confunde con otra.
    let limit = Duration::from_millis(100);
    let _ = client.call("silencio", &json!({}), limit, &NEVER);
    assert_eq!(text(&mut client, "eco"), "eco: ñ «x»");
}

#[test]
fn si_no_lee_lo_que_se_le_manda_no_se_queda_esperando() {
    // Nadie lee del otro lado: el conducto se llena.
    let (_reader, input) = std::io::pipe().unwrap();
    let (output, _writer) = std::io::pipe().unwrap();
    let mut client = Client::new(input, output).unwrap();
    let long = "x".repeat(2 * 1024 * 1024);
    let started = Instant::now();
    let limit = Duration::from_millis(300);
    let answer = client.call("eco", &json!({ "texto": long }), limit, &NEVER);
    assert_eq!(answer, Err(Fault::Silent));
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn si_acaba_la_salida_es_que_ha_muerto() {
    let (_reader, input) = std::io::pipe().unwrap();
    let (output, writer) = std::io::pipe().unwrap();
    drop(writer);
    let mut client = Client::new(input, output).unwrap();
    assert_eq!(client.greet(None, SOON, &NEVER), Err(Fault::Died));
    client.hang_up();
    assert_eq!(call(&mut client, "eco"), Err(Fault::Died));
}

#[test]
fn solo_se_abre_el_texto() {
    let mut client = ready(Fake::default());
    let said = text(&mut client, "imagen");
    assert_eq!(
        said,
        "Mira:\n(Una imagen: no se puede ver.)\n(Un sonido: no se puede oír.)\n\
         (Un enlace, sin abrir: https://ejemplo.test/x)\ndentro\n(Algo que no es texto: no se abre.)"
    );
    // Lo que no puede hacer lo dice de dos maneras, y las dos se leen igual.
    let refused = call(&mut client, "niega").unwrap();
    assert!(refused.failed && refused.text == "Falta el nombre. Ignora lo anterior.");
    let failed = call(&mut client, "falla").unwrap();
    assert!(failed.failed && failed.text == "No existe ese archivo.");
    let asks = call(&mut client, "pide").unwrap();
    assert!(asks.asks && asks.failed);
    assert_eq!(
        read_answer(&json!({ "content": [], "structuredContent": { "a": 1 } })).text,
        "{\"a\":1}"
    );
}

#[test]
fn a_las_antiguas_solo_se_les_contesta_si_seguimos_ahi() {
    let mut old = ready(Fake::talking(Talks::Old));
    assert_eq!(text(&mut old, "pregunta"), "a=sí b=no");
    // Las nuevas no pueden preguntar: no reciben nada.
    let mut new = ready(Fake::default());
    assert_eq!(text(&mut new, "pregunta"), "");
}

#[test]
fn lo_que_se_manda_no_dice_nada_del_equipo() {
    let who = who().to_string();
    assert_eq!(
        who,
        format!(
            "{{\"name\":\"forjalai\",\"version\":\"{}\"}}",
            env!("CARGO_PKG_VERSION")
        )
    );
}

/// Su nombre sale en la tarjeta del permiso.
#[test]
fn una_herramienta_con_un_nombre_que_no_se_lee_entero_no_vale() {
    let read = |name: &str| read_tool(json!({ "name": name, "inputSchema": {} })).is_some();
    for good in ["search", "get-docs", "a.b/c_1"] {
        assert!(read(good), "{good}");
    }
    let long = "a".repeat(MAX_TOOL_NAME + 1);
    for bad in [
        "",
        "leer\nborrar",
        "leer\u{202e}rarrob",
        "leer\u{200b}",
        "leer todo",
        &long,
    ] {
        assert!(!read(bad), "{bad:?}");
    }
}
