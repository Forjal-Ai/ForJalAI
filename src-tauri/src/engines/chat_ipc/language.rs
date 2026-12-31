//! En qué idioma se le pide que conteste (decisión 201).
//!
//! Lo que ForJalAI le explica al modelo va en español. Con eso delante, Gemma 4 E4B contestaba en
//! español a quien preguntaba en inglés: 5 de 5 en Programar y 5 de 5 sobre un PDF (2026-12-31).
//! Pedirle «el idioma de la pregunta» no bastó; nombrárselo, sí. A quien pregunta en español no se
//! le añade nada: su turno es el de siempre.

use super::{ChatMessageInputDto, ChatRole};

/// Lo que se añade cuando la pregunta está en inglés.
const IN_ENGLISH: &str = "The question is in English: write your whole answer in English, unless it \
asks for another language.";
/// Y cuando está en otro idioma, o no se sabe.
const IN_ITS_OWN: &str =
    "Contesta en el idioma de la pregunta. Answer in the language of the question.";

/// Con las primeras palabras conocidas basta, y son del usuario: lo que pega suele ir detrás.
const FIRST: usize = 3;

/// Palabras corrientes que no existen en los otros idiomas, o casi. Fuera quedan las que comparten:
/// «a», «no», «me», «has», «was», «in»…
const ENGLISH: &[&str] = &[
    "about",
    "add",
    "all",
    "and",
    "any",
    "are",
    "can",
    "change",
    "check",
    "could",
    "create",
    "did",
    "do",
    "does",
    "explain",
    "find",
    "fix",
    "for",
    "from",
    "give",
    "have",
    "help",
    "how",
    "i",
    "is",
    "it",
    "its",
    "list",
    "make",
    "my",
    "not",
    "of",
    "or",
    "please",
    "remove",
    "should",
    "show",
    "summarize",
    "tell",
    "that",
    "the",
    "there",
    "these",
    "they",
    "this",
    "those",
    "to",
    "translate",
    "update",
    "we",
    "what",
    "when",
    "where",
    "which",
    "who",
    "whose",
    "why",
    "with",
    "would",
    "write",
    "you",
    "your",
];
const SPANISH: &[&str] = &[
    "abre",
    "al",
    "arregla",
    "añade",
    "borra",
    "busca",
    "calcula",
    "cambia",
    "como",
    "compara",
    "con",
    "corrige",
    "crea",
    "cual",
    "cuando",
    "cuanto",
    "cuál",
    "cuáles",
    "cuándo",
    "cuánta",
    "cuántas",
    "cuánto",
    "cuántos",
    "cómo",
    "dame",
    "de",
    "del",
    "dime",
    "donde",
    "dónde",
    "ejecuta",
    "el",
    "en",
    "es",
    "esa",
    "escribe",
    "ese",
    "eso",
    "esta",
    "este",
    "esto",
    "está",
    "están",
    "explica",
    "explícame",
    "gracias",
    "hay",
    "haz",
    "hazla",
    "hazlo",
    "hazme",
    "hola",
    "instala",
    "la",
    "las",
    "le",
    "lee",
    "les",
    "lo",
    "los",
    "me",
    "mi",
    "mira",
    "muestra",
    "más",
    "no",
    "o",
    "para",
    "pero",
    "pon",
    "por",
    "prueba",
    "puede",
    "puedes",
    "puedo",
    "que",
    "quien",
    "quiero",
    "quita",
    "quién",
    "qué",
    "resume",
    "resúmeme",
    "revisa",
    "se",
    "si",
    "sigue",
    "sin",
    "son",
    "su",
    "sí",
    "tengo",
    "tiene",
    "traduce",
    "tu",
    "un",
    "una",
    "vale",
    "y",
    "ya",
];
/// Francés, alemán, italiano y portugués: lo justo para no tomarlos por español ni por inglés.
const OTHERS: &[&str] = &[
    "au", "auf", "aux", "avec", "ce", "ces", "cette", "che", "chi", "comment", "cosa", "da",
    "dans", "das", "della", "dem", "den", "der", "des", "di", "die", "dove", "du", "ein", "eine",
    "em", "est", "et", "explique", "für", "gli", "ich", "il", "isso", "ist", "je", "mit", "nel",
    "nicht", "não", "où", "pas", "pour", "qual", "quel", "quelle", "quelles", "quels", "questo",
    "qui", "résume", "sie", "sono", "são", "uma", "und", "une", "von", "vous", "você", "wer",
    "wie", "wo", "zu", "è", "é",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spoken {
    English,
    Spanish,
    Other,
}

/// En qué idioma está escrito, por sus primeras palabras conocidas. `None` = no se sabe.
fn of(text: &str) -> Option<Spoken> {
    let own = written(text);
    if own.contains(['¿', '¡']) {
        return Some(Spoken::Spanish);
    }
    let known: Vec<Spoken> = own
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .filter_map(|word| {
            let word = word.to_lowercase();
            let is_in = |list: &[&str]| list.contains(&word.as_str());
            if is_in(ENGLISH) {
                Some(Spoken::English)
            } else if is_in(SPANISH) {
                Some(Spoken::Spanish)
            } else if is_in(OTHERS) {
                Some(Spoken::Other)
            } else {
                None
            }
        })
        .take(FIRST)
        .collect();
    let first = *known.first()?;
    let most = [Spoken::English, Spoken::Spanish, Spoken::Other]
        .into_iter()
        .find(|one| known.iter().filter(|word| *word == one).count() * 2 > known.len());
    Some(most.unwrap_or(first))
}

/// Lo que ha escrito el usuario, sin el código ni los archivos de texto que van detrás.
fn written(text: &str) -> &str {
    ["```", "Archivo adjunto: ", "Attached file: "]
        .iter()
        .filter_map(|mark| text.find(mark))
        .min()
        .map_or(text, |end| &text[..end])
}

/// El de la conversación: el de la última pregunta o, si no se sabe («¿y en index.html?» sin más
/// pistas), el de la anterior.
pub(crate) fn spoken<'a>(questions: impl DoubleEndedIterator<Item = &'a str>) -> Option<Spoken> {
    questions.rev().find_map(of)
}

