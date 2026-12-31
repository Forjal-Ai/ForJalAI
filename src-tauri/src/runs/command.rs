//! La orden que escribe el modelo, leída sin consola (T10, fases 1 y 2).
//!
//! Los modelos escriben órdenes como en una terminal, y casi siempre las mismas: `node`,
//! `python`, las de `package.json` y las de los paquetes instalados. Aquí se entienden esas y
//! nada más. Ninguna pasa por `cmd.exe`: se parte en palabras y se arranca el programa con sus
//! datos por separado (decisión 135). Lo que no se puede hacer se explica, para que no lo
//! intente otra vez igual.

use serde_json::Value;

use crate::apps::ready::Runtime;
use crate::projects::names::RelPath;

/// Órdenes seguidas (`a && b`), contando las que salen de `package.json`.
const MAX_ORDERS: usize = 8;
/// Un guion que llama a otro, y ese a otro…
const MAX_DEPTH: usize = 4;
/// Un programa escrito dentro de la propia orden. Windows no deja que una orden pase de
/// 32.767 letras.
const MAX_INLINE: usize = 24_000;
/// Paquetes que se pueden pedir de una vez.
const MAX_PACKAGES: usize = 40;

/// Algo que hay que hacer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Task {
    Run(Order),
    Install(Install),
}

/// Un programa que hay que arrancar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Order {
    pub runtime: Runtime,
    /// El programa de un paquete instalado, desde la carpeta del proyecto. Va delante de los
    /// datos.
    pub entry: Option<RelPath>,
    pub args: Vec<String>,
    /// Desde qué carpeta del proyecto.
    pub folder: RelPath,
    /// `NOMBRE=valor` delante de la orden.
    pub variables: Vec<(String, String)>,
    /// Unas pruebas o una compilación: se le da más tiempo.
    pub slow: bool,
}

/// Unos paquetes que hay que instalar, quitar o poner como dice `package.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Install {
    /// La carpeta de su `package.json`.
    pub folder: RelPath,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum What {
    /// Los que ya pide `package.json`.
    Declared,
    /// `nombre` o `nombre@versión`, del registro de npm.
    Add {
        packages: Vec<String>,
        dev: bool,
    },
    Remove {
        packages: Vec<String>,
    },
}

/// Lo que hace falta mirar del proyecto para entender una orden.
pub(crate) struct Around<'a> {
    /// El texto de un archivo, como lo ve el modelo; `None` si no está. Vacío, si está y no
    /// se puede leer.
    pub text: &'a dyn Fn(&RelPath) -> Option<String>,
    /// El programa de un paquete instalado que se llama así, visto desde una carpeta.
    pub program: &'a dyn Fn(&RelPath, &str) -> Option<RelPath>,
}

/// Por qué no se ejecuta: el código, para el usuario, y la explicación, para el modelo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused {
    pub code: &'static str,
    pub text: String,
}

fn refused<T>(code: &'static str, text: impl Into<String>) -> Result<T, Refused> {
    Err(Refused {
        code,
        text: text.into(),
    })
}

/// Entiende una orden entera. Devuelve lo que hay que hacer, por orden: si algo falla, lo
/// siguiente no se hace.
pub(crate) fn read(command: &str, around: &Around<'_>) -> Result<Vec<Task>, Refused> {
    let mut reader = Reader {
        around,
        folder: RelPath::default(),
        tasks: Vec::new(),
    };
    reader.line(command, &[], 0)?;
    if reader.tasks.is_empty() {
        return refused("badArguments", "esa orden no ejecuta nada.");
    }
    Ok(reader.tasks)
}

/// Un trozo de la orden: una palabra, o algo de la consola.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    /// `&&`, `;` o un salto de línea: detrás viene otra orden.
    Next,
    Pipe,
    /// Lo que va en las líneas de debajo (`<<'FIN' … FIN`).
    Inline(String),
    /// Lo demás: mandar la salida a un archivo, dejarlo detrás, sustituir…
    Shell(&'static str),
}

/// Parte la orden como lo haría una consola, sin hacer nada más de lo que hace ella.
fn split(line: &str) -> Result<Vec<Token>, Refused> {
    let mut tokens = Vec::new();
    let mut word: Option<String> = None;
    // Con qué palabra acaba lo que viene en las líneas de debajo.
    let mut until: Option<String> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n'
            && let Some(end) = until.take()
        {
            tokens.extend(word.take().map(Token::Word));
            tokens.push(Token::Inline(inline(&mut chars, &end)));
            tokens.push(Token::Next);
            continue;
        }
        let shell = match c {
            '"' | '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next() {
                        None => {
                            return refused("badArguments", "faltan unas comillas por cerrar.");
                        }
                        Some(end) if end == c => break,
                        Some('\\') if c == '"' && matches!(chars.peek(), Some('"' | '\\')) => {
                            word.extend(chars.next());
                        }
                        Some(inside) => word.push(inside),
                    }
                }
                continue;
            }
            ' ' | '\t' | '\r' => None,
            '\n' | ';' => Some(Token::Next),
            '&' if chars.next_if_eq(&'&').is_some() => Some(Token::Next),
            '&' => Some(Token::Shell("&")),
            '|' if chars.next_if_eq(&'|').is_some() => Some(Token::Shell("||")),
            '|' => Some(Token::Pipe),
            '<' if chars.next_if_eq(&'<').is_some() => {
                chars.next_if_eq(&'-');
                while chars.next_if(|c| matches!(c, ' ' | '\t')).is_some() {}
                let mut end = String::new();
                while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || "_'\"".contains(*c)) {
                    end.extend((c == '_' || c.is_alphanumeric()).then_some(c));
                }
                if end.is_empty() {
                    return Ok(vec![Token::Shell("<<")]);
                }
                until = Some(end);
                None
            }
            '<' => Some(Token::Shell("<")),
            '`' => Some(Token::Shell("`")),
            '$' if chars.peek() == Some(&'(') => Some(Token::Shell("$(")),
            '>' => {
                // `2>&1` solo junta los errores con lo demás, y aquí se leen los dos.
                let errors = word.as_deref() == Some("2");
                let rest: String = chars.clone().take(2).collect();
                if errors && rest == "&1" {
                    chars.nth(1);
                    word = None;
                    continue;
                }
                Some(Token::Shell(">"))
            }
            other => {
                word.get_or_insert_default().push(other);
                continue;
            }
        };
        tokens.extend(word.take().map(Token::Word));
        tokens.extend(shell);
    }
    tokens.extend(word.map(Token::Word));
    Ok(tokens)
}

