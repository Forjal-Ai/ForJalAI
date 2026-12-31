//! Aplicaciones en la ruta protegida (T9, fase 2b): añadirlas, instalarlas, darles
//! carpetas, confirmarlas y elegir qué herramientas puede pedir el modelo.
//!
//! La interfaz manda el texto que pega el usuario; quien lo lee, pregunta y arranca es
//! Rust. A partir de ahí solo nombra una aplicación por su identificador (decisión 135).
//! Las carpetas salen de una ventana de Windows, y las claves entran y no vuelven a
//! salir.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use super::ProtectedWorkspace;
use super::projects::{admitted, blocking, failed, places, unavailable};
use crate::apps::cage::{Access, Cage};
use crate::apps::cards::{Card, Cards, Changed, Folder, KnownTool, Origin, Start, Which};
use crate::apps::client::Answer;
use crate::apps::client::{Fault, RemoteTool};
use crate::apps::config::{self, Wanted, What, is_blank};
use crate::apps::confirm::{self, Language, Question};
use crate::apps::fetch::{about_npm, about_pypi};
use crate::apps::install::{self, Installer, Stage};
use crate::apps::keeper::{Keeper, Plan, Trouble};
use crate::apps::permit::{Desk, Reply, Subject};
use crate::apps::plan::{self, Digests, Homes, Order, overlaps};
use crate::apps::ready::{self, NODE, PYTHON_DOWNLOAD, Runtime};
use crate::apps::secrets::{Vault, is_public};
use crate::apps::turn::{Active, AppTurn, Asking, Failure, TOOL, prepare, visible};
use crate::authority::SessionId;
use crate::engines::chat_ipc::ChatIpcError;
use crate::engines::context_window::Counter;
use crate::engines::http::LocalHttpClient;
use crate::processes::Supervisor;
use crate::projects::diff::{Hunk, diff};
use crate::projects::disk::Root;
use crate::projects::open::root_problem;
use crate::projects::write::Digest;
use crate::storage::StorageState;
use crate::storage::{ConversationWithMessages, Place, Switch};
use crate::ui_text::UiText;

/// La clase de una aplicación encendida, y la de un permiso que dura la conversación.
pub(super) const APP: &str = "app";
/// Carpetas de una aplicación.
const MAX_FOLDERS: usize = 16;
/// Lo que se espera a que se deje de instalar una que se quita.
const LET_GO: Duration = Duration::from_secs(5);
/// Herramientas cuyo tamaño se le pide al motor.
const MAX_COUNTED: usize = 200;

/// Quién enseña la ventana de Windows. En las pruebas, nadie.
type Ask = dyn Fn(&Question, isize) -> bool + Send + Sync;

/// Una instalación en marcha, o que ha fallado.
struct Installing {
    stage: Stage,
    received: u64,
    total: u64,
    cancel: Arc<AtomicBool>,
    error: Option<UiText>,
}

/// Estado gestionado de la app.
pub(crate) struct Apps {
    cards: Cards,
    vault: Vault,
    homes: Homes,
    pub(super) keeper: Keeper,
    digests: Digests,
    /// Lo que se ha entendido de un texto pegado, por su orden.
    found: Mutex<Vec<Wanted>>,
    installing: Mutex<HashMap<String, Installing>>,
    /// Arranques en curso que se pueden dejar.
    opening: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Una ficha se lee, se cambia y se guarda de una vez.
    editing: Mutex<()>,
    /// Las llamadas que esperan permiso.
    desk: Arc<Desk>,
    ask: Box<Ask>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn gone() -> UiText {
    UiText::new("app.error.gone")
}

/// Cómo está una aplicación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AppState {
    Installing,
    /// No se acabó de instalar.
    Unfinished,
    /// Falta confirmarla, o ha cambiado algo desde que se confirmó.
    Unconfirmed,
    /// Una herramienta elegida ya no es la que se miró.
    Changed,
    /// Todavía no se le ha elegido ninguna.
    NoTools,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppsDto {
    /// El interruptor general.
    pub on: bool,
    pub apps: Vec<AppDto>,
    /// Las preparadas que aún no se han añadido.
    pub ready: Vec<ReadyDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppDto {
    pub id: String,
    pub name: String,
    pub ready: Option<Which>,
    pub origin: Origin,
    pub state: AppState,
    /// Por qué no se puede usar ahora.
    pub problem: Option<UiText>,
    pub installing: Option<InstallingDto>,
    pub caged: bool,
    pub internet: bool,
    pub folders: Vec<Folder>,
    /// Necesita al menos una carpeta para servir de algo.
    pub needs_folder: bool,
    pub args: Vec<String>,
    pub variables: Vec<VariableDto>,
    pub tools: Vec<ToolDto>,
    /// La huella de lo que se enseña de sus herramientas: es lo que se acepta.
    pub tools_seen: String,
    pub bytes: u64,
    /// En marcha, y la memoria que usa.
    pub ram_bytes: Option<u64>,
    pub conversations: i64,
    pub projects: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallingDto {
    pub stage: Stage,
    pub received: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariableDto {
    pub name: String,
    /// Ya tiene un valor. Cuál, no se dice.
    pub filled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDto {
    pub name: String,
    /// Lo que dice de sí misma, escrito por su autor.
    pub about: String,
    /// Los datos que pide, como los lee el modelo: ahí también puede decir cosas.
    pub inputs: String,
    pub says_read_only: bool,
    pub chosen: bool,
    /// Viene recomendada.
    pub suggested: bool,
    /// Lo que ocupa, estimado.
    pub tokens: usize,
    pub changed: Option<ToolChangeDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolChangeDto {
    /// Ya no la tiene.
    pub gone: bool,
    pub(crate) hunks: Vec<Hunk>,
}

/// Una de las preparadas, y lo que costaría añadirla.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyDto {
    pub which: Which,
    pub origin: Origin,
    pub publisher: String,
    pub licence: String,
    pub disk_bytes: u64,
    pub internet: bool,
    pub needs_folder: bool,
    pub missing: Option<MissingDto>,
}

/// Lo que además habría que bajar, porque el equipo no lo tiene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingDto {
    pub runtime: Runtime,
    pub download_bytes: u64,
}

/// Una de las que hay en un texto pegado.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundAppDto {
    pub name: String,
    pub problem: Option<UiText>,
    /// Su sitio, para añadirla. `None` si no vale.
    pub index: Option<usize>,
    pub kind: Option<FoundKind>,
    /// El paquete, o el programa.
    pub what: String,
    pub args: Vec<ArgDto>,
    pub variables: Vec<VariableDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FoundKind {
    Npm,
    PyPi,
    Program,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArgDto {
    pub text: String,
    /// Su autor dejó un hueco por rellenar.
    pub blank: bool,
}

/// Lo que se sabe de un paquete antes de instalarlo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AboutAppDto {
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub licence: Option<String>,
    pub retired: bool,
    /// La ruta del programa, si ya está en el equipo.
    pub path: Option<String>,
    pub missing: Option<MissingDto>,
}

/// Qué se añade.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AddAppDto {
    Ready {
        which: Which,
    },
    /// Una de las que hay en el texto pegado, como la ha dejado el usuario.
    Found {
        index: usize,
        name: String,
        args: Vec<String>,
        /// Las claves que ha escrito. Las demás, las del texto.
        #[serde(default)]
        values: BTreeMap<String, String>,
    },
}

/// Un cambio en sus ajustes. Lo que no viene se queda como está.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeAppDto {
    pub name: Option<String>,
    pub caged: Option<bool>,
    pub internet: Option<bool>,
    pub args: Option<Vec<String>>,
    pub variables: Option<Vec<String>>,
}

/// Lo que ocupan las herramientas de una aplicación, contado por el motor en marcha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSizesDto {
    pub tokens: BTreeMap<String, u64>,
    /// Lo que ocupa que haya alguna, sea cual sea: está contado en cada una.
    pub shared: u64,
}

/// Una herramienta escrita para comparar dos versiones suyas.
fn as_text(tool: &RemoteTool) -> String {
    let schema = serde_json::to_string_pretty(&tool.schema).unwrap_or_default();
    format!("{}\n\n{schema}\n", tool.about)
}

/// Lo que se le manda al modelo de una herramienta, para saber cuánto ocupa.
fn definition(tool: &RemoteTool) -> serde_json::Value {
    crate::apps::turn::definition(&tool.name, tool)
}

fn tool_dto(known: &KnownTool, suggested: &[&str]) -> ToolDto {
    let now = match &known.changed {
        Some(Changed::Now(tool)) => tool,
        _ => &known.tool,
    };
    ToolDto {
        name: now.name.clone(),
        about: now.about.clone(),
        inputs: match now.schema["properties"].as_object() {
            Some(all) if all.is_empty() => String::new(),
            _ => serde_json::to_string_pretty(&now.schema).unwrap_or_default(),
        },
        says_read_only: now.says_read_only,
        chosen: known.chosen,
        suggested: suggested.contains(&now.name.as_str()),
        tokens: definition(now).to_string().chars().count().div_ceil(3),
        changed: known.changed.as_ref().map(|changed| ToolChangeDto {
            gone: *changed == Changed::Gone,
            hunks: match changed {
                Changed::Now(tool) => diff(&as_text(&known.tool), &as_text(tool)).hunks,
                Changed::Gone => Vec::new(),
            },
        }),
    }
}

/// La huella de lo que se enseña: si cambia mientras se elige, no vale lo elegido.
fn seen(card: &Card) -> String {
    let all: Vec<String> = card
        .tools
        .iter()
        .map(|known| match &known.changed {
            Some(Changed::Now(tool)) => tool.fingerprint(),
            Some(Changed::Gone) => format!("- {}", known.tool.name),
            None => known.tool.fingerprint(),
        })
        .collect();
    Digest::of(all.join("\n").as_bytes()).to_string()
}

/// Por qué no ha arrancado, dicho al usuario.
pub(super) fn trouble_text(trouble: &Trouble) -> UiText {
    let code = match trouble {
        Trouble::Off => "app.trouble.off",
        Trouble::Changed => "app.trouble.changed",
        Trouble::Stale => "app.error.changedMeanwhile",
        Trouble::NotStarted(error) => {
            return UiText::new("app.trouble.notStarted").ui("reason", error.text());
        }
        Trouble::Fault(fault) => match fault {
            Fault::Silent => "app.trouble.silent",
            Fault::Died => "app.trouble.died",
            Fault::Cancelled => "app.trouble.cancelled",
            Fault::TooLong => "app.trouble.tooLong",
            Fault::Version => "app.trouble.version",
            Fault::Nonsense => "app.trouble.nonsense",
            Fault::Refused(why) => {
                return UiText::new("app.trouble.refused").text("reason", why.clone());
            }
        },
    };
    UiText::new(code)
}

/// Un programa por su nombre, donde Windows lo buscaría. Los guiones no: van por una
/// consola. Los de la tienda de Microsoft son un aviso, no el programa. Y ninguno que esté
/// en otro equipo.
fn which(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        let is_program = path
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("exe"));
        return (is_program && plan::is_local(path) && path.is_file()).then(|| path.to_path_buf());
    }
    if name.contains(['\\', '/']) {
        return None;
    }
    let file = if name.to_lowercase().ends_with(".exe") {
        name.to_string()
    } else {
        format!("{name}.exe")
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|folder| {
            plan::is_local(folder) && !folder.to_string_lossy().contains("WindowsApps")
        })
        .map(|folder| folder.join(&file))
        .find(|path| path.is_file())
}