fn questions(messages: &[ChatMessageInputDto]) -> impl DoubleEndedIterator<Item = &str> {
    messages
        .iter()
        .filter(|message| message.role == ChatRole::User)
        .map(|message| message.content.as_str())
}

/// Las instrucciones que lleva la petición.
pub(crate) fn instructions(messages: &[ChatMessageInputDto]) -> Option<&str> {
    messages
        .first()
        .filter(|first| first.role == ChatRole::System)
        .map(|first| first.content.as_str())
}

/// Lo que hay que añadir a las instrucciones. Vacío si pregunta en español o si ya lo llevan.
pub(crate) fn line(messages: &[ChatMessageInputDto], instructions: Option<&str>) -> &'static str {
    let line = match spoken(questions(messages)) {
        Some(Spoken::Spanish) => return "",
        Some(Spoken::English) => IN_ENGLISH,
        Some(Spoken::Other) | None => IN_ITS_OWN,
    };
    match instructions.is_some_and(|text| text.contains(line)) {
        true => "",
        false => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_el_idioma_de_la_pregunta() {
        use Spoken::{English, Other, Spanish};
        for (text, expected) in [
            (
                "How much is the deposit, and how much notice do I have to give?",
                Some(English),
            ),
            ("Can I have a dog in the flat?", Some(English)),
            ("Explain index.html", Some(English)),
            ("Which file has the license?", Some(English)),
            ("Fix it", Some(English)),
            // Una palabra suelta puede engañar: «me» también es español.
            ("Me and my team need a summary", Some(English)),
            ("¿De cuánto es la fianza?", Some(Spanish)),
            ("haz que pasen las pruebas", Some(Spanish)),
            ("Resume este documento en dos frases.", Some(Spanish)),
            ("Hazme un fix para el login", Some(Spanish)),
            ("Qui paie l'électricité ?", Some(Other)),
            ("Quelle est la date de fin ?", Some(Other)),
            ("Wie hoch ist die Kaution?", Some(Other)),
            ("Chi paga la luce?", Some(Other)),
            ("Qual é o valor do contrato?", Some(Other)),
            ("index.html", None),
            ("", None),
        ] {
            assert_eq!(of(text), expected, "{text}");
        }
    }

    /// Lo que se pega (un error, código, un archivo) suele estar en inglés y no dice en qué idioma
    /// habla quien pregunta.
    #[test]
    fn lo_pegado_no_cuenta() {
        for text in [
            "arregla esto: error: the trait bound `Foo` is not satisfied for this type",
            "¿Qué significa? the quick brown fox jumps over the lazy dog and that is it",
            "Resume\n\nArchivo adjunto: README.md\n```markdown\nThis is the app that you want\n```",
            "Resume\n```\nthis is the code that you have to fix\n```",
        ] {
            assert_eq!(of(text), Some(Spoken::Spanish), "{text}");
        }
        assert_eq!(
            of("What does this mean: «la fianza es de 640 euros»?"),
            Some(Spoken::English)
        );
        // Un archivo solo, sin escribir nada, no dice nada. Tampoco su nombre.
        assert_eq!(
            of("Attached file: what-is-this.md\n```\nthis is the text\n```"),
            None
        );
    }

    fn conversation(system: Option<&str>, texts: &[&str]) -> Vec<ChatMessageInputDto> {
        let message = |role, content: &str| ChatMessageInputDto {
            id: None,
            role,
            content: content.to_string(),
            attached: String::new(),
            pictures: Vec::new(),
        };
        let mut all: Vec<_> = system
            .map(|text| message(ChatRole::System, text))
            .into_iter()
            .collect();
        for (at, text) in texts.iter().enumerate() {
            let role = if at % 2 == 0 {
                ChatRole::User
            } else {
                ChatRole::Assistant
            };
            all.push(message(role, text));
        }
        all
    }

    fn named(system: Option<&str>, texts: &[&str]) -> &'static str {
        let messages = conversation(system, texts);
        line(&messages, instructions(&messages))
    }

    #[test]
    fn a_quien_pregunta_en_ingles_se_le_nombra_el_ingles() {
        assert_eq!(
            named(Some("Lees archivos."), &["Who pays for the electricity?"]),
            IN_ENGLISH
        );
        assert_eq!(named(None, &["Who pays for the electricity?"]), IN_ENGLISH);
    }

    #[test]
    fn a_quien_pregunta_en_espanol_no_se_le_anade_nada() {
        assert_eq!(named(Some("Lees archivos."), &["¿Quién paga la luz?"]), "");
    }

    #[test]
    fn en_otro_idioma_o_sin_saberlo_se_pide_el_de_la_pregunta() {
        for question in ["Qui paie l'électricité ?", "index.html"] {
            assert_eq!(
                named(Some("Lees archivos."), &[question]),
                IN_ITS_OWN,
                "{question}"
            );
        }
    }

    /// Una pregunta de una palabra no dice el idioma: vale el de la anterior. Lo que contesta el
    /// modelo no cuenta: si se equivocó una vez, seguiría haciéndolo.
    #[test]
    fn si_no_se_sabe_vale_el_de_la_pregunta_anterior() {
        let texts = [
            "Who pays the rent?",
            "La paga el inquilino de la casa.",
            "index.html",
        ];
        assert_eq!(named(Some("Lees archivos."), &texts), IN_ENGLISH);
        let back = ["Who pays the rent?", "The tenant.", "¿Y la luz?"];
        assert_eq!(named(Some("Lees archivos."), &back), "");
    }

    #[test]
    fn no_se_repite() {
        let already = format!("Lees archivos.\n\n{IN_ENGLISH}\n\nUna habilidad.");
        assert_eq!(named(Some(&already), &["Who pays the rent?"]), "");
    }

    #[test]
    fn las_listas_no_comparten_palabras() {
        for word in ENGLISH {
            assert!(!SPANISH.contains(word) && !OTHERS.contains(word), "{word}");
        }
        for word in SPANISH {
            assert!(!OTHERS.contains(word), "{word}");
        }
    }
}
