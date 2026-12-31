//! La ficha de cada aplicación (T9, fase 2b): `apps/<nombre>.json`, junto a los perfiles.
//!
//! Dice qué es, qué puede tocar, qué herramientas eligió el usuario y qué orden confirmó.
//! Sin claves: de sus variables solo están los nombres. Los programas están aparte
//! ([`super::install`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::cage::Access;
use super::client::{Era, RemoteTool};
use crate::skills::slug;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

const SCHEMA: u32 = 1;
/// El nombre entra en el del contenedor, que no puede pasar de 64 letras, y delante del
/// de cada herramienta.
const MAX_ID: usize = 32;
/// El interruptor general.
const SETTINGS: &str = "_ajustes.json";

/// Las que ForJalAI ofrece ya preparadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Which {
    Documents,
    Internet,
    Context7,
}

/// De dónde salió.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Origin {
    Npm {
        package: String,
        version: String,
    },
    PyPi {
        package: String,
        version: String,
    },
    /// Ya estaba en el equipo: no se instaló ni se borra.
    Here,
}

/// Con qué se arranca.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Start {
    Program {
        path: String,
    },
    /// Con Node. `entry`: el guion de su paquete; si no, va entre los argumentos.
    Node {
        entry: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Folder {
    pub path: String,
    pub access: Access,
}

/// Una de sus herramientas, como estaba cuando el usuario la miró.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KnownTool {
    pub tool: RemoteTool,
    /// El modelo la puede pedir.
    pub chosen: bool,
    /// Ha cambiado: no se usa hasta que se mire.
    #[serde(default)]
    pub changed: Option<Changed>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "tool", rename_all = "camelCase")]
pub(crate) enum Changed {
    /// Ahora es así.
    Now(RemoteTool),
    /// Ya no la tiene.
    Gone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Card {
    pub schema: u32,
    /// Como la conocen el modelo y el disco: minúsculas, cifras y guiones.
    pub id: String,
    /// Como la llama el usuario.
    pub name: String,
    pub ready: Option<Which>,
    pub origin: Origin,
    pub start: Option<Start>,
    /// `{carpeta}` se cambia por cada una de las suyas, en las preparadas.
    pub args: Vec<String>,
    /// Cuál de los programas de su paquete, si lo decía su configuración.
    #[serde(default)]
    pub command: Option<String>,
    pub variables: Vec<String>,
    pub caged: bool,
    pub internet: bool,
    pub folders: Vec<Folder>,
    /// Las del equipo que se le han dejado leer porque está ahí su programa. Lo que ya no
    /// haga falta se retira por esta lista: su orden puede haber cambiado.
    #[serde(default)]
    pub granted: Vec<String>,
    /// Sube cada vez que cambia una de sus claves.
    #[serde(default)]
    pub keys: u64,
    pub era: Option<Era>,
    pub tools: Vec<KnownTool>,
    /// La huella de la orden que confirmó el usuario en la ventana de Windows.
    pub confirmed: Option<String>,
    /// Lo que ocupa en el disco.
    pub bytes: u64,
    pub added_at_ms: i64,
}

impl Card {
    /// Una sin instalar ni confirmar.
    pub(crate) fn new(id: String, name: String, origin: Origin, now_ms: i64) -> Self {
        Self {
            schema: SCHEMA,
            id,
            name,
            ready: None,
            origin,
            start: None,
            args: Vec::new(),
            command: None,
            variables: Vec::new(),
            caged: true,
            internet: false,
            folders: Vec::new(),
            granted: Vec::new(),
            keys: 0,
            era: None,
            tools: Vec::new(),
            confirmed: None,
            bytes: 0,
            added_at_ms: now_ms,
        }
    }

    /// Las que puede pedir el modelo ahora mismo.
    pub(crate) fn usable(&self) -> impl Iterator<Item = &RemoteTool> {
        self.tools
            .iter()
            .filter(|known| known.chosen && known.changed.is_none())
            .map(|known| &known.tool)
    }

    /// Alguna de las elegidas ya no es la que se miró.
    pub(crate) fn has_changed(&self) -> bool {
        self.tools
            .iter()
            .any(|known| known.chosen && known.changed.is_some())
    }

    /// ¿Arranca igual que `other`, y con la misma confirmación? El nombre y lo elegido no
    /// cuentan.
    pub(crate) fn starts_like(&self, other: &Card) -> bool {
        let of = |card: &Card| {
            let Card {
                start,
                args,
                variables,
                folders,
                confirmed,
                ..
            } = card.clone();
            let how = (card.added_at_ms, card.caged, card.internet, card.keys);
            (how, start, args, variables, folders, confirmed)
        };
        of(self) == of(other)
    }

