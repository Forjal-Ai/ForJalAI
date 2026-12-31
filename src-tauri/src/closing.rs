//! Por qué se cerró ForJalAI (T16). Si se cierra por un fallo, lo cuenta al volver a abrirse y queda en
//! el informe para soporte. No se envía nada.
//!
//! Al abrirse deja una señal, y al cerrarse bien la quita. Si la próxima vez sigue ahí, algo pasó:
//! - Un fallo de Rust se apunta solo antes de acabar ([`listen`]).
//! - Los de una biblioteca ajena, como la de la tarjeta gráfica, los apunta Windows en su registro de
//!   sucesos. Se mira al volver, y no desde el programa que está fallando, que ya no es de fiar.
//! - Sin apunte de nadie, o se quedó sin memoria o lo cerraron desde fuera, por ejemplo con el
//!   Administrador de tareas. Un cierre en seco solo lo apunta Windows si su servicio de informes de
//!   errores está en marcha, y hay quien lo apaga.
//!
//! Con ForJalAI abierta, apagar el equipo o actualizarla tampoco quita la señal, y no son fallos: la
//! sesión de Windows o la versión ya son otras.
//!
//! Lo que falla en la ventana se cuenta en el momento ([`watch_window`], y `CrashScreen` en la
//! interfaz), y aquí solo se guarda para el informe.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

#[cfg(windows)]
mod windows;

/// La carpeta, dentro de los datos locales.
pub(crate) const FOLDER: &str = "closing";
/// ForJalAI está abierta.
const OPEN: &str = "open.json";
/// Lo último que apuntó, si falló.
const LAST_WORDS: &str = "last-words.json";
/// Los últimos cierres, para el informe.
const HISTORY: &str = "history.json";
const KEPT: usize = 5;
/// De lo que dice un fallo, lo que se guarda.
const MAX_LETTERS: usize = 300;

/// Lo que pasó.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub(crate) enum Cause {
    /// Un fallo de ForJalAI, y en qué línea.
    Own { place: String, message: String },
    /// Uno que apuntó Windows: su código, y en qué archivo.
    #[serde(rename_all = "camelCase")]
    Native { code: String, module: String },
    /// La ventana, que es de WebView2, dejó de funcionar.
    #[serde(rename_all = "camelCase")]
    Window { out_of_memory: bool },
    /// Lo que se ve dentro de la ventana.
    Screen { message: String },
    /// Nadie apuntó nada.
    Unknown,
}

/// Un cierre que no fue a propósito.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Closing {
    /// Cuándo falló. De uno que nadie apuntó, desde cuándo estaba abierta.
    pub at_ms: u64,
    pub version: String,
    pub cause: Cause,
}

/// Quién está abierta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Open {
    started_at_ms: u64,
    version: String,
    /// La sesión de Windows: cambia al apagar el equipo o al cerrarla. Vacía = no se sabe.
    session: String,
}

/// Lo que apunta ForJalAI mientras está abierta.
pub(crate) struct Diary {
    folder: PathBuf,
    version: String,
    /// Cómo acabó la vez anterior, si acabó mal.
    previous: Option<Closing>,
}

fn read<T: for<'a> Deserialize<'a>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Sin poder guardarlo, la próxima vez no se sabrá qué pasó: no es motivo para no abrirse.
fn write(path: &Path, value: &impl Serialize) {
    if let Ok(bytes) = serde_json::to_vec(value) {
        let _ = std::fs::write(path, bytes);
    }
}

/// Cómo acabó la vez anterior; `None` si se cerró bien o si no fue un fallo.
///
/// `crash`: lo que apuntó Windows desde entonces. `tell_unknown`: contar también los que no apuntó
/// nadie; en desarrollo, volver a compilar cierra ForJalAI de golpe cada vez.
fn how_it_ended(
    open: Option<Open>,
    last_words: Option<Closing>,
    now: &Open,
    crash: impl FnOnce(u64) -> Option<Cause>,
    tell_unknown: bool,
) -> Option<Closing> {
    let open = open?;
    // De una vez anterior que se cerró bien puede quedar algo: no cuenta.
    if let Some(told) = last_words.filter(|told| told.at_ms >= open.started_at_ms) {
        return Some(told);
    }
    let cause = crash(open.started_at_ms).or_else(|| {
        let same =
            !open.session.is_empty() && open.session == now.session && open.version == now.version;
        (same && tell_unknown).then_some(Cause::Unknown)
    })?;
    Some(Closing {
        at_ms: open.started_at_ms,
        version: open.version,
        cause,
    })
}