/// Lo que se baja para tenerlo.
pub(super) fn download_bytes(runtime: Runtime) -> u64 {
    match runtime {
        Runtime::Node => NODE.bytes,
        Runtime::Python => PYTHON_DOWNLOAD,
    }
}

fn missing(homes: &Homes, runtime: Option<Runtime>) -> Option<MissingDto> {
    let runtime = runtime?;
    (!install::has(homes, runtime)).then(|| MissingDto {
        runtime,
        download_bytes: download_bytes(runtime),
    })
}

impl Apps {
    /// `cards`: donde van las fichas y las claves. Cierra todas si el interruptor
    /// general se quedó apagado.
    pub(crate) fn new(cards: PathBuf, homes: Homes) -> Self {
        Self::asking(cards, homes, Box::new(confirm::ask))
    }

    /// Con otra manera de preguntar. Las pruebas van siempre por aquí: el binario de
    /// pruebas no arranca si enlaza la ventana de Windows (le falta su manifiesto).
    pub(super) fn asking(cards: PathBuf, homes: Homes, ask: Box<Ask>) -> Self {
        let apps = Self {
            vault: Vault::new(cards.join("claves.bin")),
            cards: Cards::new(cards),
            homes,
            keeper: Keeper::default(),
            digests: Digests::default(),
            found: Mutex::default(),
            installing: Mutex::default(),
            opening: Mutex::default(),
            editing: Mutex::default(),
            desk: Arc::default(),
            ask,
        };
        apps.keeper.switch(apps.cards.are_on());
        apps
    }

    pub(super) fn card(&self, id: &str) -> Result<Card, UiText> {
        self.cards.get(id).ok_or_else(gone)
    }

    pub(super) fn homes(&self) -> &Homes {
        &self.homes
    }

    pub(super) fn all_cards(&self) -> Vec<Card> {
        self.cards.all()
    }

    /// Donde esperan las llamadas a que el usuario conteste.
    pub(super) fn desk(&self) -> &Arc<Desk> {
        &self.desk
    }

    /// Cambia una ficha.
    fn edit<T>(
        &self,
        id: &str,
        work: impl FnOnce(&mut Card) -> Result<T, UiText>,
    ) -> Result<T, UiText> {
        let _turn = locked(&self.editing);
        let mut card = self.card(id)?;
        let done = work(&mut card)?;
        self.cards.save(&card)?;
        Ok(done)
    }

    /// Su orden de arranque. `fresh`: se vuelve a leer el programa, para arrancarlo; si
    /// no, vale lo que ya se sabía si no ha cambiado de tamaño ni de fecha.
    fn order(&self, card: &Card, fresh: bool) -> Result<Order, UiText> {
        let node = install::node(&self.homes);
        let mut order = plan::order(&self.homes, card, node.as_deref(), &|path| {
            self.digests.of(path, fresh)
        })?;
        // Una dirección dice adónde irán las claves: se enseña, y es parte de lo confirmado.
        let values = self.vault.of(&card.id).unwrap_or_default();
        let mut shown = false;
        for name in &mut order.variables {
            if let Some(value) = values.get(name).filter(|value| is_address(value)) {
                *name = format!("{name} = {value}");
                shown = true;
            }
        }
        if shown {
            let all = format!("{}\n{}", order.fingerprint, order.variables.join("\n"));
            order.fingerprint = Digest::of(all.as_bytes()).to_string();
        }
        Ok(order)
    }