/// Las líneas de debajo de la orden hasta la que solo dice `end`, o hasta el final si se le
/// olvida. No se sustituye nada de lo que lleven.
fn inline(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, end: &str) -> String {
    let mut text = String::new();
    while chars.peek().is_some() {
        let line: String = chars.by_ref().take_while(|c| *c != '\n').collect();
        if line.trim() == end {
            break;
        }
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// Una orden de la línea, partida en palabras.
#[derive(Default)]
struct Written {
    words: Vec<String>,
    inline: Option<String>,
}

struct Reader<'a> {
    around: &'a Around<'a>,
    folder: RelPath,
    tasks: Vec<Task>,
}

impl Reader<'_> {
    /// Una línea entera, con lo que se le añade al final si sale de `package.json`.
    fn line(&mut self, line: &str, more: &[String], depth: usize) -> Result<(), Refused> {
        let no_shell = |what: &str| {
            refused(
                "shell",
                format!(
                    "aquí no hay consola: «{what}» no vale. Pide solo el programa y sus datos; lo \
                     que escriba te lo devuelvo. Para escribir un archivo, propose_file."
                ),
            )
        };
        let mut orders = vec![Written::default()];
        // Detrás de `| head -20`: solo acorta lo que se lee, y eso ya se hace.
        let mut trimming = false;
        let mut tokens = split(line)?.into_iter();
        while let Some(token) = tokens.next() {
            match token {
                Token::Next => {
                    orders.push(Written::default());
                    trimming = false;
                }
                Token::Word(_) if trimming => {}
                Token::Word(word) => {
                    if let Some(order) = orders.last_mut() {
                        order.words.push(word);
                    }
                }
                Token::Inline(text) => {
                    if let Some(order) = orders.last_mut() {
                        order.inline = Some(text);
                    }
                }
                Token::Pipe => match tokens.next() {
                    Some(Token::Word(filter)) if FILTERS.contains(&name_of(&filter).as_str()) => {
                        trimming = true;
                    }
                    _ => return no_shell("|"),
                },
                Token::Shell(what) => return no_shell(what),
            }
        }
        let last = orders.iter().rposition(|order| !order.words.is_empty());
        for (at, mut order) in orders.into_iter().enumerate() {
            if order.words.is_empty() {
                continue;
            }
            if Some(at) == last {
                order.words.extend(more.iter().cloned());
            }
            let before = self.tasks.len();
            self.order(order.words, depth)?;
            if let Some(text) = order.inline {
                self.write_inline(before, text)?;
            }
        }
        Ok(())
    }

    /// `node - <<'FIN' … FIN`: el programa va en la propia orden. Es lo mismo que darlo con
    /// `-e`, y así no hay que escribirle nada por la entrada.
    fn write_inline(&mut self, before: usize, text: String) -> Result<(), Refused> {
        let [Task::Run(order)] = &mut self.tasks[before..] else {
            return refused(
                "shell",
                "aquí no hay consola: eso no se puede escribir así.",
            );
        };
        if order.args.first().is_some_and(|arg| arg == "-") {
            order.args.remove(0);
        } else if !order.args.is_empty() {
            return refused(
                "shell",
                "nadie contesta por el teclado: dale los datos al programa como argumentos.",
            );
        }
        if text.encode_utf16().count() > MAX_INLINE {
            return refused(
                "badArguments",
                "es demasiado largo para ir en la orden: ponlo en un archivo con propose_file.",
            );
        }
        let flag = match order.runtime {
            Runtime::Node => "-e",
            Runtime::Python => "-c",
        };
        order.args.splice(0..0, [flag.to_string(), text]);
        Ok(())
    }

    fn push(&mut self, task: Task) -> Result<(), Refused> {
        if self.tasks.len() >= MAX_ORDERS {
            return refused(
                "badArguments",
                "son demasiadas órdenes seguidas. Pide menos cada vez.",
            );
        }
        self.tasks.push(task);
        Ok(())
    }

    fn run(
        &mut self,
        runtime: Runtime,
        args: Vec<String>,
        variables: Vec<(String, String)>,
        depth: usize,
    ) -> Result<(), Refused> {
        let slow = depth > 0 || makes_tests(&args);
        self.push(Task::Run(Order {
            runtime,
            entry: None,
            args,
            folder: self.folder.clone(),
            variables,
            slow,
        }))
    }

    /// El programa de un paquete instalado: `vitest`, `tsc`, `vite`…
    fn installed(
        &mut self,
        name: &str,
        args: Vec<String>,
        variables: Vec<(String, String)>,
    ) -> Result<(), Refused> {
        if is_server(name, &args) {
            return refused(
                "server",
                "eso arranca un servidor o se queda vigilando los archivos, y no acaba nunca: aquí \
                 no se puede. Pruébalo con `npm test` o con `npm run build`, y di al usuario que lo \
                 arranque él en su terminal.",
            );
        }
        if matches!(name, "playwright" | "cypress") {
            return refused(
                "browser",
                "eso necesita un navegador, y aquí no hay. No es un fallo del proyecto: no lo \
                 cambies por eso, y di que no lo has podido probar.",
            );
        }
        let Some(entry) = (self.around.program)(&self.folder, name) else {
            if self
                .tasks
                .iter()
                .any(|task| matches!(task, Task::Install(_)))
            {
                return refused(
                    "installFirst",
                    "pide primero solo la instalación. Cuando acabe, ejecuta lo demás en otra orden.",
                );
            }
            return no_package(name);
        };
        self.push(Task::Run(Order {
            runtime: Runtime::Node,
            entry: Some(entry),
            args: once(name, args),
            folder: self.folder.clone(),
            variables,
            slow: true,
        }))
    }

    /// TypeScript, con el cargador del proyecto si lo tiene. Node lo entiende por sí solo,
    /// salvo unas pocas cosas que hay que convertir, como los `enum`.
    fn typescript(
        &mut self,
        args: Vec<String>,
        variables: Vec<(String, String)>,
        depth: usize,
    ) -> Result<(), Refused> {
        let mut args = for_node(args);
        if (self.around.program)(&self.folder, "tsx").is_some() {
            args.splice(0..0, ["--import", "tsx"].map(str::to_string));
        }
        self.run(Runtime::Node, args, variables, depth)
    }

    fn order(&mut self, words: Vec<String>, depth: usize) -> Result<(), Refused> {
        let mut words = words.into_iter().peekable();
        let mut variables = Vec::new();
        while let Some(word) = words.next_if(|word| variable(word).is_some() || is_setter(word)) {
            variables.extend(variable(&word).map(|(name, value)| (name.into(), value.into())));
        }
        let Some(program) = words.next() else {
            return Ok(());
        };
        let mut args: Vec<String> = words.collect();
        match name_of(&program).as_str() {
            "cd" | "chdir" | "pushd" => self.enter(args.first().map_or("", String::as_str)),
            "node" | "nodejs" => match args.first().and_then(|first| in_bin(first)) {
                Some(name) => self.installed(&name, args.split_off(1), variables),
                None => self.run(Runtime::Node, for_node(args), variables, depth),
            },
            "tsx" | "ts-node" => self.typescript(args, variables, depth),
            "npx" | "pnpx" | "bunx" => {
                let first = args.iter().position(|arg| !arg.starts_with('-'));
                let Some(first) = first else {
                    return refused("badArguments", "di qué programa hay que ejecutar.");
                };
                let more = args.split_off(first + 1);
                // `npx vitest@latest`: vale el que está instalado.
                let name = without_version(&args[first]).to_string();
                match name.as_str() {
                    "tsx" | "ts-node" => self.typescript(more, variables, depth),
                    name if makes_projects(name) => refused("download", NO_DOWNLOADS),
                    name => self.installed(name, more, variables),
                }
            }
            "python" | "python3" | "py" => {
                // `py -3.12`: solo hay uno.
                if args.first().is_some_and(|arg| is_version(arg)) {
                    args.remove(0);
                }
                if args.first().is_some_and(|arg| arg == "-m")
                    && matches!(
                        args.get(1).map(String::as_str),
                        Some("pip" | "ensurepip" | "venv")
                    )
                {
                    return refused("noPip", NO_PIP);
                }
                self.run(Runtime::Python, args, variables, depth)
            }
            "pytest" | "py.test" => {
                args.splice(0..0, ["-m", "pytest"].map(str::to_string));
                self.run(Runtime::Python, args, variables, depth)
            }
            manager @ ("npm" | "pnpm" | "yarn" | "bun") => {
                self.manager(manager, args, variables, depth)
            }
            "pip" | "pip3" | "uv" | "poetry" | "conda" => refused("noPip", NO_PIP),
            "winget" | "choco" | "apt" | "brew" => refused("download", NO_DOWNLOADS),
            "ls" | "dir" | "cat" | "type" | "find" | "grep" | "head" | "tail" | "tree" | "pwd" => {
                refused(
                    "noProgram",
                    "para ver los archivos usa list_files, search_text y read_lines.",
                )
            }
            // `apply_patch` la trae aprendida gpt-oss.
            "sed" | "awk" | "tee" | "touch" | "mkdir" | "mv" | "cp" | "rm" | "del" | "patch"
            | "apply_patch" => refused(
                "noProgram",
                "aquí no se tocan los archivos: para cambiarlos usa propose_change, y \
                 propose_file para crearlos.",
            ),
            "echo" | "true" | "set" | "export" => Ok(()),
            _ => match runtime_of(&program) {
                // `./prueba.py`, como si se pudiera ejecutar.
                Some(runtime) => {
                    args.insert(0, program);
                    self.run(runtime, args, variables, depth)
                }
                // Lo que llaman los guiones de package.json casi siempre es de un paquete.
                None => {
                    let name = in_bin(&program).unwrap_or(program);
                    if depth > 0 || (self.around.program)(&self.folder, &name).is_some() {
                        return self.installed(&name, args, variables);
                    }
                    refused(
                        "noProgram",
                        format!(
                            "«{}» no está. Aquí solo se pueden usar node, python, los guiones de \
                             package.json (npm test, npm run …) y los programas de los paquetes \
                             instalados.",
                            shown(&name)
                        ),
                    )
                }
            },
        }
    }

    /// `cd`: dentro del proyecto.
    fn enter(&mut self, to: &str) -> Result<(), Refused> {
        let mut parts = self.folder.parts().to_vec();
        for part in to.split(['/', '\\']) {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return refused("badPath", "no se puede salir de la carpeta del proyecto.");
                    }
                }
                part => parts.push(part.to_string()),
            }
        }
        // Una ruta entera, que es de fuera, no pasa de aquí.
        self.folder = RelPath::parse(&parts.join("/")).or_else(|_| {
            refused(
                "badPath",
                "la carpeta de `cd` tiene que ser una del proyecto, y ya estás en él.",
            )
        })?;
        Ok(())
    }

    /// `npm` y los que se le parecen: instalar, o lo que diga `package.json`.
    fn manager(
        &mut self,
        manager: &str,
        args: Vec<String>,
        variables: Vec<(String, String)>,
        depth: usize,
    ) -> Result<(), Refused> {
        // Lo que va detrás de `--` es del guion; lo de delante, de npm.
        let (own, more) = match args.iter().position(|arg| arg == "--") {
            Some(at) => (&args[..at], &args[at + 1..]),
            None => (&args[..], &[][..]),
        };
        let (flags, words): (Vec<&String>, Vec<&String>) =
            own.iter().partition(|word| word.starts_with('-'));
        let mut words = words.into_iter().map(String::as_str);
        let mut asked = words.next();
        let by_name = matches!(asked, Some("run" | "run-script" | "rum"));
        if by_name {
            asked = words.next();
        }
        let rest: Vec<String> = words.map(str::to_string).collect();
        let name = match asked {
            Some(name) if by_name => name,
            None if manager == "yarn" && !by_name => return self.install("install", &flags, rest),
            Some(
                verb @ ("install" | "i" | "ci" | "add" | "uninstall" | "un" | "remove" | "rm"
                | "update" | "up" | "upgrade"),
            ) => return self.install(verb, &flags, rest),
            Some("exec" | "x") if !rest.is_empty() => {
                let mut rest = rest;
                let args = rest.split_off(1).into_iter().chain(more.iter().cloned());
                return self.installed(without_version(&rest[0]), args.collect(), variables);
            }
            Some("exec" | "x" | "dlx" | "create") => return refused("download", NO_DOWNLOADS),
            Some("init") => {
                return refused(
                    "noProgram",
                    "aquí no se tocan los archivos: crea package.json con propose_file.",
                );
            }
            Some("t" | "tst") => "test",
            Some(name) => name,
            None => {
                return refused(
                    "badArguments",
                    "di qué guion de package.json hay que ejecutar.",
                );
            }
        };
        let name = name.to_string();
        let more: Vec<String> = rest.into_iter().chain(more.iter().cloned()).collect();
        // `yarn vitest`, `pnpm tsc`: un programa instalado.
        if !by_name
            && manager != "npm"
            && !self.has_script(&name)
            && (self.around.program)(&self.folder, &name).is_some()
        {
            return self.installed(&name, more, variables);
        }
        self.script(&name, more, depth)
    }

    /// Los paquetes que quiere instalar o quitar. Los del registro de npm y nada más: ni una
    /// dirección, ni un repositorio, ni una carpeta.
    fn install(
        &mut self,
        verb: &str,
        flags: &[&String],
        packages: Vec<String>,
    ) -> Result<(), Refused> {
        let has = |names: &[&str]| flags.iter().any(|flag| names.contains(&flag.as_str()));
        if has(&["-g", "--global", "--location=global"]) {
            return refused(
                "download",
                "aquí no se instala nada para todo el equipo: instálalo en el proyecto, sin -g.",
            );
        }
        if let Some(other) = other_manager(&self.folder, self.around.text) {
            return refused(
                "otherManager",
                format!(
                    "este proyecto usa {other}, y ForJalAI solo sabe instalar con npm: los mezclaría. \
                     Di al usuario qué paquetes hacen falta, para que los instale él con {other}."
                ),
            );
        }
        let bad = packages.iter().find(|package| !is_package(package));
        if let Some(bad) = bad {
            return refused(
                "badArguments",
                format!(
                    "«{}» no es el nombre de un paquete del registro de npm.",
                    shown(bad)
                ),
            );
        }
        if packages.len() > MAX_PACKAGES {
            return refused("badArguments", "son demasiados paquetes de una vez.");
        }
        let what = match verb {
            "uninstall" | "un" | "remove" | "rm" if !packages.is_empty() => {
                What::Remove { packages }
            }
            "update" | "up" | "upgrade" if packages.is_empty() => {
                return refused(
                    "badArguments",
                    "di qué paquete hay que poner al día: `npm install nombre@latest`.",
                );
            }
            "ci" => What::Declared,
            _ if packages.is_empty() => What::Declared,
            "update" | "up" | "upgrade" => What::Add {
                packages: packages
                    .iter()
                    .map(|package| format!("{}@latest", without_version(package)))
                    .collect(),
                dev: false,
            },
            _ => What::Add {
                packages,
                dev: has(&["-D", "--save-dev", "--dev", "-d"]),
            },
        };
        let manifest = self.folder.join("package.json");
        if (self.around.text)(&manifest).is_none() {
            return refused(
                "noScript",
                format!("no hay {manifest}: créalo primero con propose_file."),
            );
        }
        let folder = self.folder.clone();
        self.push(Task::Install(Install { folder, what }))
    }

    fn has_script(&self, name: &str) -> bool {
        (self.around.text)(&self.folder.join("package.json"))
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|package| package["scripts"][name].is_string())
    }

    /// `npm test`, `npm run …`: lo que diga `package.json`.
    fn script(&mut self, name: &str, more: Vec<String>, depth: usize) -> Result<(), Refused> {
        if depth >= MAX_DEPTH {
            return refused(
                "noScript",
                "los guiones de package.json se llaman unos a otros sin parar.",
            );
        }
        let path = self.folder.join("package.json");
        let Some(text) = (self.around.text)(&path) else {
            return refused(
                "noScript",
                format!("no hay {path}: ejecuta el programa directamente, con node."),
            );
        };
        let Ok(package) = serde_json::from_str::<Value>(text.trim_start_matches('\u{FEFF}')) else {
            return refused("noScript", format!("{path} no es un JSON válido."));
        };
        let scripts = package["scripts"].as_object();
        let find = |name: &str| {
            scripts
                .and_then(|scripts| scripts.get(name))
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let Some(script) = find(name) else {
            let known: Vec<&str> = scripts
                .into_iter()
                .flat_map(|scripts| scripts.keys().map(String::as_str))
                .collect();
            let known = if known.is_empty() {
                "no tiene ninguno".to_string()
            } else {
                format!("tiene {}", known.join(", "))
            };
            return refused(
                "noScript",
                format!("{path} no tiene el guion «{}»: {known}.", shown(name)),
            );
        };
        let folder = self.folder.clone();
        for (line, more) in [
            (find(&format!("pre{name}")), &[][..]),
            (Some(script), &more[..]),
            (find(&format!("post{name}")), &[][..]),
        ] {
            if let Some(line) = line {
                self.line(&line, more, depth + 1)?;
                // Cada guion empieza en la carpeta de su package.json.
                self.folder = folder.clone();
            }
        }
        Ok(())
    }
}