impl Diary {
    /// Al abrirse: mira cómo acabó la vez anterior y deja su señal.
    fn begin(
        folder: PathBuf,
        now: Open,
        crash: impl FnOnce(u64) -> Option<Cause>,
        tell_unknown: bool,
    ) -> Self {
        let _ = std::fs::create_dir_all(&folder);
        let last_words = folder.join(LAST_WORDS);
        let previous = how_it_ended(
            read(&folder.join(OPEN)),
            read(&last_words),
            &now,
            crash,
            tell_unknown,
        );
        let _ = std::fs::remove_file(&last_words);
        write(&folder.join(OPEN), &now);
        let diary = Self {
            folder,
            version: now.version,
            previous,
        };
        if let Some(previous) = &diary.previous {
            diary.keep(previous.clone());
        }
        diary
    }

    /// Al cerrarse bien. Lo que hubiera apuntado se quita al volver a abrirse.
    fn end(&self) {
        let _ = std::fs::remove_file(self.folder.join(OPEN));
    }

    fn closing(&self, cause: Cause) -> Closing {
        Closing {
            at_ms: crate::engines::basalt::now_ms(),
            version: self.version.clone(),
            cause,
        }
    }

    /// Un fallo que quizá sea el último. Si no lo es, no cuenta.
    fn last_words(&self, cause: Cause) {
        write(&self.folder.join(LAST_WORDS), &self.closing(cause));
    }

    /// A la lista del informe.
    fn keep(&self, closing: Closing) {
        let mut all = self.history();
        all.push(closing);
        let older = all.len().saturating_sub(KEPT);
        write(&self.folder.join(HISTORY), &all.split_off(older));
    }

    /// Los últimos, del más antiguo al más nuevo.
    fn history(&self) -> Vec<Closing> {
        read(&self.folder.join(HISTORY)).unwrap_or_default()
    }
}

/// Lo que dice un fallo, sin lo que va entre comillas: puede ser parte de una conversación o el
/// nombre de un archivo.
fn tidy(message: &str) -> String {
    let mut clean = String::new();
    let mut inside: Option<char> = None;
    for letter in message.lines().next().unwrap_or_default().chars() {
        match inside {
            Some(end) if letter == end => {
                clean.push(letter);
                inside = None;
            }
            Some(_) => {}
            None => {
                clean.push(letter);
                if matches!(letter, '"' | '`') {
                    clean.push('…');
                    inside = Some(letter);
                }
            }
        }
    }
    clean.chars().take(MAX_LETTERS).collect()
}

/// El de esta ForJalAI.
static DIARY: OnceLock<Diary> = OnceLock::new();

/// Cómo empieza lo que dice Tauri (`app.rs`) cuando ForJalAI no puede ni preparar su ventana.
const NOT_READY: &str = "Failed to setup app: ";

/// Lo primero al abrirse, cuando ya se sabe que no hay otra abierta.
#[cfg(windows)]
pub(crate) fn listen(identifier: &str, version: &str) {
    // La carpeta que Tauri le dará después. Sin saberla, se abre igual.
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return;
    };
    let now = Open {
        started_at_ms: crate::engines::basalt::now_ms(),
        version: version.to_string(),
        session: windows::session().unwrap_or_default(),
    };
    let diary = Diary::begin(
        local.join(identifier).join(FOLDER),
        now,
        windows::crash_since,
        !cfg!(debug_assertions),
    );
    if DIARY.set(diary).is_err() {
        return;
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let said = info.payload_as_str().unwrap_or_default();
        if let Some(reason) = said.strip_prefix(NOT_READY) {
            could_not_open(reason);
        }
        if let Some(diary) = DIARY.get() {
            diary.last_words(Cause::Own {
                place: info.location().map(ToString::to_string).unwrap_or_default(),
                message: tidy(said),
            });
        }
        usual(info);
    }));
}

/// Al cerrarse bien.
pub(crate) fn ended() {
    if let Some(diary) = DIARY.get() {
        diary.end();
    }
}

/// Los últimos cierres, para el informe.
pub(crate) fn history() -> Vec<Closing> {
    DIARY.get().map(Diary::history).unwrap_or_default()
}

/// No ha podido abrirse. Sin ventana en la que contarlo, lo dice Windows.
#[cfg(windows)]
pub(crate) fn could_not_open(reason: &str) -> ! {
    if let Some(diary) = DIARY.get() {
        diary.keep(diary.closing(Cause::Own {
            place: String::new(),
            message: tidy(reason),
        }));
        diary.end();
    }
    windows::say_it_could_not_open(reason);
    std::process::exit(1);
}