    /// Que ninguna pueda cambiar el código de otra: decidiría lo que hace, y la otra quizá
    /// va sin encerrar.
    fn check_code(&self, card: &Card) -> Result<(), UiText> {
        let changes = |card: &Card| -> Vec<String> {
            let folders = card.folders.iter().filter(|_| card.caged);
            let changes = folders.filter(|folder| folder.access == Access::Change);
            changes.map(|folder| folder.path.clone()).collect()
        };
        let clash = |writer: &Card, other: &Card| {
            let code = plan::code_of(other);
            changes(writer).into_iter().find(|folder| {
                code.iter()
                    .any(|place| overlaps(folder, &place.to_string_lossy()))
            })
        };
        for other in self.cards.all().iter().filter(|other| other.id != card.id) {
            if let Some(folder) = clash(card, other).or_else(|| clash(other, card)) {
                return Err(UiText::new("app.error.changesCode")
                    .text("name", other.name.clone())
                    .text("folder", folder));
            }
        }
        Ok(())
    }

    /// Lo que hace falta para arrancarla, si el usuario confirmó exactamente eso. Quien
    /// llama tiene sujetas las fichas (`editing`): mientras se le dan los permisos de sus
    /// carpetas, nadie se los quita.
    fn ready_plan(&self, card: &Card) -> Result<Plan, UiText> {
        // Si ya está en marcha, lo que corre es lo que se leyó al arrancarla.
        let order = self.order(card, !self.keeper.is_open(&card.id))?;
        if card.confirmed.as_ref() != Some(&order.fingerprint) {
            return Err(UiText::new("app.error.unconfirmed"));
        }
        // Lo que se le dejó leer por una orden anterior y en esta ya no está.
        if card.granted != order.reads {
            for folder in card.granted.iter().filter(|old| !order.reads.contains(old)) {
                plan::withdraw(&self.homes, &card.id, folder)?;
            }
            self.cards.save(&Card {
                granted: order.reads.clone(),
                ..card.clone()
            })?;
        }
        let (cards, asked) = (self.cards.clone(), card.clone());
        let still = move || {
            cards
                .get(&asked.id)
                .is_some_and(|now| now.starts_like(&asked))
        };
        let values = self.vault.of(&card.id)?;
        plan::plan(&self.homes, card, order, &values, Arc::new(still))
    }

    /// Cómo está, y por qué no se puede usar si es que no.
    pub(super) fn state(&self, card: &Card) -> (AppState, Option<UiText>) {
        if let Some(work) = locked(&self.installing).get(&card.id) {
            return match &work.error {
                Some(error) => (AppState::Unfinished, Some(error.clone())),
                None => (AppState::Installing, None),
            };
        }
        if card.start.is_none() {
            return (AppState::Unfinished, None);
        }
        let order = match self.order(card, false) {
            Ok(order) => order,
            Err(problem) => return (AppState::Unconfirmed, Some(problem)),
        };
        if card.confirmed.as_ref() != Some(&order.fingerprint) {
            return (AppState::Unconfirmed, None);
        }
        if card.has_changed() {
            return (AppState::Changed, None);
        }
        if card.usable().next().is_none() {
            return (AppState::NoTools, None);
        }
        (AppState::Ready, None)
    }

    fn dto(&self, storage: &StorageState, card: Card) -> Result<AppDto, UiText> {
        let (state, problem) = self.state(&card);
        let ready = card.ready.map(ready::find);
        let suggested = ready.map_or(&[][..], |ready| ready.tools);
        let values = self.vault.of(&card.id).unwrap_or_default();
        let (conversations, projects) = storage
            .switched_places(APP, &card.id)
            .map_err(|error| unavailable(&error.code))?;
        let installing = locked(&self.installing).get(&card.id).and_then(|work| {
            work.error.is_none().then_some(InstallingDto {
                stage: work.stage,
                received: work.received,
                total: work.total,
            })
        });
        Ok(AppDto {
            state,
            problem,
            installing,
            tools: card
                .tools
                .iter()
                .map(|known| tool_dto(known, suggested))
                .collect(),
            tools_seen: seen(&card),
            needs_folder: ready.is_some_and(|ready| ready.folder),
            variables: card
                .variables
                .iter()
                .map(|name| VariableDto {
                    filled: values.get(name).is_some_and(|value| !value.is_empty()),
                    name: name.clone(),
                })
                .collect(),
            ram_bytes: None,
            conversations,
            projects,
            id: card.id,
            name: card.name,
            ready: card.ready,
            origin: card.origin,
            caged: card.caged,
            internet: card.internet,
            folders: card.folders,
            args: card.args,
            bytes: card.bytes,
        })
    }

    fn list(&self, storage: &StorageState) -> Result<AppsDto, UiText> {
        let cards = self.cards.all();
        let added: Vec<Which> = cards.iter().filter_map(|card| card.ready).collect();
        let open = self.keeper.open();
        let mut apps = cards
            .into_iter()
            .map(|card| self.dto(storage, card))
            .collect::<Result<Vec<_>, _>>()?;
        for app in &mut apps {
            let live = open.iter().find(|open| open.id == app.id);
            app.ram_bytes = live.map(|open| open.ram_bytes);
        }
        Ok(AppsDto {
            on: self.cards.are_on(),
            apps,
            ready: ready::ALL
                .iter()
                .filter(|ready| !added.contains(&ready.which))
                .map(|ready| ReadyDto {
                    which: ready.which,
                    origin: origin_of(ready),
                    publisher: ready.publisher.to_string(),
                    licence: ready.licence.to_string(),
                    disk_bytes: ready.disk,
                    internet: ready.internet,
                    needs_folder: ready.folder,
                    missing: missing(&self.homes, ready.runtime),
                })
                .collect(),
        })
    }

    /// El interruptor general.
    fn switch_all(&self, on: bool) -> Result<(), UiText> {
        // Primero se cierran: si no se pudiera guardar, mejor apagadas.
        self.keeper.switch(on);
        self.cards.switch(on)
    }

    // --- Añadir -------------------------------------------------------------------

    fn show(&self, found: config::Found) -> Vec<FoundAppDto> {
        let mut kept = Vec::new();
        let shown = found
            .into_iter()
            .map(|(name, wanted)| match wanted {
                Err(problem) => FoundAppDto {
                    name,
                    problem: Some(problem),
                    index: None,
                    kind: None,
                    what: String::new(),
                    args: Vec::new(),
                    variables: Vec::new(),
                },
                Ok(wanted) => {
                    let (kind, what) = match &wanted.what {
                        What::Npm { package, .. } => (FoundKind::Npm, package.clone()),
                        What::PyPi { package, .. } => (FoundKind::PyPi, package.clone()),
                        What::Program(program) => (FoundKind::Program, program.clone()),
                        What::Node => (FoundKind::Program, "node".to_string()),
                    };
                    let shown = FoundAppDto {
                        name: wanted.name.clone(),
                        problem: None,
                        index: Some(kept.len()),
                        kind: Some(kind),
                        what,
                        args: wanted
                            .args
                            .iter()
                            .map(|arg| ArgDto {
                                blank: is_blank(arg),
                                text: arg.clone(),
                            })
                            .collect(),
                        variables: wanted
                            .variables
                            .iter()
                            .map(|(name, value)| VariableDto {
                                name: name.clone(),
                                filled: !is_blank(value),
                            })
                            .collect(),
                    };
                    kept.push(wanted);
                    shown
                }
            })
            .collect();
        *locked(&self.found) = kept;
        shown
    }