/// Lo que solo enseña una parte de lo que recibe.
const FILTERS: [&str; 7] = ["head", "tail", "cat", "more", "less", "grep", "findstr"];

const NO_PIP: &str = "aquí todavía no se pueden instalar paquetes de Python. Usa los que tenga el \
proyecto en su .venv, o solo lo que trae Python, y di al usuario cuáles hacen falta.";
const NO_DOWNLOADS: &str = "eso baja un programa de Internet y lo ejecuta, y aquí no se puede. Crea \
tú los archivos con propose_file, y pide los paquetes que necesiten con `npm install`.";

/// Un programa de un paquete que no está instalado: `vitest`, `tsc`, `vite`…
fn no_package<T>(name: &str) -> Result<T, Refused> {
    refused(
        "noPackage",
        format!(
            "«{}» no está entre los paquetes instalados del proyecto. Si package.json ya lo pide, \
             `npm install` los instala; si no, `npm install -D` y su nombre. Lo decide el usuario: si \
             dice que no, no cambies el proyecto por eso, y di que no lo has podido probar.",
            shown(name)
        ),
    )
}

/// Con qué instala los paquetes el usuario en esa carpeta, si no es con npm.
pub(crate) fn other_manager(
    folder: &RelPath,
    text: &dyn Fn(&RelPath) -> Option<String>,
) -> Option<&'static str> {
    [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
    ]
    .into_iter()
    .find_map(|(lock, manager)| text(&folder.join(lock)).map(|_| manager))
}

