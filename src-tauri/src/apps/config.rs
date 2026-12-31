//! Leer la configuración de una aplicación como la publica su autor (T9, fase 2b): el
//! JSON de `mcpServers` (Cursor y muchos más), el de `servers` (VS Code), o la
//! orden escrita a mano.
//!
//! De aquí no sale una orden para ejecutarla tal cual. Sale **qué es**: un paquete que
//! se instala una vez con su versión exacta, o un programa que ya está en el equipo, y
//! sus argumentos por separado. Lo que necesita una consola se rechaza (decisión 135).

use serde_json::{Map, Value};

use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

const MAX_TEXT: usize = 64 * 1024;
const MAX_ARGS: usize = 64;
const MAX_ARG_CHARS: usize = 4_096;
const MAX_VARIABLES: usize = 32;
const MAX_VALUE_CHARS: usize = 8_192;
const MAX_NAME_CHARS: usize = 60;
/// Las pone ForJalAI o las necesita Windows para arrancar un programa.
const RESERVED: [&str; 7] = [
    "SYSTEMROOT",
    "WINDIR",
    "LOCALAPPDATA",
    "APPDATA",
    "USERPROFILE",
    "TEMP",
    "TMP",
];

/// Con estas, Node, Python y otros ejecutan además lo que se les diga ahí. La ventana que
/// confirma la orden enseña el nombre de cada variable y no su valor, que puede ser una
/// clave: no se vería qué se está dejando arrancar.
const LOADS_CODE: [&str; 31] = [
    "NODE_EXTRA_CA_CERTS",
    "NODE_TLS_REJECT_UNAUTHORIZED",
    "DOTNET_ADDITIONAL_DEPS",
    "CORECLR_ENABLE_PROFILING",
    "CORECLR_PROFILER",
    "CORECLR_PROFILER_PATH",
    "COR_ENABLE_PROFILING",
    "COR_PROFILER",
    "PERL5LIB",
    "RUBYLIB",
    "PATH",
    "PATHEXT",
    "COMSPEC",
    "BROWSER",
    "NODE_OPTIONS",
    "NODE_PATH",
    "ELECTRON_RUN_AS_NODE",
    "PYTHONPATH",
    "PYTHONHOME",
    "PYTHONSTARTUP",
    "PYTHONUSERBASE",
    "PYTHONWARNINGS",
    "PYTHONBREAKPOINT",
    "PYTHONINSPECT",
    "DOTNET_STARTUP_HOOKS",
    "JAVA_TOOL_OPTIONS",
    "JDK_JAVA_OPTIONS",
    "_JAVA_OPTIONS",
    "RUBYOPT",
    "PERL5OPT",
    "OPENSSL_CONF",
];

/// Qué es lo que hay que arrancar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum What {
    /// Un paquete de npm. `wanted`: la versión que pide, o una etiqueta; `command`: cuál
    /// de sus programas, si trae varios.
    Npm {
        package: String,
        wanted: Option<String>,
        command: Option<String>,
    },
    /// Un paquete de PyPI, con sus extras (`nombre[extra]`).
    PyPi {
        package: String,
        wanted: Option<String>,
        command: Option<String>,
    },
    /// Un programa de este equipo, por su ruta o por su nombre.
    Program(String),
    /// Un guion de este equipo para Node. Va entre los argumentos.
    Node,
}

/// Lo que pide una configuración, ya entendido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub name: String,
    pub what: What,
    pub args: Vec<String>,
    pub variables: Vec<(String, String)>,
}

/// Lo que hay en un texto pegado: cada aplicación con su nombre, o por qué no vale.
pub(crate) type Found = Vec<(String, Result<Wanted, UiText>)>;

fn refused(code: &'static str) -> UiText {
    UiText::new(code)
}

