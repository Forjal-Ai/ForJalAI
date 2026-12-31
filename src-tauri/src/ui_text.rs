//! Textos de la interfaz como códigos estables (T3b, fase 4b; decisión D6 A).
//!
//! # Qué es
//!
//! Rust no redacta frases para la interfaz: devuelve un **código estable**
//! con sus **datos** (`{ "code": "recommender.reason.downloadSize",
//! "params": { "gb": 34.4 } }`) y el front lo redacta en el idioma de la
//! interfaz (`src/i18n/zones/backend.*.ts`). Así Rust no sabe de idiomas,
//! las traducciones viven en un solo sitio y las cifras se escriben con el
//! formato de cada idioma («34,4» / «34.4»).
//!
//! # Registro
//!
//! Cada dominio declara sus códigos con el nombre y la clase de cada dato
//! (`UiCode`). Las pruebas comprueban que todo lo que se emite está
//! registrado con esos mismos datos, y el golden `ui_text_codes` publica el
//! registro completo: la prueba de TypeScript exige que los dos
//! diccionarios redacten cada código usando cada dato. Un código sin texto
//! no puede llegar a la interfaz sin que falle una prueba.
//!
//! Los registros (`eprintln!`, salida de los motores) no son interfaz y no
//! usan esto.

use serde::Serialize;
use std::collections::BTreeMap;

/// Un dato de un texto. Los números viajan como números: el front los
/// formatea en el idioma de la interfaz. Un dato también puede ser otro
/// texto con código (`Ui`): el front lo redacta en el mismo idioma antes de
/// componer el texto que lo contiene (p. ej. la prueba y el equipo de una
/// velocidad publicada dentro del valor de su criterio), o una lista de ellos
/// (`List`: partes que el front une con la puntuación de cada idioma, p. ej.
/// las tarjetas que no se usan o las frases de una estimación).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum UiParam {
    Int(i64),
    Number(f64),
    Text(String),
    Ui(Box<UiText>),
    List(Vec<UiText>),
}

/// Texto de la interfaz: código estable + datos.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UiText {
    pub code: &'static str,
    pub params: BTreeMap<&'static str, UiParam>,
}

/// Las cifras de un texto son siempre finitas (JSON no admite otras): la
/// igualdad es total y los informes que llevan textos conservan su `Eq`.
impl Eq for UiText {}

/// Forma para los registros (`eprintln!`) y los errores de Rust: el código y
/// sus datos. No es la frase de la interfaz (la redacta el front).
impl std::fmt::Display for UiText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)?;
        if self.params.is_empty() {
            return Ok(());
        }
        let params = serde_json::to_string(&self.params).map_err(|_| std::fmt::Error)?;
        write!(f, " {params}")
    }
}

impl UiText {
    pub fn new(code: &'static str) -> Self {
        Self {
            code,
            params: BTreeMap::new(),
        }
    }

    /// Un dato tal cual (mensaje del sistema operativo, salida de un proceso,
    /// nombre): no es prosa de la app y no se traduce.
    pub fn literal(text: impl Into<String>) -> Self {
        Self::new("common.data.literal").text("text", text)
    }

    /// Dato entero (conteos, tokens, páginas). Un valor fuera de rango
    /// (imposible en la práctica) se satura.
    pub fn int(mut self, name: &'static str, value: impl TryInto<i64>) -> Self {
        let value = value.try_into().unwrap_or(i64::MAX);
        self.params.insert(name, UiParam::Int(value));
        self
    }

    /// Dato numérico con decimales (gigabytes, velocidades).
    pub fn num(mut self, name: &'static str, value: f64) -> Self {
        self.params.insert(name, UiParam::Number(value));
        self
    }

    /// Dato de texto (nombres, rutas, identificadores, valores de datos).
    pub fn text(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.params.insert(name, UiParam::Text(value.into()));
        self
    }

    /// Dato que es otro texto con código (se redacta en el idioma de la
    /// interfaz, nunca viaja como frase).
    pub fn ui(mut self, name: &'static str, value: UiText) -> Self {
        self.params.insert(name, UiParam::Ui(Box::new(value)));
        self
    }

