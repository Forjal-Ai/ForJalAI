//! Adaptador del motor Basalt: interpreta su API de solo lectura.
//!
//! Fuentes usadas (verificadas contra el servidor de desarrollo, sin
//! peticiones de generación):
//! - `GET /v1/models` → lista de modelos (`{ "object": "list", "data": [...] }`).
//! - `GET /health`    → identidad verificable mediante el campo `service`.
//!
//! La existencia de una API compatible con OpenAI no implica que el motor sea
//! Basalt: `owned_by` es un autorreporte del servidor. Solo `/health` con
//! `service == "basalt"` se considera identidad verificada; si `/health` no
//! está disponible, la identidad queda como `notChecked`.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::abilities;
use super::error::EngineError;
use super::http::{LocalHttpClient, build_url};
use super::types::{EngineCheckResult, EngineModel, ServerIdentity};

/// Identificador del motor configurado en la aplicación.
pub const ENGINE_ID: &str = "basalt";

pub(crate) const MODELS_PATH: &str = "/v1/models";
const HEALTH_PATH: &str = "/health";

/// Comprueba la API de Basalt en el puerto indicado (solo lectura).
/// Nunca devuelve `Err`: los fallos viajan dentro del resultado para que la
/// interfaz pueda mostrarlos sin interrumpir la aplicación.
pub async fn check(port: u16) -> EngineCheckResult {
    let http = LocalHttpClient::new();
    check_with(&http, port).await
}

/// Núcleo de la comprobación, con el cliente inyectado para poder probarse
/// con tiempos de espera reducidos.
async fn check_with(http: &LocalHttpClient, port: u16) -> EngineCheckResult {
    let checked_at_ms = checked_at_ms();
    let url = build_url(port, MODELS_PATH);

    let response = match http.get_json(port, MODELS_PATH).await {
        Ok(response) => response,
        Err(error) => {
            // Errores de conexión pura (sin respuesta HTTP) dejan el motor
            // como no accesible; los demás significan que algo respondió
            // pero la API no es válida.
            let reachable = !matches!(error, EngineError::Unreachable | EngineError::Timeout);
            return EngineCheckResult {
                engine: ENGINE_ID.to_string(),
                url,
                reachable,
                http_status: match error {
                    EngineError::HttpStatus(code) => Some(code),
                    _ => None,
                },
                identity: ServerIdentity::NotChecked,
                models: Vec::new(),
                checked_at_ms,
                error_code: Some(error.code().to_string()),
                error: Some(error.text()),
            };
        }
    };

    let mut models = match parse_models(&response.json) {
        Ok(models) => models,
        Err(error) => {
            return EngineCheckResult {
                engine: ENGINE_ID.to_string(),
                url,
                reachable: true,
                http_status: Some(response.status),
                identity: ServerIdentity::NotChecked,
                models: Vec::new(),
                checked_at_ms,
                error_code: Some(error.code().to_string()),
                error: Some(error.text()),
            };
        }
    };

    // Mejor esfuerzo: verificar identidad sin que un fallo de /health
    // invalide la comprobación principal de modelos.
    let identity = match http.get_json(port, HEALTH_PATH).await {
        Ok(health) => identity_from_health(&health.json),
        Err(_) => ServerIdentity::NotChecked,
    };
    // Mejor esfuerzo también: sin esto, solo no se ofrece Programar ni «Piensa».
    if identity == ServerIdentity::Verified
        && models.iter().any(abilities::is_loaded)
        && let Some(props) = abilities::props(http, port).await
    {
        let thinking = abilities::by_writing(http, port, &props).await;
        abilities::declare(&mut models, &props, &thinking);
    }

    EngineCheckResult {
        engine: ENGINE_ID.to_string(),
        url,
        reachable: true,
        http_status: Some(response.status),
        identity,
        models,
        checked_at_ms,
        error_code: None,
        error: None,
    }
}

/// Claves del cuerpo de `/v1/models` que pueden contener la colección de
/// modelos, en orden de prioridad. Basalt 0.5.7 publica la lista en `data`;
/// otras versiones/hornos repiten o complementan la colección en `models`.
const MODELS_COLLECTIONS: [&str; 2] = ["data", "models"];

