use super::*;

fn only(text: &str) -> Result<Wanted, UiText> {
    let mut found = read(text)?;
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0).1
}

fn code(result: Result<Wanted, UiText>) -> &'static str {
    result.expect_err("se tenía que rechazar").code
}

fn npm_of(package: &str, wanted: Option<&str>, command: Option<&str>) -> What {
    What::Npm {
        package: package.to_string(),
        wanted: wanted.map(str::to_string),
        command: command.map(str::to_string),
    }
}

fn pypi_of(package: &str, wanted: Option<&str>, command: Option<&str>) -> What {
    What::PyPi {
        package: package.to_string(),
        wanted: wanted.map(str::to_string),
        command: command.map(str::to_string),
    }
}

#[test]
fn lee_la_de_mcp_servers() {
    let found = read(
        r#"{
          "mcpServers": {
            "filesystem": {
              "command": "npx",
              "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:\\Users\\ana\\Desktop"]
            },
            "github": {
              "command": "npx",
              "args": ["-y", "@acme/github-mcp@1.2.3"],
              "env": { "GITHUB_TOKEN": "<YOUR_TOKEN>", "PORT": 80, "DEBUG": true }
            },
            "lejos": { "url": "https://ejemplo.test/mcp" }
          }
        }"#,
    )
    .unwrap();
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["filesystem", "github", "lejos"]);
    let files = found[0].1.as_ref().unwrap();
    let package = "@modelcontextprotocol/server-filesystem";
    assert_eq!(files.what, npm_of(package, None, None));
    assert_eq!(files.args, [r"C:\Users\ana\Desktop"]);
    let github = found[1].1.as_ref().unwrap();
    assert_eq!(github.what, npm_of("@acme/github-mcp", Some("1.2.3"), None));
    let value = |name: &str| {
        let found = github.variables.iter().find(|(one, _)| one == name);
        found.map(|(_, value)| value.as_str())
    };
    assert_eq!(value("PORT"), Some("80"));
    assert!(is_blank(value("GITHUB_TOKEN").unwrap()));
    assert_eq!(found[2].1.as_ref().unwrap_err().code, "app.config.remote");
}

#[test]
fn lee_la_de_vs_code_con_comentarios_y_comas_de_mas() {
    let wanted = only(
        r#"{
          // Lo que se guarda en .vscode/mcp.json
          "inputs": [{ "type": "promptString", "id": "clave", "password": true }],
          "servers": {
            "buscador": {
              "type": "stdio",
              "command": "uvx", /* con uv */
              "args": ["--from", "un-paquete[extra]==2.0", "un-programa", "--dir", "https://x//y",],
              "env": { "API_KEY": "${input:clave}", },
            },
          },
        }"#,
    )
    .unwrap();
    assert_eq!(wanted.name, "buscador");
    let what = pypi_of("un-paquete[extra]", Some("2.0"), Some("un-programa"));
    assert_eq!(wanted.what, what);
    assert_eq!(wanted.args, ["--dir", "https://x//y"]);
    assert!(is_blank(&wanted.variables[0].1));
    // En sus ajustes va un nivel más adentro.
    let nested = r#"{ "mcp": { "servers": { "a": { "command": "uvx", "args": ["b"] } } } }"#;
    assert_eq!(only(nested).unwrap().what, pypi_of("b", None, None));
}

#[test]
fn lee_un_trozo_y_una_orden_suelta() {
    for text in [
        r#""docs": { "command": "npx", "args": ["-y", "@upstash/context7-mcp@latest"] }"#,
        r#"{ "docs": { "command": "npx", "args": ["-y", "@upstash/context7-mcp@latest"] } }"#,
        r#""docs": { "command": "npx -y @upstash/context7-mcp" },"#,
        r#"{ "docs": { "command": "cmd", "args": ["/c", "npx", "-y", "@upstash/context7-mcp"] } }"#,
    ] {
        let wanted = only(text).unwrap();
        assert_eq!(wanted.name, "docs", "{text}");
        assert_eq!(wanted.what, npm_of("@upstash/context7-mcp", None, None));
    }
    for (text, name) in [
        ("npx -y @upstash/context7-mcp --x 1", "context7-mcp"),
        (
            r#"{ "command": "npx", "args": ["@upstash/context7-mcp", "--x", "1"] }"#,
            "context7-mcp",
        ),
        (
            "  cmd /c npx.cmd -y @upstash/context7-mcp --x 1  ",
            "context7-mcp",
        ),
        ("pnpm dlx @upstash/context7-mcp --x 1", "context7-mcp"),
    ] {
        let wanted = only(text).unwrap();
        assert_eq!(
            (wanted.name.as_str(), wanted.args.len()),
            (name, 2),
            "{text}"
        );
    }
}

