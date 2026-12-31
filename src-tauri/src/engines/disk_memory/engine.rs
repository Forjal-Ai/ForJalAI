//! Lo que se le pide a llama.cpp para guardar y recuperar una conversación.
//!
//! El motor reparte las conversaciones en huecos. Comprobado con b13368 (2026-12-26):
//! - cada pregunta deja la suya en un hueco, y las demás pasan a las copias de la RAM y su hueco se
//!   vacía: solo se puede guardar la última;
//! - se puede recuperar en un hueco vacío sin tocar la que esté en otro, si caben las dos;
//! - descansando no tiene ninguna, ni en huecos ni en copias. `/props` lo dice sin despertarlo;
//!   `/slots`, y lo demás de aquí, lo despiertan.

use std::time::Duration;

use serde_json::{Value, json};

use crate::engines::error::EngineError;
use crate::engines::http::{CONNECT_TIMEOUT, LocalHttpClient};

/// Preguntar cómo está es inmediato: si tarda más, el motor no está para esto.
const GLANCE: Duration = Duration::from_secs(3);
/// Recuperar puede despertarlo, y entonces tarda lo que tarde en cargar el modelo.
const WAKING: Duration = Duration::from_secs(10 * 60);

/// Un hueco del motor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub id: i64,
    /// Lo que le cabe.
    pub context: u64,
    /// Lo que tiene ahora.
    pub tokens: u64,
    /// Su última tarea; van en orden. `None` = no se ha usado.
    pub task: Option<i64>,
    pub busy: bool,
}

/// El motor de una ejecución.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Engine {
    pub port: u16,
}

impl Engine {
    async fn get(self, path: &str, limit: Duration) -> Result<Value, EngineError> {
        let http = LocalHttpClient::with_timeouts(CONNECT_TIMEOUT, limit);
        Ok(http.get_json(self.port, path).await?.json)
    }

    async fn act(
        self,
        slot: i64,
        action: &str,
        file: Option<&str>,
        limit: Duration,
    ) -> Result<Value, EngineError> {
        let http = LocalHttpClient::with_timeouts(CONNECT_TIMEOUT, limit);
        let path = format!("/slots/{slot}?action={action}");
        let body = file.map_or_else(|| json!({}), |file| json!({ "filename": file }));
        Ok(http.post_json(self.port, &path, &body).await?.json)
    }

    /// ¿Está descansando? `None` = no contesta.
    pub async fn is_asleep(self) -> Option<bool> {
        let props = self.get("/props", GLANCE).await.ok()?;
        Some(props.get("is_sleeping").and_then(Value::as_bool) == Some(true))
    }

    /// Los huecos. `wake`: esperar a que cargue el modelo, si descansaba.
    pub async fn slots(self, wake: bool) -> Option<Vec<Slot>> {
        let limit = if wake { WAKING } else { GLANCE };
        let all = self.get("/slots", limit).await.ok()?;
        let whole = |slot: &Value, key: &str| slot.get(key).and_then(Value::as_u64);
        all.as_array()?
            .iter()
            .map(|slot| {
                Some(Slot {
                    id: slot.get("id")?.as_i64()?,
                    context: whole(slot, "n_ctx")?,
                    tokens: whole(slot, "n_prompt_tokens").unwrap_or(0),
                    task: slot.get("id_task").and_then(Value::as_i64),
                    busy: slot.get("is_processing")?.as_bool()?,
                })
            })
            .collect()
    }

    /// Escribe el hueco en ese archivo. Devuelve cuántos tokens tenía.
    pub async fn save(self, slot: i64, file: &str, limit: Duration) -> Result<u64, EngineError> {
        let saved = self.act(slot, "save", Some(file), limit).await?;
        let tokens = saved.get("n_saved").and_then(Value::as_u64);
        tokens.ok_or(EngineError::BadStructure)
    }

    /// Pone en el hueco lo que hay en ese archivo.
    pub async fn restore(self, slot: i64, file: &str) -> Result<u64, EngineError> {
        let restored = self.act(slot, "restore", Some(file), WAKING).await?;
        let tokens = restored.get("n_restored").and_then(Value::as_u64);
        tokens.ok_or(EngineError::BadStructure)
    }

    pub async fn erase(self, slot: i64) -> Result<(), EngineError> {
        self.act(slot, "erase", None, GLANCE).await.map(|_| ())
    }
}
