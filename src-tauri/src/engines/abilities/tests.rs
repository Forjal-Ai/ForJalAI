use super::*;
use crate::engines::http::test_server;

/// Lo que contestan de verdad sus servidores, con el motor de prueba que traen (2026-12-25).
fn strata(template: &str) -> Value {
    json!({
        "default_generation_settings": { "n_ctx": 32_768, "params": { "n_predict": -1 } },
        "total_slots": 1,
        "model_alias": "qwen3.8-flash-next",
        "chat_template": template,
        "chat_template_caps": {
            "supports_tools": true,
            "supports_tool_calls": true,
            "supports_system_role": true,
            "supports_parallel_tool_calls": true,
            "supports_preserve_reasoning": true,
        },
        "modalities": { "vision": false },
        "is_sleeping": false,
    })
}

fn basalt(calls: bool) -> Value {
    json!({
        "default_generation_settings": { "n_ctx": 32_768, "params": { "n_predict": -1 } },
        "model_alias": "basalt",
        "chat_template": "{% if enable_thinking %}<think>{% endif %}",
        "chat_template_caps": {
            "supports_tool_calls": calls,
            "supports_parallel_tool_calls": calls,
            "supports_reasoning_effort": true,
            "supports_system_role": true,
            "supports_preserve_reasoning": true,
        },
    })
}

fn model(id: &str, status: Option<&str>, asleep: Option<bool>) -> EngineModel {
    EngineModel {
        id: id.into(),
        created: None,
        owned_by: None,
        status: status.map(str::to_string),
        asleep,
        context_tokens: Some(32_768),
        input_modalities: None,
        output_modalities: None,
        thinking: Vec::new(),
        tools: None,
    }
}

#[test]
fn las_herramientas_las_dice_el_motor_y_lo_que_no_dice_no_se_supone() {
    assert_eq!(uses_tools(&strata("")), Some(true));
    // Basalt no da «supports_tools».
    assert_eq!(uses_tools(&basalt(true)), Some(true));
    assert_eq!(uses_tools(&basalt(false)), Some(false));
    // La plantilla no tiene dónde ofrecerlas.
    let caps = json!({ "supports_tools": false, "supports_tool_calls": true });
    let props = json!({ "chat_template_caps": caps });
    assert_eq!(uses_tools(&props), Some(false));
    for silent in [
        json!({}),
        json!({ "chat_template_caps": {} }),
        json!({ "chat_template_caps": { "supports_tools": true } }),
        json!({ "chat_template_caps": { "supports_tool_calls": "sí" } }),
    ] {
        assert_eq!(uses_tools(&silent), None, "{silent}");
    }
}

#[test]
fn con_strata_se_puede_apagar_lo_que_su_plantilla_sabe_apagar() {
    let options = |template: &str| by_template(&strata(template));
    let qwen = "{%- if enable_thinking is defined and not enable_thinking %}";
    assert_eq!(options(qwen), [Thinking::Off]);
    // Hy4-Flash.
    assert_eq!(options("reasoning_effort == 'no_think'"), [Thinking::Off]);
    // Inkling piensa poco si no se le dice nada.
    let inkling = "{{ name }}<|content_invoke_tool_json|>";
    assert_eq!(options(inkling), [Thinking::Off, Thinking::Deep]);
    // Sin nada de eso no se ofrece: no se sabe si haría algo.
    assert!(options("{{ messages }}").is_empty());
    assert!(by_template(&json!({})).is_empty());
}

#[test]
fn se_apunta_solo_en_los_modelos_cargados() {
    let mut models = vec![
        model("cargado", Some("loaded"), Some(false)),
        model("sin-decirlo", None, None),
        model("dormido", Some("loaded"), Some(true)),
        model("en-disco", Some("unloaded"), None),
    ];
    declare(&mut models, &strata(""), &[Thinking::Off]);
    let known: Vec<_> = models
        .iter()
        .map(|model| (model.tools, model.thinking.len()))
        .collect();
    assert_eq!(
        known,
        [(Some(true), 1), (Some(true), 1), (None, 0), (None, 0)]
    );
}

/// El servicio entero, con las respuestas de sus servidores. La de `/apply-template` depende de
/// lo que se le pide.
fn service(
    engine: &'static str,
    props: Value,
    prompt: impl Fn(&Value) -> Option<String> + Send + 'static,
) -> u16 {
    let ok = |body: &Value| {
        test_server::full_response("200 OK", "application/json", body.to_string().as_bytes())
    };
    let models = json!({ "data": [{
        "id": "el-modelo",
        "owned_by": engine,
        "status": { "value": "loaded" },
        "meta": { "n_ctx": 32_768 },
    }] });
    test_server::spawn_capturing(move |_, path, body| match path {
        "/v1/models" => ok(&models),
        "/health" => ok(&json!({ "status": "ok", "service": engine, "loaded": true })),
        "/props" => ok(&props),
        "/apply-template" => {
            let asked = serde_json::from_str(body).unwrap_or_default();
            match prompt(&asked) {
                Some(prompt) => ok(&json!({ "prompt": prompt })),
                None => test_server::full_response("400 Bad Request", "application/json", b"{}"),
            }
        }
        _ => test_server::full_response("404 Not Found", "application/json", b"{}"),
    })
    .0
}

#[tokio::test]
async fn strata_y_basalt_dicen_lo_que_sabe_hacer_su_modelo() {
    // Strata no enseña la petición: 404, y se mira la plantilla.
    let port = service("strata", strata("{% if enable_thinking %}"), |_| None);
    let model = &crate::engines::strata_serve::check(port).await.models[0];
    assert_eq!(
        (model.tools, &model.thinking[..]),
        (Some(true), &[Thinking::Off][..])
    );

    // Basalt sí: «none» la cambia y «high» es ya lo que hace.
    let port = service("basalt", basalt(true), |asked| {
        Some(match asked["reasoning_effort"].as_str() {
            Some("none") => "<think>\n\n</think>".to_string(),
            _ => "<think>".to_string(),
        })
    });
    let model = &crate::engines::basalt::check(port).await.models[0];
    assert_eq!(
        (model.tools, &model.thinking[..]),
        (Some(true), &[Thinking::Off][..])
    );

    // Uno que no lo dice sigue sirviendo para el Chat, sin ofrecer nada más.
    let port = service("basalt", json!({}), |_| None);
    let check = crate::engines::basalt::check(port).await;
    assert_eq!(check.error_code, None);
    assert_eq!(
        (check.models[0].tools, check.models[0].thinking.len()),
        (None, 0)
    );
}

/// T13: lo dice el motor en marcha, no el nombre del modelo.
#[test]
fn ve_imagenes_solo_si_lo_dice_el_motor() {
    assert!(sees(
        &json!({ "modalities": { "vision": true, "audio": false } })
    ));
    for props in [
        json!({ "modalities": { "vision": false } }),
        json!({ "modalities": { "vision": "true" } }),
        json!({ "modalities": {} }),
        json!({}),
    ] {
        assert!(!sees(&props), "{props}");
    }
}
