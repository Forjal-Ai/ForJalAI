//! Habilidades (T9, fase 1): instrucciones para una tarea concreta, en el formato
//! abierto de Agent Skills (agentskills.io). Una carpeta con un `SKILL.md` y, si
//! acaso, otros archivos que el modelo puede leer.
//!
//! - **Nada de una habilidad se ejecuta.** Sus programas se leen como texto, y lo
//!   que pida en `allowed-tools` no vale de nada.
//! - ForJalAI guarda su propia copia ([`shelf`]). Si alguien la toca por fuera, deja de
//!   ofrecerse hasta que el usuario la mire.
//! - Las que trae un proyecto no se copian: son texto de ese proyecto hasta que el
//!   usuario las enciende con su contenido delante.

pub(crate) mod header;
pub(crate) mod read;
pub(crate) mod shelf;
pub(crate) mod turn;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::projects::write::Digest;
#[cfg(test)]
use crate::ui_text::UiCode;

/// El archivo con las instrucciones. En la raíz de su carpeta y con ese nombre.
pub(crate) const MAIN_FILE: &str = "SKILL.md";
/// El máximo del estándar para el nombre.
const MAX_NAME: usize = 64;
/// Y para la descripción. De una más larga vale el principio.
pub(crate) const MAX_DESCRIPTION: usize = 1_024;

/// Algo que conviene saber antes de añadirla. No impide usarla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Warning {
    /// Trae programas, o pide ejecutar algo: esa parte no se hace.
    Runs,
    /// Lleva caracteres que no se ven.
    Invisible,
    /// Se le ha puesto otro nombre: el suyo no valía.
    Renamed,
    /// La descripción pasa del máximo: se usa el principio.
    LongDescription,
    /// Había archivos ocultos (claves, `.env`, `.git`…): no se han copiado.
    LeftOut,
    /// Es muy larga: ocupa mucho de lo que le cabe al modelo.
    Long,
    /// Pide permiso para usar herramientas de otros programas: aquí no le vale.
    AsksTools,
}

/// Una habilidad leída entera, todavía sin guardar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Skill {
    /// Como la conocen el modelo y el usuario: minúsculas, cifras y guiones.
    pub name: String,
    pub description: String,
    pub compatibility: Option<String>,
    /// Las instrucciones, sin la cabecera.
    pub body: String,
    /// Todos sus archivos por su ruta, `SKILL.md` incluido.
    pub files: BTreeMap<String, Vec<u8>>,
    pub warnings: Vec<Warning>,
    /// Archivos ocultos que no se han copiado.
    pub left_out: usize,
}

impl Skill {
    /// Su `SKILL.md`, tal cual.
    pub(crate) fn main_text(&self) -> String {
        self.files
            .get(MAIN_FILE)
            .and_then(|bytes| crate::projects::text::read(bytes))
            .map_or_else(String::new, |(text, _)| text)
    }

    pub(crate) fn fingerprint(&self) -> String {
        fingerprint(
            self.files
                .iter()
                .map(|(path, bytes)| (path.as_str(), Digest::of(bytes).to_string())),
        )
    }
}

/// La huella de una habilidad: cambia si cambia, falta o sobra un archivo. Las rutas
/// tienen que venir en orden.
pub(crate) fn fingerprint<'a>(files: impl Iterator<Item = (&'a str, String)>) -> String {
    let mut all = String::new();
    for (path, digest) in files {
        all.push_str(&format!("{digest} {path}\n"));
    }
    Digest::of(all.as_bytes()).to_string()
}

