//! Qué sabe hacer el modelo cargado, según su propio motor (T10, fase 2; decisión 152).
//!
//! Los tres motores cuentan lo mismo que llama.cpp en `/props`: la plantilla del modelo y lo
//! que admite (`chat_template_caps`). Lo que no digan no se supone, y ForJalAI no lo ofrece.
//! Comprobado con los servidores de Strata 0.2.34 y de Basalt 0.11.0 y los motores de prueba
//! que traen.

use serde_json::{Value, json};

use super::chat::Thinking;
use super::http::LocalHttpClient;
use super::types::EngineModel;

/// Lo que cuenta el motor en `/props`; `None` si no contesta o no lo tiene.
pub(super) async fn props(http: &LocalHttpClient, port: u16) -> Option<Value> {
    http.get_json(port, "/props").await.ok().map(|it| it.json)
}

/// ¿Tiene la plantilla del modelo sitio para ofrecer herramientas y para lo que el modelo pide
/// con ellas? `None` = el motor no lo dice. Basalt solo da lo segundo.
pub(super) fn uses_tools(props: &Value) -> Option<bool> {
    let caps = props.get("chat_template_caps")?;
    let has = |key: &str| caps.get(key).and_then(Value::as_bool);
    Some(has("supports_tool_calls")? && has("supports_tools").unwrap_or(true))
}

/// ¿Ve imágenes? Solo si se le ha arrancado con lo que hace falta (`--mmproj`).
pub(super) fn sees(props: &Value) -> bool {
    props.pointer("/modalities/vision").and_then(Value::as_bool) == Some(true)
}

fn template(props: &Value) -> &str {
    let template = props.get("chat_template").and_then(Value::as_str);
    template.unwrap_or_default()
}

/// Qué se le puede pedir al modelo cargado al pensar, aparte de lo normal.
///
/// Se le pregunta al motor, que enseña la petición que escribiría con cada nivel: si sale la
/// misma que sin pedir nada, o la rechaza, ofrecerlo sería mentir. Con Qwen3.8 27B, «a fondo»
/// es ya lo que hace por su cuenta.
///
/// Que cambie no basta para «nada»: gpt-oss lo escribe y sigue pensando. Solo vale si la
/// plantilla sabe apagarlo (`enable_thinking`).
pub(super) async fn by_writing(http: &LocalHttpClient, port: u16, props: &Value) -> Vec<Thinking> {
    let written = async |level: Option<Thinking>| {
        let mut body = json!({ "messages": [{ "role": "user", "content": "." }] });
        if let Some(level) = level {
            body["reasoning_effort"] = level.effort().into();
        }
        let answer = http.post_json(port, "/apply-template", &body).await.ok()?;
        Some(answer.json.get("prompt")?.as_str()?.to_string())
    };
    let can_turn_off = template(props).contains("enable_thinking");
    let mut options = Vec::new();
    let Some(normal) = written(None).await else {
        return options;
    };
    for level in [Thinking::Off, Thinking::Deep] {
        if level == Thinking::Off && !can_turn_off {
            continue;
        }
        if written(Some(level))
            .await
            .is_some_and(|text| text != normal)
        {
            options.push(level);
        }
    }
    options
}

/// Lo mismo para Strata, que no enseña la petición, pero sí la plantilla. Su servidor traduce
/// «none» a como se apague cada familia; «high» solo cambia algo en la de Inkling, que si no
/// se le dice nada piensa poco. En las demás es lo que ya hacen, o no se sabe.
pub(super) fn by_template(props: &Value) -> Vec<Thinking> {
    let template = template(props);
    let inkling = [
        "<|content_invoke_tool_json|>",
        "tool_declare<|content_xml|>",
    ];
    let is_inkling = inkling.iter().any(|mark| template.contains(mark));
    let switches = ["enable_thinking", "no_think"];
    let can_turn_off = is_inkling || switches.iter().any(|mark| template.contains(mark));
    let off = can_turn_off.then_some(Thinking::Off);
    off.into_iter()
        .chain(is_inkling.then_some(Thinking::Deep))
        .collect()
}

/// Lo apunta en los modelos que están cargados: los demás no son los que contestan.
pub(super) fn declare(models: &mut [EngineModel], props: &Value, thinking: &[Thinking]) {
    let tools = uses_tools(props);
    for model in models.iter_mut().filter(|model| is_loaded(model)) {
        model.tools = tools;
        model.thinking = thinking.to_vec();
    }
}

pub(super) fn is_loaded(model: &EngineModel) -> bool {
    let loaded = model
        .status
        .as_deref()
        .is_none_or(|status| status == "loaded");
    loaded && model.asleep != Some(true)
}

#[cfg(test)]
mod tests;
