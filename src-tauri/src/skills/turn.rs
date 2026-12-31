//! Lo que las habilidades encendidas añaden a un turno (T9, fase 1b).
//!
//! En las instrucciones va la lista: nombre y cuándo usarla. El modelo carga la que
//! toca con una herramienta, o la carga el usuario por su nombre. Una vez cargada, su
//! texto viaja junto a las instrucciones el resto de la conversación, y sigue en la
//! lista: si se quita, el modelo la pide igual y acaba cargando otra (9 de 12 veces,
//! 2026-12-23).
//!
//! Las frases están medidas con los modelos de verdad. Una
//! habilidad guía; no da ningún permiso: lo que se puede hacer lo decide Rust.

use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::engines::chat_ipc::steps::AskFirst;
use crate::engines::context_window;
use crate::engines::tool_loop::{Aim, Step, StepEnd, StepStatus, Tool, ToolOutcome};
use crate::projects::text;
use crate::skills::beginning;
use crate::skills::read::is_program;
use crate::storage::StoredStep;

/// Así se guarda de dónde salen estos pasos.
pub(crate) const SOURCE: &str = "skill";
pub(crate) const ACTIVATE: &str = "activate_skill";
/// El paso de una que llama el usuario. No es una herramienta: el modelo no la ve.
pub(crate) const CALLED: &str = "use_skill";
const READ_FILE: &str = "read_skill_file";

/// Con más encendidas, en el Chat también se pregunta antes: a partir de ahí el
/// modelo empezaba a saltárselas (59 de 60 con 15, 53 de 60 con 30).
pub(crate) const MANY: usize = 15;
/// Archivos suyos que se nombran al cargarla.
const MAX_NAMED_FILES: usize = 60;
/// Lo que pueden ocupar los que van ya con ella, en letras: un dieciseisavo del
/// contexto, o un octavo si el modelo no los puede pedir.
const MIN_INCLUDED: usize = 1_500;
const MAX_INCLUDED: usize = 12_000;
/// Estimación prudente, la misma que para lo demás.
const CHARS_PER_TOKEN: usize = 3;
/// Lo que se da por bueno si el motor no dice cuánto le cabe al modelo.
pub(crate) const UNKNOWN_CONTEXT: u64 = 8_192;

const LIST: &str = "El usuario ha activado estas habilidades: cada una dice cómo quiere que se haga \
una tarea. Antes de contestar, mira si lo que pide es una de ellas; si lo es, cárgala siempre con \
activate_skill, aunque la tarea sea fácil o corta. Si no lo es, contesta sin cargar nada.";
/// Va delante del texto de cada una. Las cargadas se añaden siempre detrás y en el orden
/// en que se cargaron: así las instrucciones empiezan igual que en la pregunta anterior
/// y el motor no vuelve a leer la conversación.
const LOADED: &str = "Ya has cargado esta. Sigue valiendo en toda la conversación, sin volver a \
cargarla:";
/// Lo que se le contesta al cargarla. Con el texto aquí, en vez de en las instrucciones,
/// cumplía 28 de 44 reglas; así, 43 (2026-12-23).
const DONE: &str = "Cargada: ya la tienes en tus instrucciones. Contesta siguiéndola.";
const NOTHING_RUNS: &str = "(ForJalAI no ejecuta programas. Si estas instrucciones te piden ejecutar \
algo, no lo hagas ni inventes su resultado: di qué parte no se puede hacer aquí y haz el resto.)";
/// En Programar, donde sí puede ejecutar lo del proyecto (T10, fase 1).
const ONLY_THE_PROJECT: &str = "(Los programas que trae esta habilidad no están en el proyecto y \
no se pueden ejecutar. Los del proyecto sí, con run_command. No des el resultado de nada que no \
hayas ejecutado.)";
const ASK_FIRST: &str = "(Pregunta de la aplicación.) No contestes todavía. Di solo el nombre de la \
habilidad activada que toca para ese mensaje, o «ninguna».";

