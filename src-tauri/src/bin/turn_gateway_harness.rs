//! Binario del harness de integración vertical de pruebas (T0.I3.2-D).
//!
//! **Infraestructura de pruebas, NO parte de la aplicación de producción**:
//! lo lanzan las pruebas de integración de TypeScript (vitest,
//! `globalSetup`) para ejercitar el recorrido completo
//! `TypeScript → contrato de comunicación de prueba → Rust → InferenceManager
//! → SQLite → respuesta a TypeScript` con componentes reales y motores HTTP
//! efímeros. Ver el cabecero de `forjalai_lib::harness` (ámbito,
//! protocolo y restricciones declaradas).
//!
//! Desde T0.I3.2-E este binario tiene `required-features = ["harness"]` en
//! `Cargo.toml`: sin la feature, cargo lo omite por completo (el producto
//! distribuido no lo incluye). Ejecución manual (diagnóstico):
//! `cargo run --bin turn_gateway_harness --features harness`.
fn main() {
    forjalai_lib::harness::run();
}