    /// Dato que es una lista de textos con código, en el orden en que se leen.
    pub fn list(mut self, name: &'static str, values: Vec<UiText>) -> Self {
        self.params.insert(name, UiParam::List(values));
        self
    }
}

/// Fuente documental fija de un dato de las tablas de conocimiento (T3b,
/// 4b-4): el código de su redacción y sus partes literales (ruta, sección,
/// cita, commit), que no se traducen. Es `const` para poder vivir en las
/// tablas; al salir hacia la interfaz se convierte con [`Cite::text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cite {
    code: &'static str,
    params: &'static [(&'static str, &'static str)],
}

impl Cite {
    /// Fuente cuya redacción entera está en el diccionario.
    pub const fn new(code: &'static str) -> Self {
        Self { code, params: &[] }
    }

    /// Fuente con partes literales.
    pub const fn with(code: &'static str, params: &'static [(&'static str, &'static str)]) -> Self {
        Self { code, params }
    }

    /// ¿Falta la redacción o alguna de sus partes?
    #[cfg(test)]
    pub fn is_blank(&self) -> bool {
        self.code.trim().is_empty() || self.params.iter().any(|(_, v)| v.trim().is_empty())
    }

    pub fn text(&self) -> UiText {
        self.params
            .iter()
            .fold(UiText::new(self.code), |text, (name, value)| {
                text.text(name, *value)
            })
    }
}

/// Solo en las pruebas: un motivo ficticio escrito a mano. En producción no
/// existe (una frase suelta no compila donde va un texto con código).
#[cfg(test)]
impl From<&str> for UiText {
    fn from(text: &str) -> Self {
        Self::literal(text)
    }
}

#[cfg(test)]
impl UiText {
    /// Un dato de texto (vacío si no lo lleva).
    pub fn param(&self, name: &str) -> String {
        match self.params.get(name) {
            Some(UiParam::Text(value)) => value.clone(),
            Some(UiParam::Int(value)) => value.to_string(),
            _ => String::new(),
        }
    }

    /// ¿Lleva este dato de texto o entero (suyo o de un texto anidado)?
    pub fn carries(&self, data: &str) -> bool {
        self.params.values().any(|param| match param {
            UiParam::Text(value) => value.contains(data),
            UiParam::Int(value) => value.to_string() == data,
            UiParam::Number(value) => value.to_string() == data,
            UiParam::Ui(text) => text.carries(data),
            UiParam::List(texts) => texts.iter().any(|text| text.carries(data)),
        })
    }

    /// ¿Es este código o lleva dentro (dato o lista) un texto con él?
    pub fn has(&self, code: &str) -> bool {
        self.code == code
            || self.params.values().any(|param| match param {
                UiParam::Ui(text) => text.has(code),
                UiParam::List(texts) => texts.iter().any(|text| text.has(code)),
                _ => false,
            })
    }
}

/// Clase de un dato registrado.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ParamKind {
    Int,
    Number,
    Text,
    /// Otro texto con código registrado (se comprueba también por dentro).
    UiText,
    /// Lista de textos con código registrados.
    UiTextList,
}

/// Un código registrado con sus datos.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub struct UiCode {
    pub code: &'static str,
    pub params: &'static [(&'static str, ParamKind)],
}