/// La habilidad que se cargó en ese paso, si fue así. Pedir una que ya se tiene también
/// acaba bien, pero no carga nada: va sin lo que ocupa.
pub(crate) fn loads(step: &StoredStep) -> Option<&str> {
    let is_load = step.source == SOURCE
        && [ACTIVATE, CALLED].contains(&step.tool.as_str())
        && step.status == "done"
        && step.total.is_some();
    step.target.as_deref().filter(|_| is_load)
}

/// Lee un archivo suyo, si sigue siendo el que el usuario encendió.
pub(crate) type ReadFile = dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync;

/// Una habilidad encendida y comprobada, lista para un turno.
pub(crate) struct Active {
    pub name: String,
    pub description: String,
    pub body: String,
    /// Sus otros archivos.
    pub files: Vec<String>,
    /// Trae programas, o pide ejecutar algo.
    pub runs: bool,
    /// En este turno el modelo puede ejecutar lo del proyecto (T10, fase 1).
    pub can_run: bool,
    pub read: Box<ReadFile>,
}

/// Hasta dónde llega un modelo con los archivos de una habilidad.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reach {
    /// Letras de los que nombran sus instrucciones que van ya con ella.
    included: usize,
    /// Los demás los puede pedir.
    can_ask: bool,
}

impl Reach {
    pub(crate) fn of(context: u64, can_use_tools: bool) -> Self {
        let share = if can_use_tools { 16 } else { 8 };
        let tokens = usize::try_from(context / share).unwrap_or(usize::MAX);
        Self {
            included: tokens
                .saturating_mul(CHARS_PER_TOKEN)
                .clamp(MIN_INCLUDED, MAX_INCLUDED),
            can_ask: can_use_tools,
        }
    }
}

impl Active {
    /// Los archivos pequeños que nombran sus instrucciones, enteros, mientras quepan.
    /// Los programas no: aquí no se ejecuta nada.
    fn included(&self, reach: Reach) -> Vec<(&str, String)> {
        let mut left = reach.included;
        self.files
            .iter()
            .filter(|path| self.body.contains(path.as_str()) && !is_program(path))
            .filter_map(|path| {
                let (text, _) = text::read(&(self.read)(path)?)?;
                let text = text.replace("\r\n", "\n");
                left = left.checked_sub(text.chars().count())?;
                Some((path.as_str(), text.trim_end().to_string()))
            })
            .collect()
    }

    /// Lo que lee el modelo al cargarla.
    fn text(&self, reach: Reach) -> String {
        let mut text = format!(
            "{LOADED}\n<skill_content name=\"{}\">\n{}\n</skill_content>",
            self.name, self.body
        );
        let included = self.included(reach);
        for (path, content) in &included {
            text.push_str(&format!(
                "\n<skill_file path=\"{path}\">\n{content}\n</skill_file>"
            ));
        }
        let others: Vec<&str> = self
            .files
            .iter()
            .map(String::as_str)
            .filter(|file| !included.iter().any(|(path, _)| path == file))
            .collect();
        let named = &others[..others.len().min(MAX_NAMED_FILES)];
        if !named.is_empty() && reach.can_ask {
            text.push_str(
                "\nArchivos de esta habilidad, por si las instrucciones te mandan leerlos (con \
                 read_skill_file):",
            );
            for file in named {
                text.push_str(&format!("\n- {file}"));
            }
            if others.len() > named.len() {
                text.push_str(&format!("\n(y {} más)", others.len() - named.len()));
            }
        } else if !named.is_empty() {
            text.push_str(&format!(
                "\n(Tiene otros archivos que aquí no puedes leer: {}. Si te hacen falta, dilo; no \
                 te inventes lo que ponen.)",
                named.join(", ")
            ));
        }
        if self.runs {
            let note = if self.can_run {
                ONLY_THE_PROJECT
            } else {
                NOTHING_RUNS
            };
            text.push_str(&format!("\n\n{note}"));
        }
        text
    }

