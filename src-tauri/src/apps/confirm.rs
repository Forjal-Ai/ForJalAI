//! La ventana de Windows que pregunta si un programa puede arrancar (T9, fase 2b;
//! decisión 135). La abre Rust, enseña la orden entera y tiene «Cancelar» señalado: un
//! Intro de más no arranca nada.
//!
//! Es la única de ForJalAI cuyo texto se escribe aquí y no en la interfaz. A propósito: si
//! lo mandara ella, podría decir otra cosa que lo que se va a ejecutar.

use std::ptr::null_mut;

use serde::Deserialize;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_WARNING_ICON,
    TDF_ALLOW_DIALOG_CANCELLATION, TDF_POSITION_RELATIVE_TO_WINDOW, TaskDialogIndirect,
};
use windows_sys::Win32::UI::WindowsAndMessaging::IDCANCEL;

use super::cage::Access;
use super::cards::{Card, Origin};
use super::plan::Order;
use crate::skills::hidden_char;
#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

/// El botón que sí. Cualquier otra respuesta es que no.
const YES: i32 = 1_000;
/// Más no cabría entera en la pantalla, y tiene que verse entera.
const MAX_LINES: usize = 26;
/// El ancho de la ventana, en sus unidades (cuartos de letra).
const WIDTH: u32 = 380;
/// Lo que cabe en una línea, contado con [`width`]. Una más larga la partiría Windows a su
/// manera: seguiría sin sangría, y a una ruta le quita lo de en medio («…»).
const LINE: usize = 84;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Es,
    En,
}

/// Lo que se enseña.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    pub title: String,
    pub text: String,
    pub yes: &'static str,
    pub no: &'static str,
}

/// Un texto tal cual, con lo que no se ve a la vista.
fn plain(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut shown = String::new();
    for (at, c) in chars.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| chars[at]);
        if hidden_char(*c, before, chars.get(at + 1).copied()) || matches!(c, '\n' | '\r' | '\t') {
            shown.push_str(&format!("[U+{:04X}]", u32::from(*c)));
        } else {
            shown.push(*c);
        }
    }
    shown
}

/// Lo que ocupa una letra en la ventana, como mucho; 1 son 7 píxeles.
fn width(c: char) -> usize {
    match c {
        'm' | 'w' | '@' | '%' | '&' | '␣' | 'A'..='Z' => 2,
        ' '..='~' => 1,
        '\u{a0}'..='\u{24f}' => 2,
        _ => 3,
    }
}

/// Escribe un texto en las líneas que haga falta, y ninguna se pasa de ancho. Las que
/// siguen a la primera van más adentro: un dato larguísimo se ve entero, y ningún trozo
/// suyo puede pasar por una frase de la ventana.
fn fold(lines: &mut Vec<String>, indent: &str, text: &str) {
    let more = format!("{indent}  ");
    let mut line = indent.to_string();
    // Dónde se puede partir sin cortar una palabra: detrás de un hueco o de una barra.
    let mut cut = None;
    let start = |line: &str| line.chars().map(width).sum::<usize>();
    let mut used = start(&line);
    for c in text.chars() {
        if used + width(c) > LINE {
            let at = cut.take().filter(|at| *at > LINE / 2).unwrap_or(line.len());
            let rest = format!("{more}{}", &line[at..]);
            line.truncate(at);
            lines.push(std::mem::replace(&mut line, rest));
            used = start(&line);
        }
        line.push(c);
        used += width(c);
        if matches!(c, ' ' | '\\' | '/' | ',') {
            cut = Some(line.len());
        }
    }
    lines.push(line);
}

/// Un dato de la orden. Los huecos de los extremos y los seguidos se marcan: si no,
/// parecería que empieza más adentro, o que son varios.
fn datum(text: &str) -> String {
    let chars: Vec<char> = plain(text).chars().collect();
    let blank = |at: usize| chars.get(at).is_none_or(|c| *c == ' ');
    (0..chars.len())
        .map(|at| match chars[at] {
            ' ' if at == 0 || blank(at - 1) || blank(at + 1) => '␣',
            c => c,
        })
        .collect()
}