#[cfg(test)]
impl UiCode {
    pub const fn new(code: &'static str, params: &'static [(&'static str, ParamKind)]) -> Self {
        Self { code, params }
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[UiCode::new(
    "common.data.literal",
    &[("text", ParamKind::Text)],
)];

/// Registro completo, dominio por dominio.
#[cfg(test)]
pub fn all_codes() -> Vec<UiCode> {
    [
        crate::engines::recommender::UI_CODES,
        crate::engines::guided::UI_CODES,
        crate::engines::model_folders::UI_CODES,
        crate::engines::model_inventory::UI_CODES,
        crate::engines::model_catalog::UI_CODES,
        crate::engines::strata_models::UI_CODES,
        crate::engines::scope::UI_CODES,
        UI_CODES,
        crate::engines::adapter::UI_CODES,
        crate::engines::basalt_model_download::UI_CODES,
        crate::engines::catalog::UI_CODES,
        crate::engines::config::UI_CODES,
        crate::engines::dependencies::UI_CODES,
        crate::engines::discovery::UI_CODES,
        crate::engines::download::UI_CODES,
        crate::engines::error::UI_CODES,
        crate::engines::extract::UI_CODES,
        crate::engines::install::UI_CODES,
        crate::engines::llama::UI_CODES,
        crate::engines::llama::versions::UI_CODES,
        crate::engines::manifest::UI_CODES,
        crate::engines::model_families::UI_CODES,
        crate::engines::model_knowledge::UI_CODES,
        crate::engines::operation::UI_CODES,
        crate::engines::paths::UI_CODES,
        crate::engines::prepare::UI_CODES,
        crate::engines::registry::UI_CODES,
        crate::engines::requirements::UI_CODES,
        crate::engines::speed_test::UI_CODES,
        crate::engines::speed_test::tune_up::UI_CODES,
        crate::engines::speed_test_store::UI_CODES,
        crate::engines::split_proposal::UI_CODES,
        crate::engines::store::UI_CODES,
        crate::engines::strata::UI_CODES,
        crate::engines::strata_download::UI_CODES,
        crate::engines::strata_serve::UI_CODES,
        crate::engines::strata_service::UI_CODES,
        crate::engines::tuning::UI_CODES,
        crate::engines::tuning::strain::UI_CODES,
        crate::processes::diagnostics::UI_CODES,
        crate::processes::error::UI_CODES,
        crate::processes::ipc::UI_CODES,
        crate::processes::supervisor::UI_CODES,
        crate::system::dependencies::UI_CODES,
        crate::system::ipc::UI_CODES,
        crate::system::live::UI_CODES,
        crate::system::report::UI_CODES,
        crate::system::room::UI_CODES,
        crate::system::adapters::UI_CODES,
        crate::system::nvml::UI_CODES,
        crate::system::real::UI_CODES,
        crate::performance::UI_CODES,
        crate::project_links::UI_CODES,
        crate::closing::UI_CODES,
        crate::app_update::UI_CODES,
        crate::conversation_export::UI_CODES,
        crate::projects::open::UI_CODES,
        crate::documents::UI_CODES,
        crate::projects::write::UI_CODES,
        crate::runs::install::UI_CODES,
        crate::apps::UI_CODES,
        crate::apps::cards::UI_CODES,
        crate::apps::config::UI_CODES,
        crate::apps::confirm::UI_CODES,
        crate::apps::fetch::UI_CODES,
        crate::apps::install::UI_CODES,
        crate::apps::plan::UI_CODES,
        crate::apps::secrets::UI_CODES,
        crate::skills::UI_CODES,
        crate::skills::read::UI_CODES,
        crate::skills::shelf::UI_CODES,
    ]
    .concat()
}

/// Recorre un JSON serializado y devuelve los textos que no cumplen el
/// registro (código desconocido, datos que faltan o sobran, clase distinta).
/// Un objeto con exactamente `code` (cadena) y `params` (objeto) es un
/// `UiText`.
#[cfg(test)]
pub fn unregistered(value: &serde_json::Value) -> Vec<String> {
    let codes = all_codes();
    let mut problems = Vec::new();
    walk(value, &codes, &mut problems);
    problems
}

#[cfg(test)]
fn walk(value: &serde_json::Value, codes: &[UiCode], problems: &mut Vec<String>) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                walk(item, codes, problems);
            }
        }
        serde_json::Value::Object(map) => {
            if is_ui_text(value) {
                let code = map["code"].as_str().unwrap_or_default();
                let params = map["params"].as_object().expect("params es un objeto");
                match codes.iter().find(|c| c.code == code) {
                    None => problems.push(format!("código sin registrar: {code}")),
                    Some(registered) => {
                        let mut expected: Vec<&str> =
                            registered.params.iter().map(|(name, _)| *name).collect();
                        expected.sort_unstable();
                        let mut actual: Vec<&str> = params.keys().map(String::as_str).collect();
                        actual.sort_unstable();
                        if expected != actual {
                            problems.push(format!(
                                "{code}: datos {actual:?}, registrados {expected:?}"
                            ));
                        }
                        for (name, kind) in registered.params {
                            let ok = match (kind, params.get(*name)) {
                                (ParamKind::Int, Some(v)) => v.is_i64() || v.is_u64(),
                                (ParamKind::Number, Some(v)) => v.is_number(),
                                (ParamKind::Text, Some(v)) => v.is_string(),
                                (ParamKind::UiText, Some(v)) => is_ui_text(v),
                                (ParamKind::UiTextList, Some(v)) => v
                                    .as_array()
                                    .is_some_and(|items| items.iter().all(is_ui_text)),
                                (_, None) => true,
                            };
                            if !ok {
                                problems.push(format!("{code}: «{name}» no es {kind:?}"));
                            }
                        }
                    }
                }
                // Los datos que son textos con código se comprueban igual.
                for param in params.values() {
                    walk(param, codes, problems);
                }
            } else {
                for item in map.values() {
                    walk(item, codes, problems);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
fn is_ui_text(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|map| {
        map.len() == 2
            && map.get("code").is_some_and(serde_json::Value::is_string)
            && map.get("params").is_some_and(serde_json::Value::is_object)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_registro_no_repite_codigos_ni_datos() {
        let codes = all_codes();
        let mut seen = std::collections::BTreeSet::new();
        for code in &codes {
            assert!(seen.insert(code.code), "código repetido: {}", code.code);
            let mut names = std::collections::BTreeSet::new();
            for (name, _) in code.params {
                assert!(names.insert(*name), "{}: dato repetido «{name}»", code.code);
            }
            assert!(
                code.code.split('.').count() >= 3
                    && code
                        .code
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.'),
                "forma de código no válida: {}",
                code.code
            );
        }
    }

    #[test]
    fn un_texto_se_serializa_con_codigo_y_datos() {
        let text = UiText::new("recommender.reason.downloadSize")
            .num("gb", 34.4)
            .int("pages", 204)
            .text("engine", "Basalt");
        assert_eq!(
            serde_json::to_value(&text).unwrap(),
            serde_json::json!({
                "code": "recommender.reason.downloadSize",
                "params": { "engine": "Basalt", "gb": 34.4, "pages": 204 }
            })
        );
        // Sin datos: `params` vacío (misma forma siempre).
        assert_eq!(
            serde_json::to_value(UiText::new("a.b.c")).unwrap(),
            serde_json::json!({ "code": "a.b.c", "params": {} })
        );
    }

    #[test]
    fn la_comprobacion_detecta_codigos_y_datos_fuera_del_registro() {
        let value = serde_json::json!([
            { "code": "recommender.reason.downloaded", "params": {} },
            { "code": "no.existe.nunca", "params": {} },
            { "code": "recommender.reason.downloadSize", "params": {} },
            { "code": "recommender.reason.downloadSize", "params": { "gb": "34,4" } }
        ]);
        let problems = unregistered(&value);
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[0].contains("no.existe.nunca"));
        assert!(problems[1].contains("datos"));
        assert!(problems[2].contains("no es Number"));
    }

    #[test]
    fn un_dato_puede_ser_otro_texto_con_codigo_y_se_comprueba_por_dentro() {
        let text = UiText::new("recommender.value.publishedApplies")
            .num("tokensPerSecond", 445.0)
            .ui(
                "test",
                UiText::new("recommender.publishedTest.conversationDflash2Default"),
            )
            .ui(
                "hardware",
                UiText::new("recommender.publishedHardware.rtx5090At400W"),
            );
        let value = serde_json::to_value(&text).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "code": "recommender.value.publishedApplies",
                "params": {
                    "hardware": { "code": "recommender.publishedHardware.rtx5090At400W", "params": {} },
                    "test": { "code": "recommender.publishedTest.conversationDflash2Default", "params": {} },
                    "tokensPerSecond": 445.0
                }
            })
        );
        assert!(
            unregistered(&value).is_empty(),
            "{:?}",
            unregistered(&value)
        );
        // Una frase donde va un texto con código, o un código anidado sin
        // registrar, se detectan.
        let mut phrase = value.clone();
        phrase["params"]["test"] = serde_json::json!("conversación, DFlash 2");
        let problems = unregistered(&phrase);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("no es UiText"));
        let mut nested = value;
        nested["params"]["hardware"]["code"] = serde_json::json!("no.existe.nunca");
        let problems = unregistered(&nested);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("no.existe.nunca"));
    }