    fn wanted(&self, index: usize) -> Result<Wanted, UiText> {
        locked(&self.found).get(index).cloned().ok_or_else(gone)
    }

    /// Qué dice su página de un paquete, o dónde está un programa.
    fn about(&self, index: usize) -> Result<AboutAppDto, UiText> {
        let wanted = self.wanted(index)?;
        let (about, runtime) = match &wanted.what {
            What::Npm {
                package, wanted, ..
            } => (about_npm(package, wanted.as_deref())?, Runtime::Node),
            What::PyPi {
                package, wanted, ..
            } => (about_pypi(package, wanted.as_deref())?, Runtime::Python),
            What::Node => {
                return Ok(AboutAppDto {
                    version: None,
                    publisher: None,
                    licence: None,
                    retired: false,
                    path: None,
                    missing: missing(&self.homes, Some(Runtime::Node)),
                });
            }
            What::Program(name) => {
                let path = which(name).ok_or_else(|| no_program(name))?;
                return Ok(AboutAppDto {
                    version: None,
                    publisher: None,
                    licence: None,
                    retired: false,
                    path: Some(path.to_string_lossy().into_owned()),
                    missing: None,
                });
            }
        };
        Ok(AboutAppDto {
            version: Some(about.version),
            publisher: about.publisher,
            licence: about.licence,
            retired: about.retired,
            path: None,
            missing: missing(&self.homes, Some(runtime)),
        })
    }

    /// Crea su ficha. Si no tiene con qué arrancar, hay que instalarla.
    fn add(&self, input: AddAppDto) -> Result<Card, UiText> {
        let _turn = locked(&self.editing);
        let make = |name: &str, origin: Origin| -> Result<Card, UiText> {
            let id = self.cards.free_id(name)?;
            Ok(Card::new(id, name.to_string(), origin, now_ms()))
        };
        let (card, values) =
            match input {
                AddAppDto::Ready { which } => {
                    let ready = ready::find(which);
                    if self
                        .cards
                        .all()
                        .iter()
                        .any(|card| card.ready == Some(which))
                    {
                        return Err(UiText::new("app.error.already"));
                    }
                    let name = match which {
                        Which::Documents => "Documentos",
                        Which::Internet => "Internet",
                        Which::Context7 => "Context7",
                    };
                    let mut card = make(name, origin_of(ready))?;
                    card.ready = Some(which);
                    card.internet = ready.internet;
                    card.args = ready.args.iter().map(ToString::to_string).collect();
                    (card, BTreeMap::new())
                }
                AddAppDto::Found {
                    index,
                    name,
                    args,
                    values,
                } => {
                    let wanted = self.wanted(index)?;
                    // El nombre y los argumentos pueden venir cambiados: se miran otra vez.
                    let name = config::clean_name(&name);
                    config::check(&args, &wanted.variables)?;
                    if args.iter().any(|arg| is_blank(arg)) {
                        return Err(UiText::new("app.error.blank"));
                    }
                    let (origin, start, command) = match &wanted.what {
                        What::Npm {
                            package,
                            wanted,
                            command,
                        } => {
                            let version = about_npm(package, wanted.as_deref())?.version;
                            let package = package.clone();
                            (Origin::Npm { package, version }, None, command.clone())
                        }
                        What::PyPi {
                            package,
                            wanted,
                            command,
                        } => {
                            let version = about_pypi(package, wanted.as_deref())?.version;
                            let package = package.clone();
                            (Origin::PyPi { package, version }, None, command.clone())
                        }
                        What::Node => (Origin::Here, Some(Start::Node { entry: None }), None),
                        What::Program(program) => {
                            let path = which(program).ok_or_else(|| no_program(program))?;
                            let path = path.to_string_lossy().into_owned();
                            (Origin::Here, Some(Start::Program { path }), None)
                        }
                    };
                    let mut card = make(&name, origin)?;
                    card.start = start;
                    card.command = command;
                    card.folders = self.named_folders(&args);
                    card.args = args;
                    card.variables = wanted
                        .variables
                        .iter()
                        .map(|(name, _)| name.clone())
                        .collect();
                    let written = wanted
                        .variables
                        .into_iter()
                        .filter(|(_, value)| !is_blank(value));
                    let mut all: BTreeMap<String, String> = written.collect();
                    all.extend(values.into_iter().filter(|(name, value)| {
                        card.variables.contains(name) && !value.is_empty()
                    }));
                    (card, all)
                }
            };
        for (name, value) in &values {
            self.vault.set(&card.id, name, Some(value))?;
        }
        self.cards.save(&card)?;
        Ok(card)
    }

    /// Las carpetas que nombra en sus argumentos: son las que va a querer ver. Solo
    /// leer, y el usuario las ve antes de arrancarla.
    fn named_folders(&self, args: &[String]) -> Vec<Folder> {
        let mut folders: Vec<Folder> = Vec::new();
        for arg in args {
            let path = arg.rsplit_once('=').map_or(arg.as_str(), |(_, path)| path);
            if !plan::is_local(Path::new(path)) || !Path::new(path).is_dir() {
                continue;
            }
            let Ok(root) = Root::open(Path::new(path), &self.homes.places) else {
                continue;
            };
            let path = root.path();
            if folders.len() < MAX_FOLDERS && !folders.iter().any(|one| overlaps(&one.path, &path))
            {
                folders.push(Folder {
                    path,
                    access: Access::Read,
                });
            }
        }
        folders
    }

    /// Apunta que se va a instalar, antes de que empiece el otro hilo. `false` si ya se
    /// está instalando.
    fn reserve(&self, id: &str) -> bool {
        let mut installing = locked(&self.installing);
        if installing.get(id).is_some_and(|work| work.error.is_none()) {
            return false;
        }
        let work = Installing {
            stage: Stage::Package,
            received: 0,
            total: 0,
            cancel: Arc::default(),
            error: None,
        };
        installing.insert(id.to_string(), work);
        true
    }

    /// Instala en este hilo lo que se ha apuntado ([`Apps::reserve`]), contando cómo va. Al
    /// acabar, bien o mal, queda dicho ahí.
    fn install(&self, id: &str) {
        let Some(cancel) = locked(&self.installing)
            .get(id)
            .map(|work| Arc::clone(&work.cancel))
        else {
            return;
        };
        let tell = |stage: Stage, received: u64, total: u64| {
            if let Some(work) = locked(&self.installing).get_mut(id) {
                (work.stage, work.received, work.total) = (stage, received, total);
            }
        };
        let done = self.card(id).and_then(|mut card| {
            let installer = Installer {
                homes: &self.homes,
                tell: &tell,
                cancel,
            };
            installer.run(&mut card)?;
            self.edit(id, |now| {
                now.start = card.start;
                now.bytes = card.bytes;
                now.confirmed = None;
                Ok(())
            })
        });
        let mut installing = locked(&self.installing);
        match done {
            Ok(()) => {
                installing.remove(id);
            }
            Err(error) => {
                if let Some(work) = installing.get_mut(id) {
                    work.error = Some(error);
                }
            }
        }
    }

    fn cancel_install(&self, id: &str) {
        if let Some(work) = locked(&self.installing).get(id) {
            work.cancel.store(true, Ordering::Relaxed);
        }
    }

    // --- Ajustar ------------------------------------------------------------------