/// ¿Es el nombre de un paquete del registro, con su versión o sin ella? `react`,
/// `@vitejs/plugin-react@^6`.
pub(crate) fn is_package(word: &str) -> bool {
    let fine = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['.', '_', '-'])
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-._~".contains(c))
    };
    let (name, version) = split_version(word);
    let named = match name.strip_prefix('@') {
        Some(name) => name
            .split_once('/')
            .is_some_and(|(scope, name)| fine(scope) && fine(name)),
        None => fine(name),
    };
    named
        && name.len() <= 214
        && version.is_none_or(|version| {
            !version.is_empty()
                && version.len() <= 60
                && version
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-+^~<>=*| ".contains(c))
        })
}

fn split_version(word: &str) -> (&str, Option<&str>) {
    // La primera arroba puede ser la de su grupo.
    match word.get(1..).and_then(|rest| rest.find('@')) {
        Some(at) => (&word[..=at], Some(&word[at + 2..])),
        None => (word, None),
    }
}

/// `vite@latest` → `vite`
pub(crate) fn without_version(word: &str) -> &str {
    split_version(word).0
}

/// `./node_modules/.bin/vitest` → `vitest`
fn in_bin(program: &str) -> Option<String> {
    program
        .replace('\\', "/")
        .contains("node_modules/.bin/")
        .then(|| name_of(program))
}