    /// Lo que ocupa cargada, estimado.
    pub(crate) fn tokens(&self, reach: Reach) -> usize {
        self.text(reach).chars().count().div_ceil(CHARS_PER_TOKEN)
    }

    /// Su carga, como paso: `total` es lo que ocupa y `cut`, que pide ejecutar algo y
    /// eso no se hace.
    fn step(&self, position: usize, tool: &str, tokens: usize, error: Option<&str>) -> Step {
        Step {
            position: position as i64,
            source: SOURCE.to_string(),
            tool: tool.to_string(),
            target: Some(self.name.clone()),
            query: None,
            status: if error.is_none() {
                StepStatus::Done
            } else {
                StepStatus::Failed
            },
            error: error.map(str::to_string),
            first_line: None,
            last_line: None,
            total: Some(tokens as i64),
            cut: self.runs,
            elapsed_ms: Some(0),
            dropped: false,
            arguments: None,
            decision: None,
            reads: None,
        }
    }
}

/// Qué lleva un turno por las habilidades.
pub(crate) struct SkillTurn {
    /// Va detrás de las instrucciones.
    pub system: String,
    pub tools: Vec<Tool>,
    /// Lo que ha cargado el usuario en esta pregunta, y lo que ya no cabe.
    pub steps: Vec<Step>,
    pub ask_first: Option<AskFirst>,
    /// Sitio que hay que dejar por si carga la más larga que falta.
    pub spare: u64,
}

/// Las cargadas, y el sitio que les queda.
struct Loaded {
    names: BTreeSet<String>,
    room: usize,
}

struct Desk {
    on: Vec<Active>,
    reach: Reach,
    loaded: Mutex<Loaded>,
    /// Bytes de un archivo que se dan de una vez.
    bytes: usize,
}

/// Una habilidad que el usuario ha llamado y no cabe: cuánto ocupa y cuánto hay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoRoom {
    pub name: String,
    pub tokens: usize,
    pub room: usize,
}

/// Prepara el turno. `before` son las que ya estaban cargadas en la conversación, y
/// `called`, las que el usuario llama en esta pregunta. `None` si no hay nada que
/// añadir: el turno es el de siempre.
pub(crate) fn prepare(
    on: Vec<Active>,
    before: &[String],
    called: &[String],
    context: Option<u64>,
    can_use_tools: bool,
    ask: bool,
) -> Result<Option<SkillTurn>, NoRoom> {
    if on.is_empty() {
        return Ok(None);
    }
    let context = context.unwrap_or(UNKNOWN_CONTEXT);
    let reach = Reach::of(context, can_use_tools);
    // Todas juntas, como mucho la mitad de lo que cabe.
    let mut room = usize::try_from(context_window::fits(context) / 2).unwrap_or(usize::MAX);
    let mut names = BTreeSet::new();
    let mut steps = Vec::new();
    let (mut from_before, mut from_now) = (Vec::new(), Vec::new());
    let find = |name: &String| on.iter().find(|active| active.name == *name);
    for active in called.iter().filter_map(find) {
        if names.contains(&active.name) {
            continue;
        }
        let tokens = active.tokens(reach);
        if tokens > room {
            return Err(NoRoom {
                name: active.name.clone(),
                tokens,
                room,
            });
        }
        room -= tokens;
        names.insert(active.name.clone());
        // Si ya estaba cargada, llamarla otra vez no hace nada más.
        if !before.contains(&active.name) {
            steps.push(active.step(steps.len() + 1, CALLED, tokens, None));
            from_now.push(active.text(reach));
        }
    }
    for active in before.iter().filter_map(find) {
        if called.contains(&active.name) {
            from_before.push(active.text(reach));
            continue;
        }
        let tokens = active.tokens(reach);
        if tokens > room {
            // Cabía con otro modelo. Se dice, y se sigue sin ella.
            steps.push(active.step(steps.len() + 1, ACTIVATE, tokens, Some("noRoom")));
            continue;
        }
        room -= tokens;
        names.insert(active.name.clone());
        from_before.push(active.text(reach));
    }

    let mut system = Vec::new();
    if can_use_tools {
        let list: Vec<String> = on
            .iter()
            .map(|active| format!("- {}: {}", active.name, active.description))
            .collect();
        system.push(format!("{LIST}\n{}", list.join("\n")));
    }
    system.append(&mut from_before);
    system.append(&mut from_now);
    // Encendidas, pero ese modelo no las puede cargar y nadie las llama.
    if system.is_empty() && steps.is_empty() {
        return Ok(None);
    }

    let pending: Vec<String> = on
        .iter()
        .map(|active| active.name.clone())
        .filter(|name| !names.contains(name))
        .collect();
    let spare = if can_use_tools {
        on.iter()
            .filter(|active| pending.contains(&active.name))
            .map(|active| active.tokens(reach) as u64)
            .max()
            .unwrap_or(0)
    } else {
        0
    };
    // Si el usuario ya ha dicho cuál quiere, no hace falta preguntar.
    let ask_first =
        (can_use_tools && called.is_empty() && !pending.is_empty() && (ask || on.len() > MANY))
            .then(|| AskFirst {
                question: ASK_FIRST,
                options: pending,
                none: "ninguna",
                tool: ACTIVATE,
                argument: "name",
            });
    let tools = if can_use_tools {
        tools(Desk {
            on,
            reach,
            loaded: Mutex::new(Loaded { names, room }),
            bytes: (context / 2).clamp(4 * 1024, 64 * 1024) as usize,
        })
    } else {
        Vec::new()
    };
    Ok(Some(SkillTurn {
        system: system.join("\n\n"),
        tools,
        steps,
        ask_first,
        spare,
    }))
}