#[test]
fn entiende_las_opciones_de_npx_y_de_uvx() {
    let what = |line: &str| only(line).map(|wanted| (wanted.what, wanted.args.join(" ")));
    let done = |what: What, args: &str| Ok((what, args.to_string()));
    assert_eq!(
        what("npx --yes --package=@a/b@1.0.0 programa -y"),
        done(npm_of("@a/b", Some("1.0.0"), Some("programa")), "-y")
    );
    assert_eq!(what("npx -p a b"), done(npm_of("a", None, Some("b")), ""));
    assert_eq!(
        what("npx -y a@next"),
        done(npm_of("a", Some("next"), None), "")
    );
    assert_eq!(
        what("uvx a@1.2 -v"),
        done(pypi_of("a", Some("1.2"), None), "-v")
    );
    assert_eq!(
        what("uv tool run --python 3.12 --from a b c"),
        done(pypi_of("a", None, Some("b")), "c")
    );
    assert_eq!(what("pipx run a"), done(pypi_of("a", None, None), ""));
    for (line, reason) in [
        ("npx -c \"echo a\"", "app.config.option"),
        ("npx --raro a", "app.config.option"),
        ("npx", "app.config.noCommand"),
        ("npx -y", "app.config.noCommand"),
        ("npx github:alguien/algo", "app.config.notPackage"),
        ("npx alguien/algo", "app.config.notPackage"),
        ("npx https://x.test/a.tgz", "app.config.notPackage"),
        ("npx ../../a", "app.config.notPackage"),
        ("npx a@^1.0", "app.config.badVersion"),
        ("npx a@file:../b", "app.config.badVersion"),
        ("uvx --from git+https://x.test/a b", "app.config.notPackage"),
        ("uvx --with otro a", "app.config.option"),
    ] {
        assert_eq!(code(only(line)), reason, "{line}");
    }
}

#[test]
fn lo_que_pasa_por_una_consola_o_por_docker_se_rechaza() {
    for (line, reason) in [
        ("cmd /c dir", "app.config.shell"),
        ("cmd /c \"npx -y a & del b\"", "app.config.shell"),
        ("bash -c \"npx a\"", "app.config.shell"),
        ("powershell -Command x", "app.config.shell"),
        (r"C:\cosas\arranca.bat", "app.config.shell"),
        (r"C:\cosas\arranca.CMD --x", "app.config.shell"),
        ("wsl node a.js", "app.config.shell"),
        ("docker run -i algo", "app.config.docker"),
        ("uv run server.py", "app.config.installs"),
        ("uv --directory C:/x run server.py", "app.config.installs"),
        ("npm start", "app.config.installs"),
        ("bunx algo", "app.config.runtime"),
        ("deno run a.ts", "app.config.runtime"),
    ] {
        assert_eq!(code(only(line)), reason, "{line}");
    }
}