    fn change(&self, id: &str, change: ChangeAppDto) -> Result<(), UiText> {
        let restarts = change.caged.is_some()
            || change.internet.is_some()
            || change.args.is_some()
            || change.variables.is_some();
        self.edit(id, |card| {
            if let Some(name) = change.name {
                let name = config::clean_name(&name);
                if name.is_empty() {
                    return Err(UiText::new("app.error.noName"));
                }
                card.name = name;
            }
            card.caged = change.caged.unwrap_or(card.caged);
            card.internet = change.internet.unwrap_or(card.internet);
            if let Some(args) = change.args {
                config::check(&args, &[])?;
                card.args = args;
            }
            if let Some(names) = change.variables {
                names.iter().try_for_each(|name| config::variable(name))?;
                for name in card.variables.iter().filter(|name| !names.contains(name)) {
                    self.vault.set(id, name, None)?;
                }
                card.variables = names;
            }
            Ok(())
        })?;
        if restarts {
            self.keeper.close(id);
        }
        Ok(())
    }

    fn set_key(&self, id: &str, name: &str, value: Option<&str>) -> Result<(), UiText> {
        if !self.card(id)?.variables.iter().any(|known| known == name) {
            return Err(gone());
        }
        let value = value.filter(|value| !value.is_empty());
        self.edit(id, |card| {
            card.keys += 1;
            self.vault.set(id, name, value)
        })?;
        self.keeper.close(id);
        Ok(())
    }

    fn add_folder(&self, id: &str, chosen: &Path, access: Access) -> Result<(), UiText> {
        let root = Root::open(chosen, &self.homes.places).map_err(root_problem)?;
        let path = root.path();
        self.edit(id, |card| {
            if card.folders.len() >= MAX_FOLDERS {
                return Err(UiText::new("app.error.manyFolders").int("limit", MAX_FOLDERS));
            }
            if let Some(other) = card.folders.iter().find(|one| overlaps(&one.path, &path)) {
                return Err(
                    UiText::new("app.error.folderInside").text("folder", other.path.clone())
                );
            }
            card.folders.push(Folder { path, access });
            Ok(())
        })?;
        self.keeper.close(id);
        Ok(())
    }

    /// Cambia para qué tiene una carpeta, o se la quita con `None`. Quitársela es en el
    /// acto.
    fn set_folder(&self, id: &str, path: &str, access: Option<Access>) -> Result<(), UiText> {
        // Antes, para que no tenga nada abierto; y después, por si una llamada la ha vuelto
        // a arrancar entre tanto.
        self.keeper.close(id);
        self.edit(id, |card| {
            let at = card.folders.iter().position(|one| one.path == path);
            let at = at.ok_or_else(gone)?;
            match access {
                Some(access) => card.folders[at].access = access,
                None => {
                    card.folders.remove(at);
                }
            }
            // También si solo cambia para qué: a lo que se trajo a la carpeta se le dio
            // permiso aparte, y seguiría con el de antes. Se le vuelve a dar al arrancar.
            plan::withdraw(&self.homes, id, path)
        })?;
        self.keeper.close(id);
        Ok(())
    }

    // --- Confirmar, arrancar y elegir ----------------------------------------------

    /// La arranca para ver qué sabe hacer. Si el usuario no ha confirmado exactamente
    /// esa orden, lo pregunta antes en una ventana de Windows. `false` = ha dicho que no.
    fn open(&self, id: &str, language: Language, parent: isize) -> Result<bool, UiText> {
        let card = self.card(id)?;
        if !self.cards.are_on() {
            return Err(trouble_text(&Trouble::Off));
        }
        if card.ready.is_some_and(|which| ready::find(which).folder) && card.folders.is_empty() {
            return Err(UiText::new("app.error.needsFolder"));
        }
        self.check_code(&card)?;
        let order = self.order(&card, true)?;
        if card.confirmed.as_ref() != Some(&order.fingerprint) {
            let question = confirm::question(&card, &order, language)?;
            if !(self.ask)(&question, parent) {
                return Ok(false);
            }
            // Mientras la ventana estaba abierta ha podido cambiar el programa, o la
            // ficha: vale lo que ha leído el usuario y nada más.
            let now = self.order(&self.card(id)?, true)?;
            if now.fingerprint != order.fingerprint {
                return Err(UiText::new("app.error.changedMeanwhile"));
            }
            self.edit(id, |card| {
                card.confirmed = Some(order.fingerprint.clone());
                Ok(())
            })?;
        }
        // De cero: que se vea lo que hace ahora.
        self.keeper.close(id);
        self.keeper.forget_log(id);
        let plan = {
            let _turn = locked(&self.editing);
            self.ready_plan(&self.card(id)?)?
        };
        let cancel = Arc::new(AtomicBool::new(false));
        locked(&self.opening).insert(id.to_string(), Arc::clone(&cancel));
        let looked = self.keeper.look(&plan, &cancel);
        locked(&self.opening).remove(id);
        let (tools, era) = looked.map_err(|trouble| trouble_text(&trouble))?;
        self.edit(id, |card| {
            card.era = Some(era);
            card.meet(&tools);
            Ok(())
        })?;
        Ok(true)
    }

    /// Deja de arrancarla, o la cierra si estaba en marcha.
    fn stop(&self, id: &str) {
        if let Some(cancel) = locked(&self.opening).get(id) {
            cancel.store(true, Ordering::Relaxed);
        }
        self.keeper.close(id);
    }

    /// El usuario las ha mirado y elige estas. `shown`: la huella de lo que tenía
    /// delante.
    fn choose(&self, id: &str, names: &[String], shown: &str) -> Result<(), UiText> {
        self.edit(id, |card| {
            if seen(card) != shown {
                return Err(UiText::new("app.error.changedMeanwhile"));
            }
            card.choose(names);
            Ok(())
        })
    }

    /// Apunta que una herramienta ya no es la que se miró, y la que haya ahora.
    pub(super) fn note_changes(&self, id: &str, tools: &[RemoteTool]) {
        let _ = self.edit(id, |card| {
            card.meet(tools);
            Ok(())
        });
    }

