//! Sondeo real del equipo, solo lectura (T1.4B).
//!
//! Módulo independiente de [`crate::engines`]: su única responsabilidad es
//! obtener los HECHOS del sistema que el evaluador de compatibilidad consume
//! ([`crate::engines::system_facts::SystemFacts`], el contrato de datos vive
//! en `engines`, aquí vive cómo se obtienen).
//!
//! - [`probe`]: el trait [`probe::SystemProbe`]. El evaluador depende del
//!   contrato de datos, NUNCA de NVML ni de sysinfo: el sondeo real queda
//!   detrás del trait y las pruebas inyectan hechos.
//! - [`real`]: la implementación real (sysinfo para SO/CPU/RAM/disco; NVML —
//!   carga dinámica— para GPUs NVIDIA en Windows/Linux; sysfs en Linux;
//!   arquitectura en macOS). Fallos parciales → hechos parciales con motivo,
//!   nunca un error global.
//! - [`dependencies`]: hechos de dependencias del EQUIPO (T1.4C): Python base
//!   (candidatos + exclusiones declaradas) y rutas de búsqueda de
//!   bibliotecas. Solo lectura de archivos y del entorno: NUNCA se ejecuta
//!   ningún programa.
//! - [`nvml`]: lectura de GPUs NVIDIA vía NVML + la conversión NVML→hechos
//!   AISLADA en una función pura (`nvml_reading_to_facts`) probar con valores
//!   ficticios. Privacidad: NUNCA se leen UUID ni números de serie.
//! - [`adapters`] y [`radeon`]: las tarjetas que no son NVIDIA, en Windows (T11).
//! - [`cores`]: cuántos núcleos son de los rápidos, si hay de dos clases (T12).
//! - [`file_details`]: el nombre y la versión que lleva dentro un programa de Windows.
//! - [`cache`]: caché EN MEMORIA del último sondeo con marca de tiempo.
//!   Bajo demanda: sin bucles ni sondeo periódico (eso es Fase 2.3).
//! - [`ipc`]: el comando `system_facts_get(refresh)` y el resolvedor
//!   compartido con `engine_compatibility`. Todo el sondeo discurre por
//!   `spawn_blocking` (nunca bloquea el runtime de Tauri).
//! - [`live`]: datos en vivo para Sistema › Ahora (T6): solo mientras la
//!   pantalla pregunta, sin hilos propios.
//! - [`report`]: informe para soporte, sin conversaciones (T6).
//! - [`fake`]: sonda falsa para pruebas (solo `cfg(test)`).
//!
//! Privacidad (decisión de T1.4B): el sondeo NO hace red, NO registra en logs
//! identificadores del equipo (UUID/serie de GPU, hostname) y los hechos solo
//! viven en memoria durante la ejecución de la app.

pub mod adapters;
pub mod cache;
pub mod cores;
pub mod dependencies;
#[cfg(windows)]
pub(crate) mod file_details;
pub mod ipc;
pub mod live;
pub mod nvml;
pub mod probe;
pub mod radeon;
pub mod ram_slots;
pub mod real;
pub mod report;
pub mod room;

#[cfg(test)]
pub mod fake;