/// Entiende lo que se ha pegado: un JSON, un trozo de él, o una orden.
pub(crate) fn read(text: &str) -> Result<Found, UiText> {
    let text = text.trim_start_matches('\u{FEFF}').trim();
    if text.is_empty() {
        return Err(refused("app.config.empty"));
    }
    if text.len() > MAX_TEXT {
        return Err(refused("app.config.tooLong"));
    }
    let json = if text.starts_with(['{', '"', '/']) {
        let plain = without_comments(text);
        // En las guías se publica a veces solo el trozo que hay que añadir.
        [plain.clone(), format!("{{{plain}}}")]
            .iter()
            .filter_map(|text| serde_json::from_str::<Value>(text).ok())
            .find(Value::is_object)
    } else {
        None
    };
    let Some(json) = json else {
        // Una ruta con espacios también empieza por comillas.
        if text.starts_with(['{', '/']) {
            return Err(refused("app.config.badJson"));
        }
        let line = split(text);
        let (command, args) = line.split_first().ok_or(refused("app.config.empty"))?;
        let wanted = understand("", command, args.to_vec(), Vec::new());
        return Ok(vec![(suggested(&wanted), named(wanted))]);
    };
    let servers = servers(&json).ok_or(refused("app.config.noServers"))?;
    let found: Found = servers
        .into_iter()
        .map(|(name, server)| {
            let wanted = one(&name, &server);
            let name = if name.trim().is_empty() {
                suggested(&wanted)
            } else {
                clean_name(&name)
            };
            (name, named(wanted))
        })
        .collect();
    if found.is_empty() {
        return Err(refused("app.config.noServers"));
    }
    Ok(found)
}

/// Lo que se escribe a mano: el programa, los argumentos y las variables, cada cosa en
/// su sitio.
pub(crate) fn by_hand(
    name: &str,
    program: &str,
    args: Vec<String>,
    variables: Vec<(String, String)>,
) -> Result<Wanted, UiText> {
    let program = program.trim().trim_matches('"');
    if program.is_empty() {
        return Err(refused("app.config.noCommand"));
    }
    let wanted = understand(name, program, args, variables);
    named(wanted.map(|wanted| Wanted {
        name: clean_name(name),
        ..wanted
    }))
}

/// Un nombre que se pueda enseñar: sin caracteres raros y no muy largo.
pub(crate) fn clean_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !super::super::skills::hidden_char(*c, None, None))
        .take(MAX_NAME_CHARS)
        .collect();
    name.trim().to_string()
}

fn named(wanted: Result<Wanted, UiText>) -> Result<Wanted, UiText> {
    let suggestion = suggested(&wanted);
    wanted.map(|wanted| Wanted {
        name: if wanted.name.is_empty() {
            suggestion
        } else {
            wanted.name
        },
        ..wanted
    })
}

/// Cómo llamarla si nadie lo ha dicho: por su paquete o su programa.
fn suggested(wanted: &Result<Wanted, UiText>) -> String {
    let Ok(wanted) = wanted else {
        return String::new();
    };
    let base = match &wanted.what {
        What::Npm { package, .. } => package.rsplit('/').next().unwrap_or(package),
        What::PyPi { package, .. } => package.split('[').next().unwrap_or(package),
        // De un guion importa cómo se llama él, y no quien lo ejecuta.
        What::Program(path) if !file_name(path).to_lowercase().starts_with("python") => {
            file_name(path)
        }
        What::Program(_) | What::Node => wanted
            .args
            .iter()
            .find(|arg| !arg.starts_with('-'))
            .map_or("", |arg| file_name(arg)),
    };
    let base = base.rsplit_once('.').map_or(base, |(name, _)| name);
    clean_name(base)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// La lista de aplicaciones, esté donde esté: cada programa la llama de una forma.
fn servers(json: &Value) -> Option<Vec<(String, Value)>> {
    let object = json.as_object()?;
    if object.contains_key("command") || object.contains_key("url") {
        return Some(vec![(String::new(), json.clone())]);
    }
    for key in ["mcpServers", "servers", "context_servers", "mcp"] {
        if let Some(inner) = object.get(key) {
            // `"mcp": { "servers": { … } }`, el de los ajustes de VS Code.
            return servers(inner);
        }
    }
    let all: Vec<(String, Value)> = object
        .iter()
        .filter(|(_, server)| {
            ["command", "url", "serverUrl"]
                .iter()
                .any(|key| server.get(key).is_some())
        })
        .map(|(name, server)| (name.clone(), server.clone()))
        .collect();
    (!all.is_empty()).then_some(all)
}

/// Una de la lista.
fn one(name: &str, server: &Value) -> Result<Wanted, UiText> {
    let text = |key: &str| server.get(key).and_then(Value::as_str);
    let remote = ["url", "serverUrl"].iter().any(|key| text(key).is_some())
        || text("type").is_some_and(|kind| kind != "stdio");
    if remote {
        return Err(refused("app.config.remote"));
    }
    let command = text("command")
        .map(str::trim)
        .filter(|command| !command.is_empty())
        .ok_or(refused("app.config.noCommand"))?;
    let scalar = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        Value::Null => Some(String::new()),
        _ => None,
    };
    let args: Vec<String> = match server.get("args") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(args)) => args
            .iter()
            .map(scalar)
            .collect::<Option<_>>()
            .ok_or(refused("app.config.badArgs"))?,
        Some(_) => return Err(refused("app.config.badArgs")),
    };
    let empty = Map::new();
    let variables = match server.get("env") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(env)) => env,
        Some(_) => return Err(refused("app.config.badVariables")),
    };
    let variables = variables
        .iter()
        .map(|(name, value)| Some((name.clone(), scalar(value)?)))
        .collect::<Option<Vec<_>>>()
        .ok_or(refused("app.config.badVariables"))?;
    // Hay quien pone la orden entera en `command`.
    let (command, args) = if args.is_empty() && command.contains(' ') && !is_path(command) {
        let mut line = split(command);
        (line.remove(0), line)
    } else {
        (command.to_string(), args)
    };
    understand(&clean_name(name), &command, args, variables)
}

