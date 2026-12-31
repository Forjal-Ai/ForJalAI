//! Shim de reexportación + desenlace propio (T0.I6): la recuperación de
//! arranque ([`StartupRecovery`](crate::turns::recovery::StartupRecovery))
//! vive ahora en la infraestructura compartida de turnos
//! ([`crate::turns::recovery`]), porque la ruta protegida oficial la
//! reutiliza. Este módulo conserva la ruta histórica de la API experimental
//! (`super::recovery::…` en código y pruebas) y aporta el DESENLACE declarado
//! de ESTA ruta (la causa REAL de la interrupción la declara la ruta
//! interruptora: sus palabras, no las de la otra ruta).

pub(crate) use crate::turns::recovery::*;

use crate::turns::recovery::RecoveryOutcome;

/// Código del error declarado por la reconciliación automática de arranque
/// (T0.I5): declara la causa REAL (la ejecución anterior terminó sin cerrar el
/// turno), no un cierre de aplicación ni un fallo del motor.
pub(crate) const RECOVERY_ERROR_CODE: &str = "experimentalTurnRecoveredRestart";

/// Mensaje del error declarado: explica la prueba de interrupción y lo que se
/// preservó (el turno NO se reenvió ni se reanudó).
pub(crate) const RECOVERY_ERROR_MESSAGE: &str = "La ejecución anterior de la aplicación terminó sin cerrar este turno: \
     la exclusividad del almacenamiento experimental y el ciclo de vida del \
     backend demuestran que la inferencia quedó interrumpida. El turno no se \
     reenvió ni se reanudó; los datos almacenados (contenido, razonamiento, \
     requestId, modelo, perfil, métricas y fechas) se preservan.";

/// Motivo de fin declarado por la reconciliación automática (mismo patrón que
/// la reconciliación T4 del frontend: `interrupted`; el motor nunca emitió
/// ese valor, el cierre es local).
pub(crate) const RECOVERY_FINISH_REASON: &str = "interrupted";

/// Desenlace declarado de la recuperación de arranque de ESTA ruta (lo
/// consume [`StartupRecovery::spawn_once`] al enlazar el documento).
pub(crate) fn experimental_recovery_outcome() -> RecoveryOutcome {
    RecoveryOutcome {
        error_code: RECOVERY_ERROR_CODE,
        error_message: RECOVERY_ERROR_MESSAGE,
        finish_reason: RECOVERY_FINISH_REASON,
    }
}