fn tools(desk: Desk) -> Vec<Tool> {
    let names: Vec<&str> = desk.on.iter().map(|active| active.name.as_str()).collect();
    let definition = |name: &str, about: &str, parameters: Value| {
        json!({
            "type": "function",
            "function": { "name": name, "description": about, "parameters": parameters },
        })
    };
    let activate = definition(
        ACTIVATE,
        "Carga las instrucciones completas de una habilidad.",
        json!({
            "type": "object",
            "properties": { "name": { "type": "string", "enum": names } },
            "required": ["name"],
        }),
    );
    let with_files: Vec<&str> = desk
        .on
        .iter()
        .filter(|active| !active.files.is_empty())
        .map(|active| active.name.as_str())
        .collect();
    let read = (!with_files.is_empty()).then(|| {
        definition(
            READ_FILE,
            "Lee un archivo de una habilidad ya cargada.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "skill": { "type": "string", "enum": with_files },
                },
                "required": ["path", "skill"],
            }),
        )
    });
    let desk = Arc::new(desk);
    let own = Arc::clone(&desk);
    let mut tools = vec![Tool {
        source: SOURCE,
        name: ACTIVATE.into(),
        label: None,
        writes: None,
        definition: activate,
        aim: Box::new(|args| Aim {
            target: Aim::shown(args.get("name")),
            query: None,
        }),
        asks: None,
        progress: None,
        run: Box::new(move |args, _| load(&own, args)),
    }];
    tools.extend(read.map(|definition| Tool {
        source: SOURCE,
        name: READ_FILE.into(),
        label: None,
        writes: None,
        definition,
        aim: Box::new(|args| Aim {
            target: Aim::shown(args.get("path")),
            query: Aim::shown(args.get("skill")),
        }),
        asks: None,
        progress: None,
        run: Box::new(move |args, cancel| read_file(&desk, args, cancel)),
    }));
    tools
}