/// Una ruta de Windows puede llevar espacios sin ser varias palabras.
fn is_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() > 2 && bytes[1] == b':' && text.to_lowercase().ends_with(".exe")
}

/// Qué es lo que se pide arrancar.
fn understand(
    name: &str,
    command: &str,
    args: Vec<String>,
    variables: Vec<(String, String)>,
) -> Result<Wanted, UiText> {
    check(&args, &variables)?;
    let file = file_name(command).to_lowercase();
    let base = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".cmd"))
        .unwrap_or(&file);
    let first = args.first().map(String::as_str);
    let (what, args) = match base {
        // En Windows se publica así: `cmd /c npx …`. Lo de detrás no pasa por él.
        "cmd" => {
            let rest: Vec<String> = args
                .iter()
                .skip_while(|arg| arg.starts_with('/'))
                .cloned()
                .collect();
            let known = rest.first().is_some_and(|inner| {
                let inner = file_name(inner).to_lowercase();
                let inner = inner.trim_end_matches(".cmd").trim_end_matches(".exe");
                ["npx", "uvx", "npm", "pnpm", "uv"].contains(&inner)
            });
            if !known {
                return Err(refused("app.config.shell"));
            }
            return understand(name, &rest[0], rest[1..].to_vec(), variables);
        }
        "npx" | "pnpx" => npm(&args)?,
        "npm" if matches!(first, Some("exec" | "x")) => npm(&args[1..])?,
        "pnpm" | "yarn" if first == Some("dlx") => npm(&args[1..])?,
        "uvx" => pypi(&args)?,
        "uv" if args.len() > 1 && args[0] == "tool" && args[1] == "run" => pypi(&args[2..])?,
        "pipx" if first == Some("run") => pypi(&args[1..])?,
        // Instala cosas cada vez que arranca: no se sabría qué se ha confirmado.
        "npm" | "pnpm" | "yarn" | "uv" | "pipx" | "pip" => {
            return Err(refused("app.config.installs").text("command", clean_name(base)));
        }
        "docker" | "podman" => return Err(refused("app.config.docker")),
        "sh" | "bash" | "zsh" | "wsl" | "powershell" | "pwsh" | "wscript" | "cscript" | "mshta"
        | "start" => return Err(refused("app.config.shell")),
        "bun" | "bunx" | "deno" => {
            return Err(refused("app.config.runtime").text("command", clean_name(base)));
        }
        "node" => (What::Node, args),
        _ if [".cmd", ".bat", ".ps1", ".vbs", ".js", ".lnk"]
            .iter()
            .any(|end| file.ends_with(end)) =>
        {
            return Err(refused("app.config.shell"));
        }
        _ => (What::Program(command.to_string()), args),
    };
    Ok(Wanted {
        name: name.to_string(),
        what,
        args,
        variables,
    })
}

/// ¿Se pueden usar tal cual?
pub(crate) fn check(args: &[String], variables: &[(String, String)]) -> Result<(), UiText> {
    let odd = |text: &str| text.contains(['\0', '\n', '\r']);
    if args.len() > MAX_ARGS
        || args
            .iter()
            .any(|arg| odd(arg) || arg.chars().count() > MAX_ARG_CHARS)
    {
        return Err(refused("app.config.badArgs"));
    }
    if variables.len() > MAX_VARIABLES
        || variables
            .iter()
            .any(|(_, value)| value.contains('\0') || value.chars().count() > MAX_VALUE_CHARS)
    {
        return Err(refused("app.config.badVariables"));
    }
    variables.iter().try_for_each(|(name, _)| variable(name))
}

/// ¿Vale como nombre de una variable suya?
pub(crate) fn variable(name: &str) -> Result<(), UiText> {
    if !is_variable(name) {
        return Err(refused("app.config.badVariables"));
    }
    if LOADS_CODE.contains(&name.to_ascii_uppercase().as_str()) {
        return Err(refused("app.config.loadsCode").text("name", name));
    }
    Ok(())
}

