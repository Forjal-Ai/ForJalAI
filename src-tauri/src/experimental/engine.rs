//! Shim de reexportación + escenario por entorno (T0.I6): el servidor
//! HTTP/SSE local de pruebas vive ahora en la infraestructura compartida de
//! turnos ([`crate::turns::engine`]), porque las pruebas de la ruta protegida
//! oficial reutilizan el mismo doble de red. Este módulo conserva la ruta
//! histórica de la API experimental (`super::engine::…` en código y pruebas)
//! y aporta la lectura de la variable de entorno de escenario: el nombre de
//! esa variable (`LAWA_EXPERIMENTAL_ENGINE`, contrato del runbook) es de la
//! ruta experimental, así que la lectura vive aquí y el motor compartido no
//! conoce variables de entorno.

pub(crate) use crate::turns::engine::*;

use super::ENGINE_SCENARIO_ENV;

impl EngineScenario {
    /// Escenario desde la variable de entorno experimental
    /// ([`ENGINE_SCENARIO_ENV`](super::ENGINE_SCENARIO_ENV)): ausente o
    /// desconocido, defecto `stream` (contrato histórico, sin cambios).
    pub(crate) fn from_env() -> Self {
        match std::env::var(ENGINE_SCENARIO_ENV) {
            Ok(value) => Self::from_name(&value),
            Err(_) => Self::Stream,
        }
    }
}