    /// La quita del todo: la cierra, devuelve los permisos de sus carpetas y borra lo
    /// instalado, sus claves y su ficha.
    fn remove(&self, id: &str) -> Result<(), UiText> {
        self.cancel_install(id);
        self.stop(id);
        // Al que la instala se le deja acabar: si no, seguiría escribiendo lo que se borra.
        let end = Instant::now() + LET_GO;
        let installing = || {
            locked(&self.installing)
                .get(id)
                .is_some_and(|work| work.error.is_none())
        };
        while installing() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        // Con las fichas sujetas ninguna llamada la vuelve a arrancar.
        let _turn = locked(&self.editing);
        let card = self.card(id)?;
        self.keeper.close(id);
        for folder in &card.folders {
            plan::withdraw(&self.homes, id, &folder.path)?;
        }
        for folder in &card.granted {
            plan::withdraw(&self.homes, id, folder)?;
        }
        install::clear(&self.homes, id)?;
        Cage::delete(&self.homes.container(id));
        self.vault.forget(id)?;
        self.cards.remove(id)?;
        self.keeper.close(id);
        self.keeper.forget_log(id);
        locked(&self.installing).remove(id);
        install::sweep(&self.homes, &self.cards.all());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// En un turno (fase 2c)
// ---------------------------------------------------------------------------

/// Lo que la interfaz dice de las aplicaciones en una pregunta.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TurnAppsDto {
    /// Las que se encendieron antes de que existiera la conversación.
    pub switch_on: Vec<String>,
    /// La que el usuario ha elegido para esta pregunta.
    pub call: Option<String>,
}

/// De quién es el turno y con qué modelo.
pub(super) struct AppFacts {
    pub conversation: String,
    /// Es de un proyecto de Programar.
    pub in_project: bool,
    pub context: u64,
    /// La conversación ya ha leído algo que no ha escrito el usuario.
    pub has_read: bool,
}

/// ¿Ha leído ya algo el modelo en esta conversación? Archivos adjuntos, un proyecto, los
/// de una habilidad o lo que contestó una aplicación.
pub(super) fn has_read(conversation: &ConversationWithMessages, now: Option<&str>) -> bool {
    let attached = |text: &str| {
        ["Archivo adjunto: ", "Attached file: "]
            .iter()
            .any(|mark| text.starts_with(mark) || text.contains(&format!("\n\n{mark}")))
    };
    now.is_some_and(attached)
        || !conversation.attachments.is_empty()
        || conversation
            .messages
            .iter()
            .any(|message| attached(&message.content))
        || conversation.steps.values().flatten().any(|step| {
            step.status == "done" && step.source == "project"
                || step.tool == "read_skill_file"
                || crate::apps::turn::was_read(step)
        })
}

/// La huella con la que se enciende una: cuál es, y no otra que se llame igual después.
fn stamp(card: &Card) -> String {
    card.added_at_ms.to_string()
}

const NOT_READY: &str =
    "la aplicación no está lista: el usuario tiene que mirarla en «Aplicaciones».";

/// Por qué no ha podido ser, para el paso y para el modelo.
fn failure(trouble: &Trouble) -> Failure {
    let (code, text) = match trouble {
        Trouble::Off => ("appOff", "el usuario ha apagado las aplicaciones."),
        Trouble::Changed => (
            "appChanged",
            "esa herramienta ha cambiado desde que el usuario la miró, y está apagada hasta que \
             la mire. Dilo y sigue sin ella.",
        ),
        Trouble::Stale => ("appNotReady", NOT_READY),
        Trouble::NotStarted(_) => ("appNotStarted", "la aplicación no ha podido arrancar."),
        Trouble::Fault(fault) => match fault {
            Fault::Silent => ("appSilent", "la aplicación no ha contestado a tiempo."),
            Fault::Died => ("appDied", "la aplicación se ha cerrado a mitad."),
            Fault::Cancelled => ("stopped", "lo ha detenido el usuario."),
            Fault::TooLong => (
                "appTooLong",
                "la aplicación ha contestado algo demasiado largo. Pide algo más concreto.",
            ),
            Fault::Version | Fault::Nonsense => (
                "appNonsense",
                "no se entiende lo que contesta la aplicación.",
            ),
            // Solo al saludar: a lo que se le pide contesta como a todo.
            Fault::Refused(_) => ("appNotStarted", "la aplicación no ha podido arrancar."),
        },
    };
    Failure {
        code,
        text: text.to_string(),
    }
}

impl Apps {
    /// Las encendidas en una conversación. En Programar no se encienden: se eligen en cada
    /// pregunta.
    fn on_in(&self, storage: &StorageState, conversation: &str) -> Result<Vec<Card>, ChatIpcError> {
        let place = Place::Conversation(conversation.to_string());
        let switches = storage
            .switches(&place)
            .map_err(super::ipc::storage_error)?;
        Ok(switches
            .iter()
            .filter(|switch| switch.kind == APP)
            .filter_map(|switch| {
                let card = self.cards.get(&switch.name)?;
                (stamp(&card) == switch.fingerprint).then_some(card)
            })
            .collect())
    }

    /// Con una herramienta que ha cambiado, las demás siguen valiendo.
    fn can_be_used(&self, card: &Card) -> bool {
        matches!(self.state(card).0, AppState::Ready | AppState::Changed)
            && card.usable().next().is_some()
    }

    fn switch_on(
        &self,
        runtime: &ProtectedWorkspace,
        session: &SessionId,
        place: &Place,
        id: &str,
    ) -> Result<(), UiText> {
        let card = self.card(id)?;
        if !self.can_be_used(&card) {
            return Err(UiText::new("app.error.notReady"));
        }
        let switch = Switch {
            kind: APP.to_string(),
            name: card.id.clone(),
            fingerprint: stamp(&card),
        };
        runtime
            .guarded()
            .switch_on(session, place, &switch)
            .map_err(|error| unavailable(&error.code()))
    }

    /// La apaga en una conversación, y con ella lo que se permitió ahí: es la forma de
    /// retirarlo.
    fn switch_off(
        &self,
        runtime: &ProtectedWorkspace,
        session: &SessionId,
        place: &Place,
        id: &str,
    ) -> Result<(), UiText> {
        let off = |kind: &str, name: &str| {
            let done = runtime.guarded().switch_off(session, place, kind, name);
            done.map_err(|error| unavailable(&error.code()))
        };
        off(APP, id)?;
        let on = runtime.storage().switches(place);
        on.map_err(|error| unavailable(&error.code))?
            .iter()
            .filter(|on| on.kind == TOOL && on.name.split('/').next() == Some(id))
            .try_for_each(|on| off(TOOL, &on.name))
    }

    /// Lo que añaden a una pregunta. `None` = nada, y el turno es el de siempre.
    ///
    /// **En el Chat** van las encendidas: el modelo las usa si hacen falta y las deja en
    /// paz si no (ninguna de más en 140 preguntas). **En Programar**, solo la que el
    /// usuario elige para esa pregunta: con ellas siempre a mano, gpt-oss encontraba 23 de
    /// 30 fallos plantados en vez de 28, y tardaba el doble (2026-12-23).
    pub(super) fn turn(
        self: &Arc<Self>,
        runtime: &Arc<ProtectedWorkspace>,
        session: &SessionId,
        facts: &AppFacts,
        asked: &TurnAppsDto,
        taken: Vec<String>,
    ) -> Result<Option<AppTurn>, ChatIpcError> {
        let storage = runtime.storage();
        let not_ready =
            |id: &str| ChatIpcError::new("appNotReady", format!("«{id}» no se puede usar ahora."));
        let called = asked.call.as_deref();
        let on = if facts.in_project {
            let card = called.map(|id| self.card(id).map_err(|_| not_ready(id)));
            card.transpose()?.into_iter().collect()
        } else {
            let place = Place::Conversation(facts.conversation.clone());
            for id in asked.switch_on.iter().map(String::as_str).chain(called) {
                self.switch_on(runtime, session, &place, id)
                    .map_err(|_| not_ready(id))?;
            }
            self.on_in(storage, &facts.conversation)?
        };
        if on.is_empty() {
            return Ok(None);
        }
        if !self.cards.are_on() {
            return match called {
                Some(_) => Err(ChatIpcError::new(
                    "appsOff",
                    "Las aplicaciones están apagadas.",
                )),
                None => Ok(None),
            };
        }
        let mut active = Vec::new();
        for card in on {
            // La que no está lista no estorba a las demás; si es la elegida, hay que
            // decirlo antes de enviar nada.
            if self.can_be_used(&card) {
                active.push(self.active(card));
            } else if called == Some(card.id.as_str()) {
                return Err(not_ready(&card.id));
            }
        }
        let asking = Asking {
            desk: Arc::clone(&self.desk),
            conversation: facts.conversation.clone(),
            allowed: {
                let runtime = Arc::clone(runtime);
                Arc::new(move |subject| is_allowed(runtime.storage(), subject))
            },
            has_read: Arc::new(AtomicBool::new(facts.has_read)),
        };
        Ok(prepare(
            active,
            called,
            facts.in_project,
            facts.context,
            &asking,
            taken.into_iter(),
        ))
    }