fn is_variable(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && name.len() <= 100
        && !RESERVED.contains(&name.to_ascii_uppercase().as_str())
}

/// Las opciones de quien lo lanza, y lo que hay detrás.
struct Launcher<'a> {
    /// Las que no cambian qué se arranca.
    skip: &'a [&'a str],
    /// La que dice el paquete cuando el programa se llama de otra forma.
    package: &'a [&'a str],
    /// Las que llevan un dato que aquí no hace falta.
    with_value: &'a [&'a str],
}

/// El paquete, el programa y sus argumentos.
fn launched(
    args: &[String],
    launcher: &Launcher,
) -> Result<(String, Option<String>, Vec<String>), UiText> {
    let mut package: Option<String> = None;
    let mut at = 0;
    while at < args.len() {
        let arg = args[at].as_str();
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if arg.starts_with("--") => (name, Some(value.to_string())),
            _ => (arg, None),
        };
        at += 1;
        if arg == "--" || launcher.skip.contains(&name) {
            continue;
        }
        let takes = launcher.package.contains(&name);
        if takes || launcher.with_value.contains(&name) {
            let value = inline.or_else(|| {
                at += 1;
                args.get(at - 1).cloned()
            });
            // Se instala siempre de la oficial: con otra sería otro paquete.
            let page = value.as_deref().unwrap_or_default().trim_end_matches('/');
            if name == "--registry" && page != "https://registry.npmjs.org" {
                return Err(refused("app.config.option").text("option", name));
            }
            if takes {
                package = value;
            }
            continue;
        }
        if arg.starts_with('-') {
            return Err(refused("app.config.option").text("option", clean_name(arg)));
        }
        let rest = args[at..].to_vec();
        return Ok(match package {
            Some(package) => (package, Some(arg.to_string()), rest),
            None => (arg.to_string(), None, rest),
        });
    }
    match package {
        Some(package) => Ok((package, None, Vec::new())),
        None => Err(refused("app.config.noCommand")),
    }
}

fn npm(args: &[String]) -> Result<(What, Vec<String>), UiText> {
    let launcher = Launcher {
        skip: &[
            "-y",
            "--yes",
            "-q",
            "--quiet",
            "--silent",
            "--prefer-online",
            "--prefer-offline",
        ],
        package: &["-p", "--package"],
        with_value: &["--loglevel", "--registry"],
    };
    let (spec, command, rest) = launched(args, &launcher)?;
    let (package, wanted) = match spec.char_indices().skip(1).find(|(_, c)| *c == '@') {
        Some((at, _)) => (&spec[..at], Some(spec[at + 1..].to_string())),
        None => (spec.as_str(), None),
    };
    if !is_npm_name(package) {
        return Err(refused("app.config.notPackage").text("package", clean_name(&spec)));
    }
    let what = What::Npm {
        package: package.to_string(),
        wanted: exact(wanted, "latest")?,
        command,
    };
    Ok((what, rest))
}

fn pypi(args: &[String]) -> Result<(What, Vec<String>), UiText> {
    let launcher = Launcher {
        skip: &[
            "-q",
            "--quiet",
            "--refresh",
            "--isolated",
            "--no-progress",
            "--no-cache",
            "-n",
        ],
        package: &["--from", "--spec"],
        with_value: &["-p", "--python"],
    };
    let (spec, command, rest) = launched(args, &launcher)?;
    let (package, wanted) = match spec.split_once("==").or_else(|| spec.split_once('@')) {
        Some((package, version)) => (package, Some(version.to_string())),
        None => (spec.as_str(), None),
    };
    if !is_pypi_name(package) {
        return Err(refused("app.config.notPackage").text("package", clean_name(&spec)));
    }
    let what = What::PyPi {
        package: package.to_string(),
        wanted: exact(wanted, "latest")?,
        command,
    };
    Ok((what, rest))
}

/// Una versión o una etiqueta: nada que haya que interpretar.
fn exact(wanted: Option<String>, newest: &str) -> Result<Option<String>, UiText> {
    match wanted {
        None => Ok(None),
        Some(wanted) if wanted == newest => Ok(None),
        Some(wanted) if is_version(&wanted) => Ok(Some(wanted)),
        Some(wanted) => Err(refused("app.config.badVersion").text("version", clean_name(&wanted))),
    }
}

pub(crate) fn is_version(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
}