    /// Puede sacar datos del equipo. Encerrada, lo decide su permiso y lo cumple Windows;
    /// sin encerrar, cuenta siempre como que sí.
    pub(crate) fn can_send(&self) -> bool {
        self.internet || !self.caged
    }

    /// Compara lo que ofrece ahora con lo que se conocía. Lo elegido que ha cambiado se
    /// aparta; de lo demás vale lo nuevo, que es lo que se verá al ir a elegir.
    pub(crate) fn meet(&mut self, now: &[RemoteTool]) {
        let before = std::mem::take(&mut self.tools);
        let mut tools: Vec<KnownTool> = Vec::new();
        for tool in now {
            let known = before.iter().find(|known| known.tool.name == tool.name);
            tools.push(match known {
                Some(known) if known.chosen => KnownTool {
                    changed: (known.tool.fingerprint() != tool.fingerprint())
                        .then(|| Changed::Now(tool.clone())),
                    ..known.clone()
                },
                _ => KnownTool {
                    tool: tool.clone(),
                    chosen: false,
                    changed: None,
                },
            });
        }
        // Las elegidas que ya no están, al final: el usuario tiene que saberlo.
        tools.extend(
            before
                .into_iter()
                .filter(|known| {
                    known.chosen && !now.iter().any(|tool| tool.name == known.tool.name)
                })
                .map(|known| KnownTool {
                    changed: Some(Changed::Gone),
                    ..known
                }),
        );
        self.tools = tools;
    }

    /// El usuario las ha mirado y elige estas. De las que habían cambiado vale lo que ha
    /// visto, que es como son ahora.
    pub(crate) fn choose(&mut self, names: &[String]) {
        self.tools = std::mem::take(&mut self.tools)
            .into_iter()
            .filter_map(|known| {
                let tool = match known.changed {
                    Some(Changed::Gone) => return None,
                    Some(Changed::Now(tool)) => tool,
                    None => known.tool,
                };
                Some(KnownTool {
                    chosen: names.contains(&tool.name),
                    tool,
                    changed: None,
                })
            })
            .collect();
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Cards {
    folder: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    on: bool,
}

fn not_saved(error: std::io::Error) -> UiText {
    UiText::new("app.error.notSaved").text("error", error.to_string())
}

impl Cards {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// El identificador entra en rutas: solo vale uno que haya hecho [`Cards::free_id`].
    fn path(&self, id: &str) -> Option<PathBuf> {
        (slug(id).as_deref() == Some(id)).then(|| self.folder.join(format!("{id}.json")))
    }

    fn write(&self, path: &Path, value: &impl Serialize) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        let partial = path.with_extension("nueva");
        std::fs::write(&partial, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(partial, path)
    }

    /// Todas, por el orden en que se añadieron.
    pub(crate) fn all(&self) -> Vec<Card> {
        let entries = std::fs::read_dir(&self.folder).into_iter().flatten();
        let mut cards: Vec<Card> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                self.get(name.strip_suffix(".json")?)
            })
            .collect();
        cards.sort_by(|one, other| (one.added_at_ms, &one.id).cmp(&(other.added_at_ms, &other.id)));
        cards
    }

    pub(crate) fn get(&self, id: &str) -> Option<Card> {
        let bytes = std::fs::read(self.path(id)?).ok()?;
        let card: Card = serde_json::from_slice(&bytes).ok()?;
        (card.schema == SCHEMA && card.id == id).then_some(card)
    }

    pub(crate) fn save(&self, card: &Card) -> Result<(), UiText> {
        let path = self
            .path(&card.id)
            .ok_or_else(|| UiText::new("app.error.noName"))?;
        self.write(&path, card).map_err(not_saved)
    }

    pub(crate) fn remove(&self, id: &str) -> Result<(), UiText> {
        match self.path(id).map(std::fs::remove_file) {
            Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(not_saved(error))
            }
            _ => Ok(()),
        }
    }