    fn active(self: &Arc<Self>, card: Card) -> Active {
        let apps = Arc::clone(self);
        let (tools, can_send) = (card.usable().cloned().collect(), card.can_send());
        Active {
            id: card.id.clone(),
            name: card.name.clone(),
            caged: card.caged,
            can_send,
            folders: if card.caged {
                card.folders.clone()
            } else {
                Vec::new()
            },
            order: card.confirmed.clone().unwrap_or_default(),
            tools,
            call: Arc::new(move |tool, args, cancel| apps.use_tool(&card, tool, args, cancel)),
        }
    }

    /// Con qué arrancarla para una llamada, si sigue como cuando se hizo la pregunta. El
    /// permiso ha podido esperar mucho: lo que el usuario le haya quitado entre tanto está
    /// quitado.
    fn plan_for(&self, asked: &Card, tool: &RemoteTool) -> Result<Plan, UiText> {
        let _turn = locked(&self.editing);
        let card = self.card(&asked.id)?;
        let mut chosen = card.tools.iter().filter(|known| known.chosen);
        if !card.starts_like(asked) || !chosen.any(|known| known.tool.name == tool.name) {
            return Err(UiText::new("app.error.changedMeanwhile"));
        }
        let plan = self.ready_plan(&card)?;
        plan::mend_quickly(&self.homes, &card);
        Ok(plan)
    }

    fn use_tool(
        &self,
        card: &Card,
        tool: &RemoteTool,
        args: &serde_json::Value,
        cancel: &AtomicBool,
    ) -> Result<Answer, Failure> {
        let plan = self.plan_for(card, tool).map_err(|problem| {
            let why = format!("(No se ha arrancado: {problem})");
            self.keeper.note(&card.id, &why);
            Failure {
                code: "appNotReady",
                text: NOT_READY.to_string(),
            }
        })?;
        let done = self
            .keeper
            .call(&plan, &tool.name, &tool.fingerprint(), args, cancel);
        match done {
            Ok(answer) => Ok(Answer {
                // Primero, lo que no se ve: partida por algo así, una clave no se reconoce.
                text: crate::apps::hide(&visible(&answer.text), &plan.secrets),
                ..answer
            }),
            Err(trouble) => {
                if trouble == Trouble::Changed
                    && let Ok((tools, _)) = self.keeper.look(&plan, cancel)
                {
                    self.note_changes(&card.id, &tools);
                }
                let mut failure = failure(&trouble);
                failure.text = crate::apps::hide(&failure.text, &plan.secrets);
                Err(failure)
            }
        }
    }

    /// El usuario contesta a una llamada que espera.
    fn permit(
        &self,
        runtime: &ProtectedWorkspace,
        session: &SessionId,
        call: &str,
        reply: Reply,
    ) -> Result<(), UiText> {
        // Primero se apunta: si no se pudiera, que no crea que lo ha permitido.
        if reply == Reply::Conversation
            && let Some(subject) = self.desk.lasting(call)
        {
            let switch = Switch {
                kind: subject.kind.to_string(),
                name: subject.tool,
                fingerprint: subject.fingerprint,
            };
            runtime
                .guarded()
                .switch_on(session, &subject.place, &switch)
                .map_err(|error| unavailable(&error.code()))?;
        }
        let answered = self.desk.answer(call, reply);
        answered.map(drop).ok_or(UiText::new("app.error.tooLate"))
    }
}

/// ¿Lo permitió el usuario para siempre ahí, siendo lo mismo?
pub(super) fn is_allowed(storage: &StorageState, subject: &Subject) -> bool {
    storage.switches(&subject.place).is_ok_and(|switches| {
        switches.iter().any(|switch| {
            switch.kind == subject.kind
                && switch.name == subject.tool
                && switch.fingerprint == subject.fingerprint
        })
    })
}

/// ¿Es una dirección que se puede enseñar?
fn is_address(value: &str) -> bool {
    value.contains("://") && is_public(value)
}

/// De dónde sale una de las preparadas.
fn origin_of(ready: &ready::Ready) -> Origin {
    let (package, version) = (ready.package.to_string(), ready.version.to_string());
    match ready.runtime {
        Some(Runtime::Python) => Origin::PyPi { package, version },
        _ => Origin::Npm { package, version },
    }
}

fn no_program(name: &str) -> UiText {
    UiText::new("app.error.programMissing").text("program", config::clean_name(name))
}

// ---------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------

/// Lo que comparten todos: la ventana comprobada y el estado.
struct Work {
    runtime: Arc<ProtectedWorkspace>,
    apps: Arc<Apps>,
}

type Runtimes<'a> = State<'a, Arc<ProtectedWorkspace>>;
type Managed<'a> = State<'a, Arc<Apps>>;

impl Work {
    fn admit(
        window: &tauri::WebviewWindow,
        runtime: &Arc<ProtectedWorkspace>,
        apps: &Arc<Apps>,
    ) -> Result<Self, UiText> {
        admitted(window, runtime)?;
        Ok(Self {
            runtime: Arc::clone(runtime),
            apps: Arc::clone(apps),
        })
    }

    fn list(&self) -> Result<AppsDto, UiText> {
        self.apps.list(self.runtime.storage())
    }

    fn session(&self) -> Result<SessionId, UiText> {
        let session = self.runtime.session();
        session.map_err(|error| unavailable(&error.code))
    }
}

/// Las que hay, cómo está cada una y las preparadas que se pueden añadir.
#[tauri::command]
pub async fn apps_list(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || work.list()).await
}

/// El interruptor general: apagado, se cierran todas y no arranca ninguna.
#[tauri::command]
pub async fn apps_switch_all(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    on: bool,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        work.apps.switch_all(on)?;
        work.list()
    })
    .await
}

/// Lee lo que ha pegado el usuario. No añade ni arranca nada.
#[tauri::command]
pub async fn app_read(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    text: String,
) -> Result<Vec<FoundAppDto>, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || Ok(work.apps.show(config::read(&text)?))).await
}

/// Lo mismo, escrito a mano: el programa y los argumentos, cada uno en su sitio.
#[tauri::command]
pub async fn app_write(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    name: String,
    program: String,
    args: Vec<String>,
    variables: Vec<String>,
) -> Result<Vec<FoundAppDto>, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        let variables = variables.into_iter().map(|name| (name, String::new()));
        let wanted = config::by_hand(&name, &program, args, variables.collect())?;
        Ok(work.apps.show(vec![(wanted.name.clone(), Ok(wanted))]))
    })
    .await
}

/// Qué es una de las encontradas, según su página oficial.
#[tauri::command]
pub async fn app_about(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    index: usize,
) -> Result<AboutAppDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || work.apps.about(index)).await
}

/// Lo que se ha añadido, y cómo queda la lista.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedAppDto {
    pub id: String,
    pub apps: AppsDto,
}

/// Añade una y empieza a instalarla. Cómo va, en `apps_list`.
#[tauri::command]
pub async fn app_add(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    input: AddAppDto,
) -> Result<AddedAppDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    let started = Arc::clone(&work.apps);
    let (id, list, new) = blocking(move || {
        let card = work.apps.add(input)?;
        // Ya apuntada: que la lista no la enseñe como sin terminar.
        let new = card.start.is_none() && work.apps.reserve(&card.id);
        Ok((card.id, work.list()?, new))
    })
    .await?;
    if new {
        let id = id.clone();
        tauri::async_runtime::spawn_blocking(move || started.install(&id));
    }
    Ok(AddedAppDto { id, apps: list })
}

