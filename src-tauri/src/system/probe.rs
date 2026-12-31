//! El contrato de sondeo: un trait que produce [`SystemFacts`].
//!
//! El evaluador de compatibilidad y el IPC dependen de este contrato, nunca
//! de la fuente concreta (NVML, sysinfo, sysfs…). Así las pruebas inyectan
//! hechos sin tocar hardware y la fuente real queda intercambiable.

use std::path::Path;

use crate::engines::system_facts::SystemFacts;

/// Sonda de hechos del sistema, solo lectura.
///
/// Contracto:
/// - Devuelve SIEMPRE [`SystemFacts`]: un fallo parcial (p. ej. NVML
///   ausente) produce hechos parciales con los campos afectados como
///   desconocidos declarados + motivo. NUNCA hay resultado de error global:
///   el sondeo no puede «fallar la app».
/// - No hay efectos externos: sin red, sin escribir disco, sin lanzar
///   procesos. Solo lectura de información del sistema.
/// - `data_dir` es la carpeta de datos de la app (la usa para reportar el
///   espacio libre del volumen donde T1.5 instalará los motores); `None` =
///   no determinada (el campo de disco queda desconocido con motivo).
pub trait SystemProbe: Send + Sync {
    fn probe(&self, data_dir: Option<&Path>) -> SystemFacts;
}