/// Extrae la lista de modelos del cuerpo de `/v1/models`.
///
/// Se parsean **ambas** colecciones (`data` y `models`) y se fusionan
/// eliminando duplicados por `id` (gana la primera aparición: `data` es la
/// colección canónica de esta API). Ningún modelo puede aparecer dos veces,
/// aunque el motor lo declare en las dos.
///
/// Una respuesta sin modelos (`data: []`) es válida y produce una lista vacía;
/// lo que no es válido es un cuerpo sin ninguna de las dos colecciones.
pub fn parse_models(json: &Value) -> Result<Vec<EngineModel>, EngineError> {
    let mut models: Vec<EngineModel> = Vec::new();
    let mut any_collection = false;
    for key in MODELS_COLLECTIONS {
        let Some(entries) = json.get(key).and_then(Value::as_array) else {
            continue;
        };
        any_collection = true;
        for entry in entries {
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .ok_or(EngineError::BadStructure)?;
            if models.iter().any(|existing| existing.id == id) {
                continue;
            }
            models.push(EngineModel {
                id: id.to_string(),
                created: entry.get("created").and_then(Value::as_i64),
                owned_by: entry
                    .get("owned_by")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                status: entry
                    .get("status")
                    .and_then(|status| status.get("value"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
                asleep: entry.get("asleep").and_then(Value::as_bool),
                context_tokens: entry
                    .get("meta")
                    .and_then(|meta| meta.get("n_ctx"))
                    .and_then(Value::as_i64),
                input_modalities: parse_modalities(entry, "input_modalities"),
                output_modalities: parse_modalities(entry, "output_modalities"),
                thinking: Vec::new(),
                tools: None,
            });
        }
    }
    if !any_collection {
        return Err(EngineError::BadStructure);
    }
    Ok(models)
}

/// Modalidades declaradas por el motor en `architecture.{key}`. `None` = el
/// motor no las reporta (se desconocen, nunca se interpretan como
/// incompatibilidad). Un array presente se respeta tal cual, incluso vacío.
fn parse_modalities(entry: &Value, key: &str) -> Option<Vec<String>> {
    entry
        .get("architecture")
        .and_then(|architecture| architecture.get(key))
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
}

/// Interpreta el campo `service` de `/health`.
fn identity_from_health(json: &Value) -> ServerIdentity {
    match json.get("service").and_then(Value::as_str) {
        Some("basalt") => ServerIdentity::Verified,
        // Respondió a /health pero no declara ser Basalt (o no declara nada).
        _ => ServerIdentity::Mismatch,
    }
}

fn checked_at_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

/// Versión visible para otros módulos del crate (el comando `engine_check`
/// necesita la misma marca de tiempo en su ruta de fallo declarado).
pub(crate) fn now_ms() -> u64 {
    checked_at_ms()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parsea_la_respuesta_real_de_basalt() {
        // Copia fiel de la respuesta obtenida del servidor de desarrollo.
        let value = json!({
            "object": "list",
            "data": [{
                "id": "Qwen3.8-Flash-Next UD-IQ2_XS",
                "object": "model",
                "created": 1795899167,
                "owned_by": "basalt",
                "status": { "value": "loaded" },
                "asleep": false,
                "meta": { "n_ctx": 131072 },
                "architecture": { "input_modalities": ["text"], "output_modalities": ["text"] }
            }],
            "models": []
        });
        let models = parse_models(&value).expect("debería parsear la respuesta de Basalt");
        assert_eq!(models.len(), 1);
        let model = &models[0];
        assert_eq!(model.id, "Qwen3.8-Flash-Next UD-IQ2_XS");
        assert_eq!(model.owned_by.as_deref(), Some("basalt"));
        assert_eq!(model.status.as_deref(), Some("loaded"));
        assert_eq!(model.asleep, Some(false));
        assert_eq!(model.context_tokens, Some(131072));
        assert_eq!(model.created, Some(1795899167));
        assert_eq!(
            model.input_modalities,
            Some(vec!["text".to_string()]),
            "las modalidades de entrada reales deben viajar"
        );
        assert_eq!(
            model.output_modalities,
            Some(vec!["text".to_string()]),
            "las modalidades de salida reales deben viajar"
        );
    }

    #[test]
    fn fusion_data_y_models_sin_duplicar_el_mismo_id() {
        // El patrón real observado: `data` es la lista y `models` repite el
        // mismo id. Ambos colecciones se parsean y el modelo aparece UNA vez.
        let value = json!({
            "object": "list",
            "data": [{ "id": "Qwen3.8-Flash-Next UD-IQ2_XS", "status": { "value": "loaded" } }],
            "models": ["Qwen3.8-Flash-Next UD-IQ2_XS"]
        });
        // Un `models` de cadenas no es una colección de objetos de modelo: se
        // rechaza por estructura, no se ignora en silencio.
        assert_eq!(parse_models(&value), Err(EngineError::BadStructure));

        let value = json!({
            "object": "list",
            "data": [{ "id": "Qwen3.8-Flash-Next UD-IQ2_XS", "status": { "value": "loaded" } }],
            "models": [{ "id": "Qwen3.8-Flash-Next UD-IQ2_XS", "status": { "value": "loaded" } }]
        });
        let models = parse_models(&value).expect("debe fusionar sin duplicar");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "Qwen3.8-Flash-Next UD-IQ2_XS");
    }

    #[test]
    fn solo_la_coleccion_models_tambien_es_valida() {
        // Ningún consumidor puede depender de que `data` exista: si el motor
        // solo publica en `models`, la lista se lee igualmente.
        let value = json!({
            "object": "list",
            "models": [{ "id": "modelo-unico", "meta": { "n_ctx": 8192 } }]
        });
        let models = parse_models(&value).expect("models por sí sola es válida");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "modelo-unico");
        assert_eq!(models[0].context_tokens, Some(8192));
    }

    #[test]
    fn dos_modelos_distintos_de_ambas_colecciones_conviven() {
        let value = json!({
            "data": [{ "id": "modelo-a" }],
            "models": [{ "id": "modelo-b" }]
        });
        let models = parse_models(&value).expect("ambos modelos reales");
        assert_eq!(
            models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            vec!["modelo-a", "modelo-b"]
        );
    }

    #[test]
    fn respuesta_sin_modelos_es_valida() {
        let value = json!({ "object": "list", "data": [] });
        let models = parse_models(&value).expect("una lista vacía es válida");
        assert!(models.is_empty());
    }

    #[test]
    fn estructura_inesperada_produce_bad_structure() {
        for value in [
            json!({ "object": "list" }),
            json!([]),
            json!({ "data": [{ "name": "sin-id" }] }),
        ] {
            assert_eq!(parse_models(&value), Err(EngineError::BadStructure));
        }
    }

    #[test]
    fn campos_desconocidos_quedan_en_none() {
        let value = json!({ "data": [{ "id": "m" }] });
        let models = parse_models(&value).expect("solo el id es obligatorio");
        let model = &models[0];
        assert_eq!(model.owned_by, None);
        assert_eq!(model.status, None);
        assert_eq!(model.asleep, None);
        assert_eq!(model.context_tokens, None);
        assert_eq!(model.created, None);
        // Modalidades no reportadas: `None` (= desconocidas), jamás listas
        // vacías inventadas.
        assert_eq!(model.input_modalities, None);
        assert_eq!(model.output_modalities, None);
    }

    #[test]
    fn identidad_segun_el_campo_service_de_health() {
        assert_eq!(
            identity_from_health(&json!({ "service": "basalt" })),
            ServerIdentity::Verified
        );
        assert_eq!(
            identity_from_health(&json!({ "service": "otro-motor" })),
            ServerIdentity::Mismatch
        );
        assert_eq!(
            identity_from_health(&json!({ "status": "ok" })),
            ServerIdentity::Mismatch
        );
    }
}