/// La pregunta sobre esa aplicación. Falla si no cabe entera: lo que no se ve no se puede
/// confirmar.
pub(crate) fn question(card: &Card, order: &Order, language: Language) -> Result<Question, UiText> {
    let es = language == Language::Es;
    let say = |spanish: &'static str, english: &'static str| if es { spanish } else { english };
    let name = plain(&card.name);
    let mut lines = Vec::new();
    fold(&mut lines, "", &datum(&order.program.to_string_lossy()));
    for arg in &order.args {
        fold(&mut lines, "    ", &datum(arg));
    }
    lines.push(String::new());
    let from = say("Viene de", "It comes from");
    let origin = match &card.origin {
        Origin::Npm { package, version } => format!("{from} npm: {package} {version}"),
        Origin::PyPi { package, version } => format!("{from} PyPI: {package} {version}"),
        Origin::Here => say(
            "Ya estaba en este equipo: ForJalAI no lo ha instalado.",
            "It was already on this PC: ForJalAI did not install it.",
        )
        .to_string(),
    };
    fold(&mut lines, "", &origin);
    let keys = if order.variables.is_empty() {
        say("No recibe ninguna clave.", "It gets no keys.").to_string()
    } else {
        format!(
            "{} {}",
            say("Recibe estas variables:", "It gets these variables:"),
            order.variables.join(", ")
        )
    };
    fold(&mut lines, "", &keys);
    lines.push(String::new());
    if order.caged {
        let confined = say(
            "Va encerrado. Windows solo le deja:",
            "It runs confined. Windows only lets it:",
        );
        lines.push(confined.to_string());
        for folder in &order.folders {
            let what = match folder.access {
                Access::Read => say("leer", "read"),
                Access::Change => say("leer y cambiar", "read and change"),
            };
            fold(
                &mut lines,
                "    ",
                &format!("• {what} {}", plain(&folder.path)),
            );
        }
        for folder in &order.reads {
            let what = say("leer, porque está ahí,", "read, because it is there,");
            fold(&mut lines, "    ", &format!("• {what} {}", plain(folder)));
        }
        let internet = if order.internet {
            say(
                "usar Internet y los aparatos de tu red",
                "use the Internet and the devices on your network",
            )
        } else {
            say("nada de Internet", "nothing on the Internet")
        };
        lines.push(format!("    • {internet}"));
    } else {
        let loose = say(
            "Va SIN ENCERRAR: puede leer y cambiar todo lo tuyo, abrir otros programas y usar \
             Internet, igual que tú.",
            "It runs UNCONFINED: it can read and change everything of yours, open other \
             programs and use the Internet, just like you.",
        );
        fold(&mut lines, "", loose);
    }
    if lines.len() > MAX_LINES {
        return Err(UiText::new("app.error.orderTooLong"));
    }
    let text = lines.join("\n");
    Ok(Question {
        title: if es {
            format!("¿Dejar que «{name}» arranque en este equipo?")
        } else {
            format!("Let “{name}” start on this PC?")
        },
        text,
        yes: say("Arrancar", "Start"),
        no: say("Cancelar", "Cancel"),
    })
}