/// Un nombre de npm, con su organización o sin ella. Ni una dirección, ni una carpeta,
/// ni un repositorio de GitHub (`alguien/algo`).
fn is_npm_name(name: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['.', '_', '-'])
            && part.chars().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.' | '_')
            })
    };
    name.len() <= 214
        && match name.strip_prefix('@') {
            Some(scoped) => scoped
                .split_once('/')
                .is_some_and(|(scope, name)| part(scope) && part(name)),
            None => part(name),
        }
}

/// Un nombre de PyPI, con sus extras o sin ellos.
fn is_pypi_name(name: &str) -> bool {
    let word = |word: &str| {
        !word.is_empty()
            && word.starts_with(|c: char| c.is_ascii_alphanumeric())
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    };
    name.len() <= 128
        && match name.split_once('[') {
            Some((name, extras)) => {
                word(name)
                    && extras
                        .strip_suffix(']')
                        .is_some_and(|extras| extras.split(',').all(word))
            }
            None => word(name),
        }
}

/// ¿Está sin rellenar? Tres de cada diez configuraciones publicadas traen huecos así
/// (medido en 90 páginas, 2026-12-23).
pub(crate) fn is_blank(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    let between = |open: &str, close: char| {
        lower
            .split_once(open)
            .and_then(|(_, rest)| rest.split_once(close))
            .is_some_and(|(inside, _)| inside.chars().any(char::is_alphabetic))
    };
    lower.is_empty()
        || between("<", '>')
        || between("${", '}')
        || between("{{", '}')
        || lower
            .chars()
            .all(|c| matches!(c, 'x' | '*' | '.' | '…' | '-'))
        || [
            "your-",
            "your_",
            "yourname",
            "youruser",
            "/path/to",
            "\\path\\to",
            "path-to-",
            "/users/username",
            "\\users\\username",
            "/home/user",
            "changeme",
            "replace-",
            "replace_",
            "-here",
            "_here",
            "xxxxxx",
            "tu-clave",
            "tu_clave",
            "insert-",
            "insert_",
        ]
        .iter()
        .any(|mark| lower.contains(mark))
}

/// Parte una orden escrita en una línea, con las reglas de Windows para las comillas.
pub(crate) fn split(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut open, mut quoted, mut slashes) = (false, false, 0usize);
    for c in line.chars() {
        if c == '\\' {
            slashes += 1;
            open = true;
            continue;
        }
        if c == '"' {
            word.push_str(&"\\".repeat(slashes / 2));
            if slashes % 2 == 1 {
                word.push('"');
            } else {
                quoted = !quoted;
            }
            slashes = 0;
            open = true;
            continue;
        }
        word.push_str(&"\\".repeat(std::mem::take(&mut slashes)));
        if c.is_whitespace() && !quoted {
            if open {
                words.push(std::mem::take(&mut word));
                open = false;
            }
            continue;
        }
        word.push(c);
        open = true;
    }
    word.push_str(&"\\".repeat(slashes));
    if open {
        words.push(word);
    }
    words
}

/// El JSON sin comentarios ni comas de más: en las guías de VS Code los lleva.
fn without_comments(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut inside, mut escaped) = (false, false);
    while let Some(c) = chars.next() {
        if inside {
            plain.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => inside = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                inside = true;
                plain.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            (']' | '}', _) => {
                let end = plain.trim_end().len();
                if plain[..end].ends_with(',') {
                    plain.truncate(end - 1);
                }
                plain.push(c);
            }
            _ => plain.push(c),
        }
    }
    let end = plain.trim_end().trim_end_matches(',').len();
    plain.truncate(end);
    plain
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("app.config.empty", &[]),
    UiCode::new("app.config.tooLong", &[]),
    UiCode::new("app.config.badJson", &[]),
    UiCode::new("app.config.noServers", &[]),
    UiCode::new("app.config.remote", &[]),
    UiCode::new("app.config.noCommand", &[]),
    UiCode::new("app.config.badArgs", &[]),
    UiCode::new("app.config.badVariables", &[]),
    UiCode::new("app.config.loadsCode", &[("name", ParamKind::Text)]),
    UiCode::new("app.config.shell", &[]),
    UiCode::new("app.config.docker", &[]),
    UiCode::new("app.config.installs", &[("command", ParamKind::Text)]),
    UiCode::new("app.config.runtime", &[("command", ParamKind::Text)]),
    UiCode::new("app.config.option", &[("option", ParamKind::Text)]),
    UiCode::new("app.config.notPackage", &[("package", ParamKind::Text)]),
    UiCode::new("app.config.badVersion", &[("version", ParamKind::Text)]),
];

#[cfg(test)]
mod tests;