/// Avisa si la ventana deja de funcionar, y ofrece volver a abrir ForJalAI.
#[cfg(windows)]
pub(crate) fn watch_window(window: &tauri::WebviewWindow) {
    let app = tauri::Manager::app_handle(window).clone();
    let _ = window.with_webview(move |webview| {
        // Un WebView2 que no avise de sus fallos se queda como hasta ahora.
        let _ = windows::on_failure(&webview, move |out_of_memory| {
            if let Some(diary) = DIARY.get() {
                diary.keep(diary.closing(Cause::Window { out_of_memory }));
            }
            let app = app.clone();
            // El aviso espera al usuario, y este es el hilo de la ventana.
            std::thread::spawn(move || {
                if windows::offer_to_reopen(out_of_memory) {
                    app.request_restart();
                } else {
                    app.exit(0);
                }
            });
        });
    });
}

/// Lo que se cuenta al volver a abrirla.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosingDto {
    pub at_ms: u64,
    pub reason: UiText,
    /// Avanzado: dónde.
    pub detail: Option<UiText>,
}

/// ¿Es el propio programa? Windows lo apunta por su nombre de archivo.
fn is_own(module: &str) -> bool {
    std::env::current_exe().is_ok_and(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(module))
    })
}

fn told(closing: &Closing) -> ClosingDto {
    let native = |code: &str, module: &str| {
        UiText::new("closing.detail.native")
            .text("code", code)
            .text("module", module)
    };
    let own = |place: &str, message: &str| {
        UiText::new("closing.detail.own")
            .text("place", place)
            .text("message", message)
    };
    let (reason, detail) = match &closing.cause {
        Cause::Own { place, message } => ("closing.reason.own", Some(own(place, message))),
        Cause::Screen { message } => ("closing.reason.own", Some(own("", message))),
        Cause::Native { code, module } if is_own(module) => {
            ("closing.reason.own", Some(native(code, module)))
        }
        Cause::Native { code, module } => ("closing.reason.native", Some(native(code, module))),
        Cause::Window {
            out_of_memory: true,
        } => ("closing.reason.memory", None),
        Cause::Window { .. } => ("closing.reason.window", None),
        Cause::Unknown => ("closing.reason.unknown", None),
    };
    ClosingDto {
        at_ms: closing.at_ms,
        reason: UiText::new(reason),
        detail,
    }
}

/// Una línea del informe.
pub(crate) fn report_line(closing: &Closing) -> UiText {
    let ClosingDto { reason, detail, .. } = told(closing);
    let line = UiText::new(if detail.is_some() {
        "report.closing.detailed"
    } else {
        "report.closing.plain"
    })
    .int("atMs", closing.at_ms)
    .text("version", closing.version.as_str())
    .ui("reason", reason);
    match detail {
        Some(detail) => line.ui("detail", detail),
        None => line,
    }
}

/// Comando IPC: por qué se cerró la vez anterior; `None` = se cerró bien.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn closing_last() -> Option<ClosingDto> {
    DIARY.get()?.previous.as_ref().map(told)
}

/// Comando IPC: ha fallado lo que se ve en la ventana. Ya lo está contando ella.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn closing_screen_failed(message: String) {
    if let Some(diary) = DIARY.get() {
        diary.keep(diary.closing(Cause::Screen {
            message: tidy(&message),
        }));
    }
}

/// Comando IPC: cierra ForJalAI y la vuelve a abrir. El motor se para con ella.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn app_reopen(app: tauri::AppHandle) {
    app.request_restart();
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("closing.reason.own", &[]),
    UiCode::new("closing.reason.native", &[]),
    UiCode::new("closing.reason.memory", &[]),
    UiCode::new("closing.reason.window", &[]),
    UiCode::new("closing.reason.unknown", &[]),
    UiCode::new(
        "closing.detail.own",
        &[("place", ParamKind::Text), ("message", ParamKind::Text)],
    ),
    UiCode::new(
        "closing.detail.native",
        &[("code", ParamKind::Text), ("module", ParamKind::Text)],
    ),
    UiCode::new(
        "report.closing.detailed",
        &[
            ("atMs", ParamKind::Int),
            ("version", ParamKind::Text),
            ("reason", ParamKind::UiText),
            ("detail", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "report.closing.plain",
        &[
            ("atMs", ParamKind::Int),
            ("version", ParamKind::Text),
            ("reason", ParamKind::UiText),
        ],
    ),
];

#[cfg(test)]
mod tests;