    #[test]
    fn un_dato_puede_ser_una_lista_de_textos_y_se_comprueba_por_dentro() {
        let text = UiText::new("guided.level.ram")
            .list(
                "parts",
                vec![
                    UiText::new("guided.level.ramExperts"),
                    UiText::new("guided.level.ramCache").int("bytes", 1024),
                ],
            )
            .int("poolMib", 4096)
            .int("ramReserveMib", 2048);
        assert!(text.has("guided.level.ramCache"));
        assert!(!text.has("guided.level.ramNgram"));
        let value = serde_json::to_value(&text).unwrap();
        assert_eq!(
            value["params"]["parts"],
            serde_json::json!([
                { "code": "guided.level.ramExperts", "params": {} },
                { "code": "guided.level.ramCache", "params": { "bytes": 1024 } }
            ])
        );
        assert!(
            unregistered(&value).is_empty(),
            "{:?}",
            unregistered(&value)
        );
        // Una frase suelta en la lista, o un código roto dentro, se detectan.
        let mut phrase = value.clone();
        phrase["params"]["parts"][0] = serde_json::json!("Expertos que no caben");
        let problems = unregistered(&phrase);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("no es UiTextList"));
        let mut nested = value;
        nested["params"]["parts"][1]["code"] = serde_json::json!("no.existe.nunca");
        assert_eq!(unregistered(&nested).len(), 1);
    }

    /// Los códigos que escribe cada módulo son los que registra: ni uno sin
    /// registrar (no tendría texto) ni uno registrado que ya nadie use. T3b
    /// 4b-3/4b-4: todos los módulos que escriben textos con código.
    #[test]
    fn cada_modulo_registra_los_codigos_que_escribe() {
        let sources = [
            include_str!("engines/adapter.rs"),
            include_str!("engines/basalt_model_download.rs"),
            include_str!("engines/catalog.rs"),
            include_str!("engines/config.rs"),
            include_str!("engines/dependencies.rs"),
            include_str!("engines/discovery.rs"),
            include_str!("engines/download.rs"),
            include_str!("engines/error.rs"),
            include_str!("engines/extract.rs"),
            include_str!("engines/guided.rs"),
            include_str!("engines/install.rs"),
            include_str!("engines/ipc.rs"),
            include_str!("engines/llama.rs"),
            include_str!("engines/llama/versions.rs"),
            include_str!("engines/manifest.rs"),
            include_str!("engines/model_families.rs"),
            include_str!("engines/model_folders.rs"),
            include_str!("engines/model_inventory.rs"),
            include_str!("engines/model_catalog.rs"),
            include_str!("engines/model_knowledge.rs"),
            include_str!("engines/operation.rs"),
            include_str!("engines/paths.rs"),
            include_str!("engines/prepare.rs"),
            include_str!("engines/recommender.rs"),
            include_str!("engines/registry.rs"),
            include_str!("engines/requirements.rs"),
            include_str!("engines/scope.rs"),
            include_str!("engines/speed_test.rs"),
            include_str!("engines/speed_test/tune_up.rs"),
            include_str!("engines/speed_test_store.rs"),
            include_str!("engines/split_proposal.rs"),
            include_str!("engines/store.rs"),
            include_str!("engines/strata.rs"),
            include_str!("engines/strata_download.rs"),
            include_str!("engines/strata_models.rs"),
            include_str!("engines/strata_serve.rs"),
            include_str!("engines/strata_service.rs"),
            include_str!("engines/tuning.rs"),
            include_str!("engines/tuning/strain.rs"),
            include_str!("processes/diagnostics.rs"),
            include_str!("processes/error.rs"),
            include_str!("processes/ipc.rs"),
            include_str!("processes/supervisor.rs"),
            include_str!("system/adapters.rs"),
            include_str!("system/dependencies.rs"),
            include_str!("system/ipc.rs"),
            include_str!("system/live.rs"),
            include_str!("system/nvml.rs"),
            include_str!("system/real.rs"),
            include_str!("system/report.rs"),
            include_str!("system/room.rs"),
            include_str!("performance.rs"),
            include_str!("project_links.rs"),
            include_str!("closing.rs"),
            include_str!("app_update.rs"),
            include_str!("conversation_export.rs"),
            include_str!("apps/cage.rs"),
            include_str!("apps/cards.rs"),
            include_str!("apps/config.rs"),
            include_str!("apps/confirm.rs"),
            include_str!("apps/fetch.rs"),
            include_str!("apps/install.rs"),
            include_str!("apps/plan.rs"),
            include_str!("apps/secrets.rs"),
            include_str!("documents/mod.rs"),
            include_str!("projects/open.rs"),
            include_str!("protected/apps.rs"),
            include_str!("protected/changes.rs"),
            include_str!("protected/documents.rs"),
            include_str!("protected/packages.rs"),
            include_str!("protected/projects.rs"),
            include_str!("protected/skills.rs"),
            include_str!("runs/install.rs"),
            include_str!("skills/read.rs"),
            include_str!("skills/shelf.rs"),
            include_str!("ui_text.rs"),
        ];
        let codes = all_codes();
        let domains: std::collections::BTreeSet<&str> = codes
            .iter()
            .map(|c| c.code.split('.').next().unwrap_or_default())
            .collect();
        let mut written = std::collections::BTreeSet::new();
        for source in sources {
            // Fuera las pruebas del módulo (bloque `mod tests` en columna 0,
            // esté donde esté) y el propio registro.
            let mut rest = source.replace("\r\n", "\n");
            while let Some(start) = rest.find("\nmod tests {") {
                let end = rest[start..]
                    .find("\n}\n")
                    .map_or(rest.len(), |offset| start + offset + 3);
                rest.replace_range(start..end, "");
            }
            while let Some(start) = rest.find("pub const UI_CODES") {
                let tail = &rest[start..];
                let end = tail
                    .find("\n];")
                    .or(tail.find("\n    ]\n}"))
                    .map_or(rest.len(), |offset| start + offset + 3);
                rest.replace_range(start..end, "");
            }
            written.extend(
                rest.split('"')
                    .filter(|text| {
                        text.split('.').count() == 3
                            && domains.contains(text.split('.').next().unwrap_or_default())
                            && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
                    })
                    .map(str::to_string),
            );
        }
        let registered: std::collections::BTreeSet<String> =
            codes.iter().map(|c| c.code.to_string()).collect();
        let unregistered: Vec<_> = written.difference(&registered).collect();
        let unused: Vec<_> = registered.difference(&written).collect();
        assert!(
            unregistered.is_empty() && unused.is_empty(),
            "sin registrar: {unregistered:?}; sin usar: {unused:?}"
        );
    }

    /// Contrato publicado: el registro completo (lo lee la prueba de TS que
    /// exige un texto en cada idioma para cada código).
    #[test]
    fn golden_del_registro_de_codigos() {
        let codes: Vec<serde_json::Value> = all_codes()
            .iter()
            .map(|code| {
                let params: serde_json::Map<String, serde_json::Value> = code
                    .params
                    .iter()
                    .map(|(name, kind)| {
                        (
                            (*name).to_string(),
                            serde_json::to_value(kind).expect("clase serializable"),
                        )
                    })
                    .collect();
                serde_json::json!({ "code": code.code, "params": params })
            })
            .collect();
        crate::engines::golden::assert_golden("ui_text_codes", &codes);
    }
}