#[test]
fn un_programa_o_un_guion_del_equipo_van_con_sus_argumentos() {
    let wanted = only(r#""C:\Mis programas\uno.exe" --dir "C:\a b\" "di \"hola\"" x&y"#);
    let wanted = wanted.unwrap();
    assert_eq!(
        wanted.what,
        What::Program(r"C:\Mis programas\uno.exe".to_string())
    );
    assert_eq!(wanted.args[1], r#"C:\a b" di"#);
    let wanted = only(r"C:\uno.exe --a=1 x&y ñ").unwrap();
    assert_eq!(
        (wanted.name.as_str(), wanted.args.join("|")),
        ("uno", "--a=1|x&y|ñ".to_string())
    );
    let wanted = only(r"node C:\cosas\servidor.js --x").unwrap();
    assert_eq!(
        (wanted.name.as_str(), wanted.what),
        ("servidor", What::Node)
    );
    assert_eq!(wanted.args, [r"C:\cosas\servidor.js", "--x"]);
    let python = r"C:\web\.venv\Scripts\python.exe";
    let wanted = only(&format!(r"{python} C:\web\notas.py")).unwrap();
    assert_eq!(
        (wanted.name.as_str(), wanted.what),
        ("notas", What::Program(python.into()))
    );
    let json = r#"{ "command": "C:\\Mis programas\\uno.exe" }"#;
    assert_eq!(
        only(json).unwrap().what,
        What::Program(r"C:\Mis programas\uno.exe".to_string())
    );
}

#[test]
fn a_mano_cada_cosa_en_su_sitio() {
    let variables = vec![("CLAVE".to_string(), "x".to_string())];
    let wanted = by_hand(
        " Mis\u{200B} notas ",
        "npx",
        vec!["-y".into(), "a".into()],
        variables,
    );
    let wanted = wanted.unwrap();
    assert_eq!(
        (wanted.name.as_str(), &wanted.what),
        ("Mis notas", &npm_of("a", None, None))
    );
    let bad = |name: &str| {
        let variables = vec![(name.to_string(), "x".to_string())];
        code(by_hand("a", "a.exe", Vec::new(), variables))
    };
    // Con otro `LOCALAPPDATA` no arrancaría dentro del contenedor.
    for name in ["1A", "A B", "A=B", "", "LocalAppData", "ñ"] {
        assert_eq!(bad(name), "app.config.badVariables", "{name}");
    }
    // Estas harían que se ejecutara algo que la ventana de Windows no enseña.
    for name in ["NODE_OPTIONS", "PythonPath", "path", "DOTNET_STARTUP_HOOKS"] {
        assert_eq!(bad(name), "app.config.loadsCode", "{name}");
    }
    let lines = by_hand("a", "a.exe", vec!["x\ny".into()], Vec::new());
    assert_eq!(code(lines), "app.config.badArgs");
    assert_eq!(
        code(by_hand("a", "  ", Vec::new(), Vec::new())),
        "app.config.noCommand"
    );
}

#[test]
fn solo_se_instala_de_la_pagina_oficial() {
    let read = |line: &str| read(line).unwrap().remove(0).1;
    let official = [
        "npx --registry https://registry.npmjs.org a",
        "npx -y --registry=https://registry.npmjs.org/ a",
    ];
    for line in official {
        assert_eq!(read(line).unwrap().what, npm_of("a", None, None), "{line}");
    }
    for line in [
        "npx --registry https://otra.example a",
        "npx --registry=http://registry.npmjs.org a",
        "npx --registry",
        "uvx --index-url https://otra.example a",
    ] {
        assert_eq!(code(read(line)), "app.config.option", "{line}");
    }
    // Detrás del paquete ya es cosa de la aplicación.
    let own = read("npx a --registry https://otra.example").unwrap();
    assert_eq!(own.args, ["--registry", "https://otra.example"]);
}

#[test]
fn dice_por_que_no_se_entiende() {
    let refused = |text: &str| read(text).unwrap_err().code;
    assert_eq!(refused("  "), "app.config.empty");
    assert_eq!(refused("{ \"mcpServers\": "), "app.config.badJson");
    assert_eq!(refused("{ \"mcpServers\": {} }"), "app.config.noServers");
    assert_eq!(refused("{ \"otra\": 1 }"), "app.config.noServers");
    assert_eq!(refused(&"x".repeat(MAX_TEXT + 1)), "app.config.tooLong");
    for (json, reason) in [
        (r#"{ "command": "" }"#, "app.config.noCommand"),
        (r#"{ "a": { "command": 1 } }"#, "app.config.noCommand"),
        (r#"{ "command": "a", "args": "b" }"#, "app.config.badArgs"),
        (
            r#"{ "command": "a", "args": [["b"]] }"#,
            "app.config.badArgs",
        ),
        (
            r#"{ "command": "a", "env": [] }"#,
            "app.config.badVariables",
        ),
        (r#"{ "command": "a", "type": "sse" }"#, "app.config.remote"),
    ] {
        assert_eq!(code(only(json)), reason, "{json}");
    }
}

#[test]
fn reconoce_los_huecos_sin_rellenar() {
    for blank in [
        "",
        "<TOKEN>",
        "YOUR_API_KEY",
        "your-key-here",
        "${API_KEY}",
        "--key=${input:x}",
        "/path/to/folder",
        r"C:\path\to\folder",
        "/Users/username/Desktop",
        r"C:\Users\username\Desktop",
        "xxxxxxxx",
        "...",
        "sk-xxxxxxxxxxxx",
        "--dir=<carpeta>",
    ] {
        assert!(is_blank(blank), "{blank}");
    }
    for filled in [
        "--stdio",
        r"C:\Users\ana\Documentos",
        "a<b",
        "3 > 2",
        "ntn_9a8b7c",
        "1",
        "https://ejemplo.test",
        "max",
    ] {
        assert!(!is_blank(filled), "{filled}");
    }
}