fn failed(error: &'static str, text: String) -> ToolOutcome {
    ToolOutcome {
        text: format!("Error: {text}"),
        brief: "una habilidad: no se pudo".to_string(),
        end: StepEnd {
            error: Some(error),
            ..StepEnd::default()
        },
        changes: Vec::new(),
        adds: None,
        reads: None,
    }
}

fn load(desk: &Desk, args: &Value) -> ToolOutcome {
    let name = args.get("name").and_then(Value::as_str).unwrap_or_default();
    let Some(active) = desk.on.iter().find(|active| active.name == name) else {
        let names: Vec<&str> = desk.on.iter().map(|active| active.name.as_str()).collect();
        return failed(
            "unknownSkill",
            format!(
                "no hay ninguna habilidad «{name}». Hay estas: {}.",
                names.join(", ")
            ),
        );
    };
    let done = |text: &str, total: Option<i64>, adds: Option<String>| ToolOutcome {
        text: text.to_string(),
        brief: format!("cargada la habilidad «{name}»"),
        end: StepEnd {
            total,
            cut: active.runs,
            ..StepEnd::default()
        },
        changes: Vec::new(),
        adds,
        reads: None,
    };
    let reach = desk.reach;
    let mut loaded = desk.loaded.lock().unwrap_or_else(PoisonError::into_inner);
    if loaded.names.contains(name) {
        return done(
            "Ya la tienes cargada, en tus instrucciones. Contesta siguiéndola.",
            None,
            None,
        );
    }
    let tokens = active.tokens(reach);
    if tokens > loaded.room {
        let mut outcome = failed(
            "noRoom",
            format!(
                "«{name}» no te cabe: ocupa unos {tokens} tokens y quedan {}. Contesta sin ella y \
                 di que no la has podido cargar.",
                loaded.room
            ),
        );
        outcome.end.total = Some(tokens as i64);
        return outcome;
    }
    loaded.room -= tokens;
    loaded.names.insert(name.to_string());
    done(DONE, Some(tokens as i64), Some(active.text(reach)))
}

fn read_file(desk: &Desk, args: &Value, _: &AtomicBool) -> ToolOutcome {
    let field = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default();
    let (path, name) = (field("path"), field("skill"));
    let Some(active) = desk.on.iter().find(|active| active.name == name) else {
        return failed(
            "unknownSkill",
            format!("no hay ninguna habilidad «{name}»."),
        );
    };
    let is_loaded = {
        let loaded = desk.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        loaded.names.contains(name)
    };
    if !is_loaded {
        return failed(
            "notLoaded",
            format!("carga antes «{name}» con activate_skill."),
        );
    }
    // Solo los de su lista: ni una ruta que salga de la carpeta ni otro que haya.
    let wanted = path.trim().replace('\\', "/");
    let wanted = wanted.strip_prefix("./").unwrap_or(&wanted);
    let Some(file) = active.files.iter().find(|file| *file == wanted) else {
        return failed(
            "notFound",
            format!(
                "«{path}» no es un archivo de «{name}». Tiene estos: {}.",
                active.files.join(", ")
            ),
        );
    };
    let Some(bytes) = (active.read)(file) else {
        return failed(
            "changed",
            format!("«{path}» ha cambiado desde que se añadió y no se puede leer."),
        );
    };
    let Some((text, _)) = text::read(&bytes) else {
        return failed("notText", format!("«{path}» no es un archivo de texto."));
    };
    let text = text.replace("\r\n", "\n");
    let shown = beginning(&text, desk.bytes);
    let cut = shown.len() < text.len();
    ToolOutcome {
        text: format!(
            "{file}, de «{name}»:\n{shown}{}",
            if cut {
                "\n(cortado: es más largo y solo se ve el principio)"
            } else {
                ""
            }
        ),
        brief: format!("leído {file}, de «{name}»"),
        end: StepEnd {
            total: Some(text.lines().count() as i64),
            cut,
            ..StepEnd::default()
        },
        changes: Vec::new(),
        adds: None,
        reads: None,
    }
}

#[cfg(test)]
mod tests;