/// Lo que crea un proyecto entero: `create-vite`, `create-next-app`, `degit`…
fn makes_projects(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or(name);
    name.starts_with("create-") || matches!(name, "degit" | "giget" | "sv" | "nuxi")
}

/// Lo que no acaba: un servidor, o quien vigila los archivos.
fn is_server(name: &str, args: &[String]) -> bool {
    let verb = args
        .iter()
        .map(String::as_str)
        .find(|arg| !arg.starts_with('-'));
    let only_asks = args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--version" | "-v" | "--help" | "-h"));
    !only_asks
        && match name {
            "vite" => matches!(verb, None | Some("dev" | "serve" | "preview")),
            "next" | "astro" | "nuxt" => {
                matches!(verb, None | Some("dev" | "start" | "preview"))
            }
            "ng" | "webpack" | "vue-cli-service" => matches!(verb, Some("serve" | "s")),
            "react-scripts" | "expo" => verb == Some("start"),
            "storybook" => matches!(verb, None | Some("dev")),
            "nodemon" | "serve" | "http-server" | "live-server" | "json-server"
            | "webpack-dev-server" => true,
            _ => false,
        }
}

/// Que lo haga una vez y acabe.
fn once(name: &str, mut args: Vec<String>) -> Vec<String> {
    match name {
        "vitest" => {
            args.retain(|arg| !matches!(arg.as_str(), "--watch" | "-w"));
            if let Some(first) = args.first_mut()
                && matches!(first.as_str(), "watch" | "dev")
            {
                *first = "run".to_string();
            }
        }
        "jest" | "tsc" | "mocha" | "webpack" | "ava" => {
            args.retain(|arg| !matches!(arg.as_str(), "--watch" | "-w" | "--watchAll"));
        }
        // Sin decírselo, se queda vigilando los archivos.
        "react-scripts" if args.first().is_some_and(|arg| arg == "test") => {
            args.retain(|arg| !arg.starts_with("--watch"));
            args.push("--watchAll=false".to_string());
        }
        _ => {}
    }
    args
}

