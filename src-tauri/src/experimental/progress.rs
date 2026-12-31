//! Shim de reexportación (T0.I6): el persister de progreso de turnos
//! ([`TurnProgressPersister`](crate::turns::progress::TurnProgressPersister))
//! vive ahora en la infraestructura compartida de turnos
//! ([`crate::turns::progress`]), porque la ruta protegida oficial lo
//! reutiliza. Este módulo conserva la ruta histórica de la API experimental
//! (`super::progress::…` en código y pruebas): cero duplicación, misma
//! implementación.

pub(crate) use crate::turns::progress::*;