/// El principio de un texto, como mucho `bytes`, sin partir una letra.
pub(crate) fn beginning(text: &str, bytes: usize) -> &str {
    let mut end = text.len().min(bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Un nombre que vale para el modelo, para el disco y para llamarla con `/`:
/// minúsculas sin tildes, cifras y guiones. `None` si no queda nada.
pub(crate) fn slug(name: &str) -> Option<String> {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            if slug.len() < MAX_NAME {
                slug.push(c);
            }
        } else if !slug.is_empty() && !slug.ends_with('-') && slug.len() < MAX_NAME {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-').to_string();
    if slug.is_empty() {
        return None;
    }
    // `con` o `nul` no pueden ser el nombre de una carpeta en Windows.
    if crate::projects::names::check_name(&slug).is_err() {
        return Some(format!("{slug}-1"));
    }
    Some(slug)
}

/// Un carácter que no se ve y podría esconder una orden, o cambiar el orden en que se
/// lee. Los que forman parte de un emoji no cuentan.
pub(crate) fn hidden_char(c: char, before: Option<char>, after: Option<char>) -> bool {
    let pictograph = |c: Option<char>| {
        c.is_some_and(|c| {
            matches!(u32::from(c), 0x203C..=0x3299 | 0x1F000..=0x1FAFF)
                || c.is_ascii_digit()
                || matches!(c, '#' | '*' | '©' | '®' | '\u{FE0F}')
        })
    };
    match c {
        // La variante de color de un emoji, y lo que une dos en uno.
        '\u{FE0F}' => !pictograph(before),
        '\u{200D}' => !(pictograph(before) && pictograph(after)),
        // Guion opcional, espacios de ancho cero, marcas de dirección, y las letras
        // invisibles que se usan para esconder texto.
        '\u{00AD}'
        | '\u{034F}'
        | '\u{061C}'
        | '\u{115F}'..='\u{1160}'
        | '\u{17B4}'..='\u{17B5}'
        | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200C}'
        | '\u{200E}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}'
        | '\u{3164}'
        | '\u{FE00}'..='\u{FE0E}'
        | '\u{FEFF}'
        | '\u{FFA0}'
        | '\u{FFF0}'..='\u{FFFB}'
        | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0000}'..='\u{E0FFF}' => true,
        '\n' | '\r' | '\t' => false,
        c => c.is_control(),
    }
}

/// ¿Hay alguno en ese texto? La marca del principio de un archivo no cuenta.
pub(crate) fn has_hidden_chars(text: &str) -> bool {
    let chars: Vec<char> = text.trim_start_matches('\u{FEFF}').chars().collect();
    (0..chars.len()).any(|at| {
        hidden_char(
            chars[at],
            at.checked_sub(1).map(|at| chars[at]),
            chars.get(at + 1).copied(),
        )
    })
}

/// Registro de los textos de `protected/skills.rs`. Va aquí porque la ventana experimental no
/// compila ese módulo, y el registro es el mismo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("skill.error.badName", &[]),
    UiCode::new("skill.error.longDescription", &[]),
    UiCode::new("skill.error.noBody", &[]),
    UiCode::new("skill.error.taken", &[]),
    UiCode::new("skill.error.notYours", &[]),
    UiCode::new("skill.error.changed", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_nombre_queda_en_minusculas_cifras_y_guiones() {
        for (name, expected) in [
            ("acta-reunion", "acta-reunion"),
            ("PDF Processing", "pdf-processing"),
            ("Año_nuevo: ¡ya!", "ano-nuevo-ya"),
            ("--a--b--", "a-b"),
            ("con", "con-1"),
            ("nul.md", "nul-md"),
        ] {
            assert_eq!(slug(name).as_deref(), Some(expected), "{name}");
        }
        assert_eq!(slug("¿?"), None);
        assert_eq!(slug("日本語"), None);
        let long = slug(&"abc ".repeat(40)).unwrap();
        assert!(long.len() <= MAX_NAME && !long.ends_with('-'), "{long}");
    }

    #[test]
    fn se_avisa_de_lo_que_no_se_ve_y_no_de_un_emoji() {
        for plain in [
            "Hola, ñ € → «x»\n\tfin",
            "⚠️ Cuidado ✅ 1️⃣ #️⃣ ©️",
            "👩‍💻 👨‍👩‍👧 🏳️‍🌈",
            "\u{FEFF}# Título",
        ] {
            assert!(!has_hidden_chars(plain), "{plain:?}");
        }
        for tricky in [
            "a\u{200B}b",
            "a\u{202E}txt.exe",
            "orden\u{E0041}\u{E0042}",
            "a\u{FE0F}",
            "a\u{200D}b",
            "a\u{1B}[8m",
            "suave\u{00AD}mente",
        ] {
            assert!(has_hidden_chars(tricky), "{tricky:?}");
        }
    }

    #[test]
    fn la_huella_cambia_si_cambia_falta_o_se_mueve_un_archivo() {
        let skill = |files: &[(&str, &str)]| {
            Skill {
                name: "x".to_string(),
                description: "x".to_string(),
                compatibility: None,
                body: String::new(),
                files: files
                    .iter()
                    .map(|(path, text)| (path.to_string(), text.as_bytes().to_vec()))
                    .collect(),
                warnings: Vec::new(),
                left_out: 0,
            }
            .fingerprint()
        };
        let one = skill(&[("SKILL.md", "a"), ("b.md", "b")]);
        assert_eq!(one, skill(&[("b.md", "b"), ("SKILL.md", "a")]));
        for other in [
            skill(&[("SKILL.md", "a")]),
            skill(&[("SKILL.md", "a"), ("b.md", "c")]),
            skill(&[("SKILL.md", "a"), ("c.md", "b")]),
        ] {
            assert_ne!(one, other);
        }
    }
}