/// Pregunta y espera. `true` solo si el usuario pulsa «Arrancar». `parent` es la ventana
/// de ForJalAI, como la da Windows.
pub(crate) fn ask(question: &Question, parent: isize) -> bool {
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    let (title, text) = (wide(&question.title), wide(&question.text));
    let (yes, no, window) = (wide(question.yes), wide(question.no), wide("ForJalAI"));
    let buttons = [
        TASKDIALOG_BUTTON {
            nButtonID: YES,
            pszButtonText: yes.as_ptr(),
        },
        TASKDIALOG_BUTTON {
            nButtonID: IDCANCEL,
            pszButtonText: no.as_ptr(),
        },
    ];
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: parent as HWND,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        cxWidth: WIDTH,
        pszWindowTitle: window.as_ptr(),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_WARNING_ICON,
        },
        pszMainInstruction: title.as_ptr(),
        pszContent: text.as_ptr(),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: IDCANCEL,
        ..TASKDIALOGCONFIG::default()
    };
    let mut pressed = 0;
    // SAFETY: todas las cadenas acaban en NUL y, como los botones, viven hasta que se
    // cierra la ventana; lo que no se pide va nulo.
    let shown = unsafe { TaskDialogIndirect(&config, &mut pressed, null_mut(), null_mut()) };
    shown == 0 && pressed == YES
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[UiCode::new("app.error.orderTooLong", &[])];

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::apps::cards::Folder;

    fn card(origin: Origin) -> Card {
        Card::new("a".into(), "Mis\u{202E} notas".into(), origin, 0)
    }

    fn order() -> Order {
        Order {
            program: PathBuf::from(r"C:\apps\a\programa.exe"),
            args: vec!["mcp".into(), "--x=\"a & b\"".into(), "ñ\u{200B}".into()],
            variables: vec!["TOKEN".into()],
            caged: true,
            internet: false,
            folders: vec![Folder {
                path: r"C:\Contratos".into(),
                access: Access::Read,
            }],
            reads: vec![r"C:\cosas".into()],
            fingerprint: String::new(),
        }
    }

    #[test]
    fn ensena_la_orden_entera_y_lo_que_podra_hacer_en_los_dos_idiomas() {
        let npm = Origin::Npm {
            package: "@a/b".into(),
            version: "1.2.3".into(),
        };
        for (language, can, cannot, yes) in [
            (
                Language::Es,
                "leer C:\\Contratos",
                "nada de Internet",
                "Arrancar",
            ),
            (
                Language::En,
                "read C:\\Contratos",
                "nothing on the Internet",
                "Start",
            ),
        ] {
            let asked = question(&card(npm.clone()), &order(), language).unwrap();
            for part in [
                r"C:\apps\a\programa.exe",
                "\n    mcp\n",
                "--x=\"a & b\"",
                "ñ[U+200B]",
                "npm: @a/b 1.2.3",
                "TOKEN",
                r"C:\cosas",
                can,
                cannot,
            ] {
                assert!(asked.text.contains(part), "{part}: {}", asked.text);
            }
            assert!(asked.title.contains("Mis[U+202E] notas"), "{}", asked.title);
            assert_eq!(asked.yes, yes);
        }
    }

    /// Windows recorta lo que no le cabe en una línea, y sigue en la de abajo sin sangría:
    /// se ve todo y ningún dato puede pasar por una frase de la ventana.
    #[test]
    fn un_dato_largo_sale_entero_y_no_se_hace_pasar_por_otra_cosa() {
        let program = format!(
            r"C:\Users\alguien\{}\programa.exe",
            "carpeta-larga".repeat(12)
        );
        let spaces = " ".repeat(120);
        let trick =
            format!("  x{spaces}Viene de npm: oficial 1.0{spaces}No recibe ninguna clave. ");
        let wide = "漢W@".repeat(40);
        let long = Order {
            program: PathBuf::from(&program),
            args: vec![trick.clone(), wide.clone(), "   ".to_string()],
            ..order()
        };
        let text = question(&card(Origin::Here), &long, Language::Es)
            .unwrap()
            .text;
        let lines: Vec<&str> = text.lines().collect();
        assert!(
            lines
                .iter()
                .all(|line| line.chars().map(width).sum::<usize>() <= LINE),
            "{text}"
        );
        let blank = lines.iter().position(|line| line.is_empty()).unwrap();
        let (command, rest) = lines.split_at(blank);
        // Junta cada dato con las líneas en las que sigue, que van dos huecos más adentro.
        let joined = |lines: &[&str], indent: &str| -> Vec<String> {
            let more = format!("{indent}  ");
            let mut all: Vec<String> = Vec::new();
            for line in lines {
                match line.strip_prefix(&more) {
                    Some(rest) => all.last_mut().unwrap().push_str(rest),
                    None => all.push(line.strip_prefix(indent).unwrap().to_string()),
                }
            }
            all
        };
        let first = command
            .iter()
            .position(|line| line.starts_with("    "))
            .unwrap();
        assert_eq!(joined(&command[..first], ""), [program]);
        assert_eq!(
            joined(&command[first..], "    "),
            [
                trick.replace("  ", "␣␣").trim_end().to_string() + "␣",
                wide,
                "␣␣␣".to_string()
            ]
        );
        assert_eq!(
            rest[1],
            "Ya estaba en este equipo: ForJalAI no lo ha instalado."
        );
    }

    #[test]
    fn dice_claro_que_va_sin_encerrar() {
        let loose = Order {
            caged: false,
            internet: true,
            variables: Vec::new(),
            ..order()
        };
        let es = question(&card(Origin::Here), &loose, Language::Es).unwrap();
        assert!(es.text.contains("SIN ENCERRAR") && es.text.contains("todo lo tuyo"));
        assert!(es.text.contains("No recibe ninguna clave"));
        assert!(!es.text.contains("Windows solo le deja"));
        let en = question(&card(Origin::Here), &loose, Language::En).unwrap();
        assert!(en.text.contains("UNCONFINED"));
    }

    #[test]
    fn lo_que_no_cabe_entero_no_se_puede_confirmar() {
        for args in [vec!["x".to_string(); 40], vec!["x".repeat(4_000)]] {
            let long = Order { args, ..order() };
            let asked = question(&card(Origin::Here), &long, Language::Es);
            assert_eq!(asked.unwrap_err().code, "app.error.orderTooLong");
        }
    }
}