/// Vuelve a intentar una instalación que falló o se paró.
#[tauri::command]
pub async fn app_install(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    let started = Arc::clone(&work.apps);
    let (list, id, new) = blocking(move || {
        work.apps.card(&id)?;
        let new = work.apps.reserve(&id);
        Ok((work.list()?, id, new))
    })
    .await?;
    if new {
        tauri::async_runtime::spawn_blocking(move || started.install(&id));
    }
    Ok(list)
}

#[tauri::command]
pub async fn app_install_cancel(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
) -> Result<(), UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    work.apps.cancel_install(&id);
    Ok(())
}

/// Cambia su nombre, si va encerrada, si usa Internet, sus argumentos o sus variables.
#[tauri::command]
pub async fn app_change(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
    change: ChangeAppDto,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        work.apps.change(&id, change)?;
        work.list()
    })
    .await
}

/// Guarda el valor de una de sus variables, o lo quita. No se puede volver a leer.
#[tauri::command]
pub async fn app_key(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
    name: String,
    value: Option<String>,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        work.apps.set_key(&id, &name, value.as_deref())?;
        work.list()
    })
    .await
}

/// Le da una carpeta, que se elige en una ventana de Windows. `None` = se canceló.
#[tauri::command]
pub async fn app_folder_add(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
    access: Access,
    dialog_title: String,
) -> Result<Option<AppsDto>, UiText> {
    use tauri_plugin_dialog::DialogExt;
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        let chosen = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(&dialog_title)
            .blocking_pick_folder();
        let Some(chosen) = chosen else {
            return Ok(None);
        };
        let chosen = chosen.into_path().map_err(failed)?;
        work.apps.add_folder(&id, &chosen, access)?;
        work.list().map(Some)
    })
    .await
}

/// Cambia para qué tiene una carpeta, o se la quita.
#[tauri::command]
pub async fn app_folder_set(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
    path: String,
    access: Option<Access>,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        work.apps.set_folder(&id, &path, access)?;
        work.list()
    })
    .await
}

/// La arranca y mira qué sabe hacer, preguntándolo antes si hace falta. `None` = el
/// usuario ha dicho que no.
#[tauri::command]
pub async fn app_open(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
    language: Language,
) -> Result<Option<AppsDto>, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    let parent = window.hwnd().map_err(failed)?.0 as isize;
    blocking(move || {
        if work.apps.open(&id, language, parent)? {
            work.list().map(Some)
        } else {
            Ok(None)
        }
    })
    .await
}

/// Deja de arrancarla, o la cierra. Se abrirá sola cuando haga falta.
#[tauri::command]
pub async fn app_stop(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        work.apps.stop(&id);
        work.list()
    })
    .await
}

/// Qué herramientas puede pedir el modelo. `seen` es la huella de lo que se veía.
#[tauri::command]
pub async fn app_choose(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
    tools: Vec<String>,
    seen: String,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        work.apps.choose(&id, &tools, &seen)?;
        work.list()
    })
    .await
}

/// La quita, con todo lo suyo, y la apaga donde estuviera.
#[tauri::command]
pub async fn app_remove(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
) -> Result<AppsDto, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        let session = work.session()?;
        work.apps.remove(&id)?;
        work.runtime
            .guarded()
            .app_forget(&session, &id)
            .map_err(|error| unavailable(&error.code()))?;
        work.list()
    })
    .await
}

/// Lo último que ha escrito en su registro, sin claves.
#[tauri::command]
pub async fn app_log(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    id: String,
) -> Result<Vec<String>, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    Ok(work.apps.keeper.log(&id))
}

/// Lo que ocupa cada herramienta, contado por el motor. `None` si no hay ninguno en
/// marcha que sepa contar.
#[tauri::command]
pub async fn app_sizes(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    supervisor: State<'_, Arc<Supervisor>>,
    id: String,
) -> Result<Option<ToolSizesDto>, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    let Some(binding) = supervisor.service_binding() else {
        return Ok(None);
    };
    let counter = Counter::at(binding.port, &binding.profile_id);
    let card = work.apps.card(&id)?;
    Ok(sizes(counter, &card).await)
}

async fn sizes(counter: Counter, card: &Card) -> Option<ToolSizesDto> {
    let http = LocalHttpClient::new();
    let count = async |tools: &[serde_json::Value]| {
        let mut body = serde_json::json!({
            "model": "m", "messages": [{ "role": "user", "content": "Hola" }],
        });
        if !tools.is_empty() {
            body["tools"] = tools.into();
        }
        counter.count(&http, &body).await.ok()
    };
    let small = |name: &str| {
        serde_json::json!({
            "type": "function",
            "function": { "name": name, "description": "x", "parameters": { "type": "object" } },
        })
    };
    let nothing = count(&[]).await?;
    let one = count(&[small("a")]).await?;
    let two = count(&[small("a"), small("b")]).await?;
    // Lo de la primera menos lo que cuesta añadir otra igual.
    let shared = (one - nothing.min(one)).saturating_sub(two.saturating_sub(one));
    let mut tokens = BTreeMap::new();
    for known in card.tools.iter().take(MAX_COUNTED) {
        let tool = match &known.changed {
            Some(Changed::Now(tool)) => tool,
            _ => &known.tool,
        };
        let all = count(&[definition(tool)]).await?;
        tokens.insert(tool.name.clone(), all.saturating_sub(nothing));
    }
    Some(ToolSizesDto { tokens, shared })
}

/// Las encendidas en una conversación, por su identificador.
#[tauri::command]
pub async fn apps_here(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    conversation_id: String,
) -> Result<Vec<String>, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || work.here(&conversation_id)).await
}

/// Enciende o apaga una en una conversación.
#[tauri::command]
pub async fn app_switch(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    conversation_id: String,
    id: String,
    on: bool,
) -> Result<Vec<String>, UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        let session = work.session()?;
        let place = Place::Conversation(conversation_id.clone());
        if on {
            work.apps.switch_on(&work.runtime, &session, &place, &id)?;
        } else {
            work.apps.switch_off(&work.runtime, &session, &place, &id)?;
        }
        work.here(&conversation_id)
    })
    .await
}

/// Contesta a una llamada que espera permiso. Solo vale para esa.
#[tauri::command]
pub async fn app_permit(
    window: tauri::WebviewWindow,
    runtime: Runtimes<'_>,
    apps: Managed<'_>,
    call: String,
    reply: Reply,
) -> Result<(), UiText> {
    let work = Work::admit(&window, &runtime, &apps)?;
    blocking(move || {
        let session = work.session()?;
        work.apps.permit(&work.runtime, &session, &call, reply)
    })
    .await
}

impl Work {
    fn here(&self, conversation: &str) -> Result<Vec<String>, UiText> {
        let on = self.apps.on_in(self.runtime.storage(), conversation);
        let on = on.map_err(|error| unavailable(&error.code))?;
        Ok(on.into_iter().map(|card| card.id).collect())
    }
}

/// Donde se instalan, y lo que no se da como carpeta.
pub(crate) fn homes(app: &AppHandle) -> Option<Homes> {
    use tauri::Manager;
    Some(Homes {
        programs: app.path().app_local_data_dir().ok()?.join("apps"),
        program_files: std::env::var_os("ProgramFiles").map(PathBuf::from),
        places: places(app),
        private: vec![
            app.path().app_data_dir().ok()?,
            app.path().app_local_data_dir().ok()?,
        ],
    })
}

#[cfg(test)]
mod tests;