/// `node --test`, `python -m pytest`, `python -m unittest`.
fn makes_tests(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--test")
        || (args.first().is_some_and(|arg| arg == "-m")
            && args
                .get(1)
                .is_some_and(|arg| matches!(arg.as_str(), "pytest" | "unittest")))
}

/// `NOMBRE=valor`, delante de una orden.
fn variable(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let fine = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    fine.then_some((name, value))
}

/// Solo pone lo que viene detrás: `cross-env NODE_ENV=test node …`.
fn is_setter(word: &str) -> bool {
    matches!(word, "cross-env" | "env")
}

/// El nombre de un programa, venga como venga: `C:\…\Python.exe` → `python`.
fn name_of(program: &str) -> String {
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_lowercase();
    [".exe", ".cmd", ".bat"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(&name)
        .to_string()
}

pub(super) fn runtime_of(file: &str) -> Option<Runtime> {
    let (_, end) = file.rsplit_once('.')?;
    match end.to_ascii_lowercase().as_str() {
        "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" => Some(Runtime::Node),
        "py" => Some(Runtime::Python),
        _ => None,
    }
}

fn is_version(arg: &str) -> bool {
    arg.strip_prefix('-').is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
    })
}

/// Con `--watch` no acabaría nunca.
fn for_node(mut args: Vec<String>) -> Vec<String> {
    args.retain(|arg| arg != "--watch");
    args
}