    /// Un identificador que no use ninguna otra.
    pub(crate) fn free_id(&self, name: &str) -> Result<String, UiText> {
        let base = slug(name).ok_or_else(|| UiText::new("app.error.noName"))?;
        let base: String = base.chars().take(MAX_ID).collect();
        let base = base.trim_end_matches('-');
        (1..100)
            .map(|n| {
                if n == 1 {
                    base.to_string()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|id| self.path(id).is_some_and(|path| !path.exists()))
            .ok_or_else(|| UiText::new("app.error.noName"))
    }

    /// ¿Se dejan usar aplicaciones? Mientras no se diga otra cosa, sí: ninguna hace nada
    /// si no se enciende en una conversación. Si se dijo y no se puede leer, no.
    pub(crate) fn are_on(&self) -> bool {
        match std::fs::read(self.folder.join(SETTINGS)) {
            Ok(bytes) => serde_json::from_slice(&bytes).is_ok_and(|settings: Settings| settings.on),
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
    }

    pub(crate) fn switch(&self, on: bool) -> Result<(), UiText> {
        self.write(&self.folder.join(SETTINGS), &Settings { on })
            .map_err(not_saved)
    }
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("app.error.noName", &[]),
    UiCode::new("app.error.notSaved", &[("error", ParamKind::Text)]),
];

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::projects::disk::tests::TempDir;

    fn tool(name: &str, about: &str) -> RemoteTool {
        RemoteTool {
            name: name.to_string(),
            about: about.to_string(),
            schema: json!({ "type": "object" }),
            says_read_only: false,
        }
    }

    fn card(id: &str) -> Card {
        Card::new(id.to_string(), id.to_string(), Origin::Here, 1)
    }

    #[test]
    fn una_ficha_vuelve_como_se_guardo_y_cada_una_tiene_su_nombre() {
        let dir = TempDir::new("fichas");
        let cards = Cards::new(dir.0.join("apps"));
        assert!(cards.all().is_empty() && cards.are_on());
        let id = cards.free_id("Mis Documentos (Pérez)").unwrap();
        assert_eq!(id, "mis-documentos-perez");
        let mut one = card(&id);
        one.start = Some(Start::Node {
            entry: Some("a.js".to_string()),
        });
        one.folders = vec![Folder {
            path: r"C:\Contratos".to_string(),
            access: Access::Change,
        }];
        one.meet(&[tool("leer", "Lee.")]);
        cards.save(&one).unwrap();
        assert_eq!(cards.get(&id).as_ref(), Some(&one));
        assert_eq!(
            cards.free_id("mis documentos perez").unwrap(),
            "mis-documentos-perez-2"
        );
        let long = cards.free_id(&"una muy larga ".repeat(9)).unwrap();
        assert!(long.len() <= MAX_ID && !long.ends_with('-'), "{long}");
        assert_eq!(cards.free_id("¿?").unwrap_err().code, "app.error.noName");
        // Ni una ruta, ni los ajustes, son una aplicación.
        assert!(cards.get("..\\otra").is_none() && cards.get("_ajustes").is_none());
        cards.switch(false).unwrap();
        assert!(!cards.are_on() && cards.all().len() == 1);
        cards.remove(&id).unwrap();
        cards.remove(&id).unwrap();
        assert!(cards.all().is_empty());
    }

    #[test]
    fn lo_elegido_que_cambia_se_aparta_hasta_que_se_mire() {
        let mut card = card("a");
        card.meet(&[tool("uno", "1"), tool("dos", "2"), tool("tres", "3")]);
        assert_eq!(card.usable().count(), 0, "ninguna viene elegida");
        card.choose(&["uno".to_string(), "dos".to_string()]);
        let names = |card: &Card| {
            let usable: Vec<String> = card.usable().map(|tool| tool.name.clone()).collect();
            usable.join(" ")
        };
        assert_eq!(names(&card), "uno dos");
        assert!(!card.has_changed());

        // Cambia una elegida, desaparece otra y cambia una que no se había elegido.
        let now = [
            tool("uno", "otra cosa"),
            tool("tres", "33"),
            tool("cuatro", "4"),
        ];
        card.meet(&now);
        assert!(card.has_changed());
        assert_eq!(names(&card), "");
        let changes: Vec<bool> = card
            .tools
            .iter()
            .map(|known| known.changed.is_some())
            .collect();
        assert_eq!(changes, [true, false, false, true]);
        assert_eq!(card.tools[0].tool.about, "1", "se recuerda la que se miró");
        assert_eq!(card.tools[1].tool.about, "33");
        // Si vuelve a ser la de antes, vuelve a valer.
        let mut back = card.clone();
        back.meet(&[tool("uno", "1"), tool("dos", "2")]);
        assert_eq!(names(&back), "uno dos");

        card.choose(&["uno".to_string()]);
        assert!(!card.has_changed());
        assert_eq!((names(&card).as_str(), card.tools.len()), ("uno", 3));
        assert_eq!(card.tools[0].tool.about, "otra cosa");
    }

    #[test]
    fn sin_encerrar_cuenta_como_que_usa_internet() {
        let mut card = card("a");
        assert!(!card.can_send());
        card.internet = true;
        assert!(card.can_send());
        card.internet = false;
        card.caged = false;
        assert!(card.can_send());
    }
}