fn shown(word: &str) -> String {
    word.chars().filter(|c| !c.is_control()).take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un proyecto con esos archivos y esos programas instalados.
    fn understood(
        command: &str,
        files: &[(&str, &str)],
        programs: &[&str],
    ) -> Result<Vec<Task>, Refused> {
        read(
            command,
            &Around {
                text: &|path| {
                    let path = path.to_string();
                    let found = files.iter().find(|(name, _)| *name == path);
                    found.map(|(_, text)| text.to_string())
                },
                program: &|_, name| {
                    programs
                        .contains(&name)
                        .then(|| RelPath::parse(&format!("node_modules/{name}/bin.js")).unwrap())
                },
            },
        )
    }

    /// Las órdenes como `carpeta> programa datos…`. De una lenta, con `~`.
    fn shown_as(task: &Task) -> String {
        match task {
            Task::Run(order) => {
                let runtime = match order.runtime {
                    Runtime::Node => "node",
                    Runtime::Python => "python",
                };
                let variables: String = order
                    .variables
                    .iter()
                    .map(|(name, value)| format!("{name}={value} "))
                    .collect();
                let entry = order.entry.iter().map(|entry| format!("[{entry}]"));
                let args: Vec<String> = entry.chain(order.args.iter().cloned()).collect();
                let slow = if order.slow { "~" } else { "" };
                format!(
                    "{}> {slow}{variables}{runtime} {}",
                    order.folder,
                    args.join("|")
                )
            }
            Task::Install(install) => {
                let what = match &install.what {
                    What::Declared => "=".to_string(),
                    What::Add { packages, dev } => {
                        let dev = if *dev { "+dev " } else { "+" };
                        format!("{dev}{}", packages.join("|"))
                    }
                    What::Remove { packages } => format!("-{}", packages.join("|")),
                };
                format!("{}> {what}", install.folder)
            }
        }
    }

    fn seen_with(
        command: &str,
        files: &[(&str, &str)],
        programs: &[&str],
    ) -> Result<Vec<String>, &'static str> {
        let tasks = understood(command, files, programs).map_err(|refused| refused.code)?;
        Ok(tasks.iter().map(shown_as).collect())
    }

    /// Con ese `package.json`, si no está vacío.
    fn seen(command: &str, package: &str) -> Result<Vec<String>, &'static str> {
        let files = [("package.json", package)];
        seen_with(command, &files[usize::from(package.is_empty())..], &[])
    }

    fn why(command: &str, package: &str) -> String {
        let files = [("package.json", package)];
        let files = &files[usize::from(package.is_empty())..];
        understood(command, files, &[]).unwrap_err().text
    }

    #[test]
    fn entiende_lo_que_escriben_los_modelos() {
        for (command, orders) in [
            ("node index.js", &["> node index.js"][..]),
            ("  node.exe   src/a.ts  --x=1 ", &["> node src/a.ts|--x=1"]),
            ("python3 prueba.py", &["> python prueba.py"]),
            ("py -3.12 -m unittest -v", &["> ~python -m|unittest|-v"]),
            ("pytest -q", &["> ~python -m|pytest|-q"]),
            ("./prueba.py 3", &["> python ./prueba.py|3"]),
            ("npx -y tsx src/a.ts", &["> node src/a.ts"]),
            ("node --watch a.js", &["> node a.js"]),
            ("node --test", &["> ~node --test"]),
            (
                r#"node -e "console.log(\"a b\", 'c')""#,
                &["> node -e|console.log(\"a b\", 'c')"],
            ),
            ("node -e 'a && b > c'", &["> node -e|a && b > c"]),
            ("node a.js 2>&1 | head -20", &["> node a.js"]),
            (
                "cd src && node a.js; cd .. && node b.js",
                &["src> node a.js", "> node b.js"],
            ),
            ("NODE_ENV=test node a.js", &["> NODE_ENV=test node a.js"]),
            ("cross-env A=1 B=a=b node a.js", &["> A=1 B=a=b node a.js"]),
            ("node a.js\npython b.py", &["> node a.js", "> python b.py"]),
            ("node \"\"", &["> node "]),
            // Un programita en la propia orden: así prueban varios modelos lo que escriben.
            (
                "node - <<'FIN' 2>&1 | head -5\nconst a = `${1}`;\nif (a < 2) b();\nFIN\nnode c.js",
                &[
                    "> node -e|const a = `${1}`;\nif (a < 2) b();\n",
                    "> node c.js",
                ],
            ),
            (
                "cd src && python3 <<-\"PY\"\nprint(1)\n  PY",
                &["src> python -c|print(1)\n"],
            ),
            // Se le ha olvidado cerrarlo.
            ("node << EOF\nx()", &["> node -e|x()\n"]),
        ] {
            let expected = orders.iter().map(ToString::to_string).collect();
            assert_eq!(seen(command, ""), Ok(expected), "{command}");
        }
    }

    const PACKAGE: &str = r#"{"scripts":{
        "test":"node --test","build":"npm run limpia && node hace.js","limpia":"node limpia.js",
        "pretest":"node antes.js","otra":"cd src && node a.js","vueltas":"npm run vueltas",
        "raro":"rollup -c","start":"node index.js","dev":"vite","lint":"eslint ."}}"#;

    #[test]
    fn los_guiones_de_package_json_se_leen_y_no_pasan_por_npm() {
        for (command, orders) in [
            ("npm test", &["> ~node antes.js", "> ~node --test"][..]),
            (
                "npm t -- --solo",
                &["> ~node antes.js", "> ~node --test|--solo"],
            ),
            // Lo de npm no se le pasa al guion.
            ("npm test --silent", &["> ~node antes.js", "> ~node --test"]),
            (
                "npm --silent run build",
                &["> ~node limpia.js", "> ~node hace.js"],
            ),
            ("yarn start", &["> ~node index.js"]),
            (
                "npm run otra && npm start",
                &["src> ~node a.js", "> ~node index.js"],
            ),
        ] {
            let expected = orders.iter().map(ToString::to_string).collect();
            assert_eq!(seen(command, PACKAGE), Ok(expected), "{command}");
        }
        assert_eq!(seen("npm run nada", PACKAGE), Err("noScript"));
        assert_eq!(seen("npm run vueltas", PACKAGE), Err("noScript"));
        assert_eq!(seen("npm run raro", PACKAGE), Err("noPackage"));
        assert_eq!(seen("npm run dev", PACKAGE), Err("server"));
        assert_eq!(seen("npm test", ""), Err("noScript"));
        assert_eq!(seen("npm test", "{"), Err("noScript"));
        assert_eq!(seen("npm", PACKAGE), Err("badArguments"));
        let why = why("npm run nada", PACKAGE);
        assert!(why.contains("limpia") && why.contains("start"), "{why}");
    }

    /// Los de los paquetes instalados se arrancan con Node, sin `npx` ni consola.
    #[test]
    fn usa_los_programas_de_los_paquetes_instalados() {
        let files = [("package.json", PACKAGE)];
        let programs = ["vitest", "eslint", "tsc", "vite", "jest", "react-scripts"];
        for (command, orders) in [
            (
                "npx vitest run src/a.test.ts",
                &["> ~node [node_modules/vitest/bin.js]|run|src/a.test.ts"][..],
            ),
            ("npm run lint", &["> ~node [node_modules/eslint/bin.js]|."]),
            (
                "tsc --noEmit && npx vite build",
                &[
                    "> ~node [node_modules/tsc/bin.js]|--noEmit",
                    "> ~node [node_modules/vite/bin.js]|build",
                ],
            ),
            (
                "./node_modules/.bin/eslint a.js",
                &["> ~node [node_modules/eslint/bin.js]|a.js"],
            ),
            (
                "node node_modules/.bin/eslint a.js",
                &["> ~node [node_modules/eslint/bin.js]|a.js"],
            ),
            ("pnpm tsc", &["> ~node [node_modules/tsc/bin.js]"]),
            (
                "npm exec vitest@latest -- run",
                &["> ~node [node_modules/vitest/bin.js]|run"],
            ),
            // Que acaben: una vez, y no a la espera de cambios.
            (
                "npx vitest watch",
                &["> ~node [node_modules/vitest/bin.js]|run"],
            ),
            (
                "npx jest --watchAll",
                &["> ~node [node_modules/jest/bin.js]"],
            ),
            (
                "npx react-scripts test --watch",
                &["> ~node [node_modules/react-scripts/bin.js]|test|--watchAll=false"],
            ),
            (
                "npx vite --version",
                &["> ~node [node_modules/vite/bin.js]|--version"],
            ),
        ] {
            let expected = orders.iter().map(ToString::to_string).collect();
            assert_eq!(
                seen_with(command, &files, &programs),
                Ok(expected),
                "{command}"
            );
        }
        // Un servidor no acaba nunca, y un navegador no hay.
        for (command, code) in [
            ("npx vite", "server"),
            ("npx vite preview --port 3000", "server"),
            ("npm run dev", "server"),
            ("npx next dev", "server"),
            ("npx react-scripts start", "server"),
            ("npx playwright test", "browser"),
            ("npx rollup -c", "noPackage"),
            ("npx create-vite@latest app", "download"),
            ("npm create vite@latest app", "download"),
        ] {
            assert_eq!(
                seen_with(command, &files, &programs),
                Err(code),
                "{command}"
            );
        }
        // TypeScript, con el cargador del proyecto si lo tiene.
        let seen = seen_with("npx tsx a.ts", &files, &["tsx"]);
        assert_eq!(seen, Ok(vec!["> node --import|tsx|a.ts".to_string()]));
    }

    #[test]
    fn entiende_que_paquetes_quiere_instalar() {
        let files = [("package.json", PACKAGE), ("web/package.json", "{}")];
        for (command, tasks) in [
            ("npm install", &["> ="][..]),
            ("npm ci", &["> ="]),
            ("yarn", &["> ="]),
            ("npm i express zod@^4", &["> +express|zod@^4"]),
            (
                "npm install --save-dev vitest @types/node@24.1.0",
                &["> +dev vitest|@types/node@24.1.0"],
            ),
            ("npm uninstall zod", &["> -zod"]),
            ("npm update zod@3", &["> +zod@latest"]),
            ("cd web && npm add react", &["web> +react"]),
            (
                "npm install express && npm test",
                &["> +express", "> ~node antes.js", "> ~node --test"],
            ),
        ] {
            let expected = tasks.iter().map(ToString::to_string).collect();
            assert_eq!(seen_with(command, &files, &[]), Ok(expected), "{command}");
        }
        for (command, code) in [
            // Solo del registro de npm, y solo en el proyecto.
            ("npm install -g typescript", "download"),
            ("npm install https://ejemplo.com/a.tgz", "badArguments"),
            ("npm install usuario/repo", "badArguments"),
            ("npm install git+ssh://a/b", "badArguments"),
            ("npm install ./otro", "badArguments"),
            ("npm install ../fuera", "badArguments"),
            ("npm install npm:otro@1", "badArguments"),
            ("npm install a@npm:otro", "badArguments"),
            ("npm install a@file:../b", "badArguments"),
            ("npm install a@", "badArguments"),
            ("npm install Express", "badArguments"),
            ("npm update", "badArguments"),
            ("npm init -y", "noProgram"),
            // Lo que se acaba de pedir aún no está.
            ("npm install -D vitest && npx vitest run", "installFirst"),
        ] {
            assert_eq!(seen_with(command, &files, &[]), Err(code), "{command}");
        }
        assert_eq!(seen("npm install express", ""), Err("noScript"));
        // Con el de otro, los mezclaría.
        let files = [("package.json", PACKAGE), ("pnpm-lock.yaml", "")];
        assert_eq!(seen_with("npm install a", &files, &[]), Err("otherManager"));
        let many = format!("npm install {}", "a ".repeat(MAX_PACKAGES + 1));
        assert_eq!(seen(&many, PACKAGE), Err("badArguments"));
    }

    #[test]
    fn lo_que_no_se_puede_se_explica_y_no_se_arranca() {
        for (command, code) in [
            ("", "badArguments"),
            ("cd src", "badArguments"),
            ("node a.js > sale.txt", "shell"),
            ("node a.js & node b.js", "shell"),
            ("node a.js || node b.js", "shell"),
            ("node a.js | node b.js", "shell"),
            ("node a.js |", "shell"),
            ("node $(cat a)", "shell"),
            ("node `cat a`", "shell"),
            ("node < a", "shell"),
            ("node <<", "shell"),
            ("node 'a", "badArguments"),
            // Nadie escribe por el teclado, y los archivos se proponen.
            ("node a.js <<FIN\n5\nFIN", "shell"),
            ("cat > a.js <<'FIN'\nx()\nFIN", "shell"),
            ("npm test <<FIN\n5\nFIN", "noScript"),
            ("cmd /c del *", "noProgram"),
            ("powershell -c x", "noProgram"),
            ("git status", "noProgram"),
            ("cat a.js", "noProgram"),
            ("rm -rf src", "noProgram"),
            ("apply_patch <<'P'\n*** Begin Patch\nP", "noProgram"),
            ("npx vitest", "noPackage"),
            ("npx", "badArguments"),
            ("pip install x", "noPip"),
            ("python -m pip install x", "noPip"),
            ("winget install x", "download"),
            ("cd .. && node a.js", "badPath"),
            (r"cd C:\Users && node a.js", "badPath"),
            ("cd ../../x && node a.js", "badPath"),
        ] {
            assert_eq!(seen(command, ""), Err(code), "{command}");
        }
        // Las que quieren tocar un archivo dicen con qué se hace.
        for command in ["mkdir a", "sed -i s/a/b/ a.js", "apply_patch <<'P'\nx\nP"] {
            let why = why(command, "");
            assert!(why.contains("propose_change"), "{command}: {why}");
        }
        let many = ["node a.js"; MAX_ORDERS + 1].join(" && ");
        assert_eq!(seen(&many, ""), Err("badArguments"));
        let long = format!("node - <<F\n{}\nF", "x".repeat(MAX_INLINE));
        assert_eq!(seen(&long, ""), Err("badArguments"));
    }
}
