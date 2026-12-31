//! Frontera mínima entre el gestor genérico de motores y la implementación
//! específica de cada motor (T1.1).
//!
//! [`EngineAdapter`] es el contrato que el registro de motores
//! ([`super::registry`]) selecciona y el código genérico consume. Regla
//! rectora: **cada método está respaldado por comportamiento verificado del
//! motor que lo implementa**; el rasgo no incluye métodos vacíos,
//! implementaciones ficticias ni abstracciones especulativas para
//! funcionalidades futuras.
//!
//! # Cómo se representa cada área del contrato
//!
//! - **Validación de configuración** ([`EngineAdapter::validate_config`]):
//!   hoy el único tipo de perfil de la aplicación es
//!   [`super::config::EngineProfile`] (campos 1:1 con flags verificados de
//!   Basalt 0.5.7). El contrato lo referencia tal cual; cuando exista un
//!   segundo motor, su tipo de perfil llegará con él y la frontera se
//!   reexaminará entonces, no antes (evitar entidades duplicadas).
//! - **Preparación de argumentos de arranque** ([`EngineAdapter::build_launch_args`]):
//!   misma razón; delega en [`super::config::build_args`], que fija el host
//!   en loopback y construye argumentos separados (nunca una línea de
//!   comandos entera ni shell).
//! - **Identificación del servicio, detección de disponibilidad y modelos
//!   disponibles**: el comportamiento verificado de Basalt es UNA
//!   comprobación de solo lectura (`GET /v1/models` + `GET /health`, ver
//!   [`super::basalt`]), así que el contrato las agrupa en
//!   [`EngineAdapter::check_service`] y el resultado ([`super::types::EngineCheckResult`])
//!   lleva las tres piezas: disponibilidad (`reachable`), identidad
//!   verificable (`identity`) y modelos (`models`). Separarlas en tres
//!   métodos exigiría tres llamadas que el comportamiento actual no hace;
//!   sería una abstracción especulativa.
//! - **Capacidades de inferencia** ([`EngineAdapter::capabilities`]):
//!   declaración con evidencia, la misma que inscribe el registro en la
//!   definición del motor ([`super::registry::basalt_capabilities`]): fuente
//!   única, sin divergencias posibles.
//!
//! # Lo que el contrato NO incluye (deliberadamente)
//!
//! - Ciclo de vida (iniciar/parar/reiniciar): es exclusivo del supervisor
//!   ([`crate::processes`]), único responsable de los procesos gestionados.
//!   El adaptador no lanza ni termina procesos.
//! - Inferencia (chat/streaming): el camino verificado es
//!   [`super::chat`] + [`super::chat_ipc`] sobre el servicio gestionado;
//!   exponerlo por el contrato común sin un segundo motor que lo demuestre
//!   sería una abstracción prematura.
//! - Descubrimiento de instalaciones o instalación de motores: T1.2 y fases
//!   posteriores.

use std::future::Future;
use std::pin::Pin;

use super::basalt;
use super::config::{
    self, BuildArgsError, EngineProfile, Severity, ValidationIssue, ValidationReport,
};
use super::llama;
use super::registry::{
    EngineCapabilities, EngineId, basalt_capabilities, basalt_id, llama_id, strata_id,
};
use super::strata;
use super::types::{EngineCheckResult, ServerIdentity};
#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

/// Futuro enboxado para los métodos asíncronos del contrato (std puro, sin
/// crate `futures`): mantiene el rasgo objeto-seguro (`dyn EngineAdapter`).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Contrato mínimo de adaptador de motor.
///
/// El registro selecciona el adaptador por identificador
/// ([`super::registry::EngineRegistry::adapter_for`]); los motores sin
/// implementación se rechazan explícitamente. La implementación de cada motor
/// delega en sus propios mecanismos verificados: el adaptador no reimplementa
/// nada.
///
/// Consumidores de hoy: `check_service` lo usa [`super::engine_check`] vía el
/// registro; el resto de métodos los consumen el registro y las pruebas. El
/// consumidor genérico de producción de validación/argumentos es el preflight
/// del supervisor, que hoy llama directamente a `config` (único motor):
/// despacharlo por el adaptador solo tiene sentido cuando exista un segundo
/// motor, y entonces se migrará con procedimiento propio.
#[cfg_attr(not(test), allow(dead_code))]
pub trait EngineAdapter: Send + Sync {
    /// Identificador estable del motor que atiende este adaptador.
    fn engine_id(&self) -> EngineId;

    /// Capacidades declaradas con evidencia (la misma fuente que el registro).
    fn capabilities(&self) -> EngineCapabilities;

    /// Validación lógica de la configuración contra los límites verificados
    /// del motor (no comprueba rutas ni puertos: eso es el preflight del
    /// gestor de procesos, contra el sistema real).
    fn validate_config(&self, profile: &EngineProfile) -> ValidationReport;

    /// Argumentos de arranque separados (host fijado en loopback por el
    /// propio [`config::build_args`]).
    fn build_launch_args(&self, profile: &EngineProfile) -> Result<Vec<String>, BuildArgsError>;

    /// Comprobación de solo lectura del servicio en el puerto indicado:
    /// disponibilidad, identidad verificable y modelos. Nunca representa un
    /// fallo de IPC: los fallos viajan dentro del resultado.
    fn check_service<'a>(&'a self, port: u16) -> BoxFuture<'a, EngineCheckResult>;
}

/// Adaptador de Basalt: delega íntegramente en los mecanismos verificados
/// existentes (`basalt::check`, `config::validate`, `config::build_args`).
/// No hay estado: es la puerta al comportamiento ya probado.
#[derive(Debug, Clone, Copy, Default)]
pub struct BasaltAdapter;

impl EngineAdapter for BasaltAdapter {
    fn engine_id(&self) -> EngineId {
        basalt_id()
    }

    fn capabilities(&self) -> EngineCapabilities {
        basalt_capabilities()
    }

    fn validate_config(&self, profile: &EngineProfile) -> ValidationReport {
        config::validate(profile)
    }

    fn build_launch_args(&self, profile: &EngineProfile) -> Result<Vec<String>, BuildArgsError> {
        config::build_args(profile)
    }

    fn check_service<'a>(&'a self, port: u16) -> BoxFuture<'a, EngineCheckResult> {
        Box::pin(basalt::check(port))
    }
}

/// Adaptador de Strata (T1.7A): el segundo motor funcional —instalable y
/// preparable desde el catálogo (lo orquestan [`super::install`] y
/// [`super::prepare`], no este contrato)—. AÚN NO SE PUEDE LANZAR DESDE LA
/// APP: el asistente «Configurar y arrancar» y la inferencia llegan en T1.7B.
///
/// Regla rectora del contrato aplicada con honestidad: cada método está
/// respaldado por comportamiento VERIFICADO del motor. Strata no tiene
/// ninguno verificado todavía (no se ha lanzado ni consultado), así que
/// validación, argumentos y comprobación de servicio DECLARAN el límite con
/// un hallazgo claro —nunca fabrican un «todo correcto» ni argumentos para un
/// tipo de perfil que aún no existe (el [`EngineProfile`] actual es 1:1 con
/// los flags verificados de Basalt)—.
#[derive(Debug, Clone, Copy, Default)]
pub struct StrataAdapter;

/// Hallazgo de los motores cuya configuración no cabe en un [`EngineProfile`]
/// (Strata y llama.cpp: cada uno tiene su propio tipo de perfil).
fn not_configurable_issue() -> ValidationIssue {
    ValidationIssue {
        field: "engine".into(),
        code: "engineNotConfigurableYet".into(),
        message: UiText::new("profile.issue.engineNotConfigurable"),
        severity: Severity::Error,
    }
}

impl EngineAdapter for StrataAdapter {
    fn engine_id(&self) -> EngineId {
        strata_id()
    }

    fn capabilities(&self) -> EngineCapabilities {
        // La misma fuente que el registro (sin divergencias posibles): todo
        // `Unknown` —la app no ha verificado ningún comportamiento de
        // Strata (T1.7A no lo lanza).
        strata::strata_capabilities()
    }

    fn validate_config(&self, _profile: &EngineProfile) -> ValidationReport {
        // Sin mecanismo verificado: se declara el límite (nunca un «válido»
        // inventado sobre un perfil cuyo tipo de motor aún no existe).
        ValidationReport {
            ok: false,
            issues: vec![not_configurable_issue()],
        }
    }

    fn build_launch_args(&self, _profile: &EngineProfile) -> Result<Vec<String>, BuildArgsError> {
        // Sin mecanismo verificado: no se construyen argumentos de arranque
        // (el lanzar llega en T1.7B con su propio procedimiento).
        Err(BuildArgsError {
            issues: vec![not_configurable_issue()],
        })
    }

    fn check_service<'a>(&'a self, _port: u16) -> BoxFuture<'a, EngineCheckResult> {
        // Sin comportamiento verificado que comprobar: la comprobación NO se
        // realizó y se declara (jamás un «alcanzable» inventado; el fallo
        // viaja dentro del resultado, nunca como rechazo de IPC).
        Box::pin(async move {
            EngineCheckResult {
                engine: strata::ENGINE_ID.to_string(),
                // Sin URL de comprobación verificada: vacía (no se afirma que se
                // consultó ningún endpoint).
                url: String::new(),
                reachable: false,
                http_status: None,
                identity: ServerIdentity::NotChecked,
                models: Vec::new(),
                checked_at_ms: strata::now_ms(),
                error_code: Some("engineNotConfigurableYet".to_string()),
                error: Some(not_configurable_issue().message),
            }
        })
    }
}

/// Adaptador de llama.cpp (T7, fase 2a). Sus perfiles, su validación y sus
/// argumentos viven en [`super::llama`], con su propio tipo de perfil: los dos
/// métodos que piden un [`EngineProfile`] lo declaran, como con Strata.
#[derive(Debug, Clone, Copy, Default)]
pub struct LlamaAdapter;

impl EngineAdapter for LlamaAdapter {
    fn engine_id(&self) -> EngineId {
        llama_id()
    }

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities::unknown()
    }

    fn validate_config(&self, _profile: &EngineProfile) -> ValidationReport {
        ValidationReport {
            ok: false,
            issues: vec![not_configurable_issue()],
        }
    }

    fn build_launch_args(&self, _profile: &EngineProfile) -> Result<Vec<String>, BuildArgsError> {
        Err(BuildArgsError {
            issues: vec![not_configurable_issue()],
        })
    }

    fn check_service<'a>(&'a self, port: u16) -> BoxFuture<'a, EngineCheckResult> {
        Box::pin(llama::check(port))
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[UiCode::new("profile.issue.engineNotConfigurable", &[])];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::config::{ExpertCache, GpuMode, GpuSelection, KvCache};
    use crate::turns::engine::{EngineScenario, ExperimentalEngine};

    /// Perfil base válido (mismo patrón que los tests de `config` y `store`).
    fn profile() -> EngineProfile {
        EngineProfile {
            id: "perf-1".into(),
            name: "Qwen split".into(),
            exe_path: "C:\\Basalt\\bin\\basalt.exe".into(),
            python_path: Some("C:\\Basalt\\.venv\\Scripts\\python.exe".into()),
            model_path: "D:\\modelos\\qwen.basalt".into(),
            port: 8123,
            max_context: 131_072,
            gpu: GpuSelection::Cards { cards: vec![0, 1] },
            gpu_mode: Some(GpuMode::Split),
            gpu_share: vec![],
            peer_reserve_mib: 600,
            kv: KvCache::Int8,
            kv_resident: 32_768,
            expert_cache: ExpertCache::Auto,
            vram_reserve_mib: 700,
            ram_reserve_mib: 8192,
            resident_experts: true,
            parallel: 1,
            slot_full_context: false,
            ple_io: None,
            tuning: Default::default(),
        }
    }

    #[tokio::test]
    async fn el_adaptador_basalt_delega_en_el_comportamiento_verificado() {
        let adapter = BasaltAdapter;
        let valid = profile();
        // Validación: idéntica a la función verificada existente.
        let direct = config::validate(&valid);
        assert_eq!(adapter.validate_config(&valid), direct);
        assert!(direct.ok, "el perfil base debe ser válido");
        // Argumentos de arranque: idénticos a los construidos por config.
        let direct_args = config::build_args(&valid).expect("perfil válido");
        assert_eq!(
            adapter.build_launch_args(&valid).expect("válidos"),
            direct_args
        );
        // Identidad y capacidades: la misma fuente que el registro.
        assert_eq!(adapter.engine_id(), basalt_id());
        assert_eq!(adapter.capabilities(), basalt_capabilities());
        // Un perfil inválido se rechaza igual por ambas vías.
        let mut invalid = profile();
        invalid.port = 80;
        assert!(!adapter.validate_config(&invalid).ok);
        assert!(adapter.build_launch_args(&invalid).is_err());
    }

    #[tokio::test]
    async fn el_adaptador_conserva_la_comprobacion_actual_de_basalt() {
        // Doble de red local (infraestructura de pruebas existente): el
        // adaptador debe producir exactamente lo que produce la función
        // verificada, sobre el mismo servidor efímero.
        let engine = ExperimentalEngine::spawn(EngineScenario::Stream);
        let port = engine.port();
        let direct = basalt::check(port).await;
        let via_adapter = BasaltAdapter.check_service(port).await;
        // Todo idéntico salvo la marca de tiempo (la comprobación real).
        assert_eq!(via_adapter.engine, direct.engine);
        assert_eq!(via_adapter.url, direct.url);
        assert_eq!(via_adapter.reachable, direct.reachable);
        assert_eq!(via_adapter.http_status, direct.http_status);
        assert_eq!(via_adapter.identity, direct.identity);
        assert_eq!(via_adapter.models, direct.models);
        assert_eq!(via_adapter.error_code, direct.error_code);
        assert_eq!(via_adapter.error, direct.error);
        assert!(via_adapter.reachable, "el motor de pruebas debe responder");
        assert_eq!(
            via_adapter.models.len(),
            1,
            "el modelo del motor de pruebas debe leerse"
        );
    }

    #[test]
    fn el_registro_selecciona_el_adaptador_correcto() {
        let registry = crate::engines::registry::EngineRegistry::builtin();
        // Selección por el camino genérico del registro.
        let adapter = registry
            .adapter_for(&basalt_id())
            .expect("Basalt tiene implementación");
        assert_eq!(adapter.engine_id(), basalt_id());
        // Strata (T1.7A): segundo motor funcional CON adaptador.
        let strata = crate::engines::registry::EngineId::parse("strata").unwrap();
        let strata_adapter = registry
            .adapter_for(&strata)
            .expect("Strata tiene implementación (T1.7A)");
        assert_eq!(strata_adapter.engine_id(), strata);
        // llama.cpp (T7, fase 2a): deja de estar planificado y tiene el suyo.
        let llama = crate::engines::registry::EngineId::parse("llama-cpp").unwrap();
        let llama_adapter = registry
            .adapter_for(&llama)
            .expect("llama.cpp tiene implementación");
        assert_eq!(llama_adapter.engine_id(), llama);
        // Motor desconocido: rechazo explícito.
        let unknown = crate::engines::registry::EngineId::parse("no-existe").unwrap();
        assert!(registry.adapter_for(&unknown).is_err());
    }

    #[tokio::test]
    async fn el_adaptador_strata_declara_su_limite_sin_fabricar_nada() {
        // T1.7A: Strata no se puede lanzar desde la app todavía (T1.7B). El
        // adaptador declara el límite con honestidad: validación inválida
        // con hallazgo claro, argumentos rechazados, comprobación de servicio
        // no realizada —nunca un «todo correcto» ni datos inventados.
        let adapter = StrataAdapter;
        assert_eq!(adapter.engine_id(), strata_id());
        assert_eq!(adapter.capabilities(), strata::strata_capabilities());
        // Identidad y capacidades: la misma fuente que el registro.
        let registry = crate::engines::registry::EngineRegistry::builtin();
        let definition = registry.get(&strata_id()).expect("Strata registrado");
        assert_eq!(adapter.capabilities(), definition.capabilities);
        // Validación: no OK, con el hallazgo del límite declarado.
        let report = adapter.validate_config(&profile());
        assert!(!report.ok);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0].code, "engineNotConfigurableYet");
        assert_eq!(report.issues[0].severity, Severity::Error);
        // Argumentos de arranque: rechazados con el mismo hallazgo.
        let error = adapter
            .build_launch_args(&profile())
            .expect_err("debe rechazar");
        assert_eq!(error.issues.len(), 1);
        assert_eq!(error.issues[0].code, "engineNotConfigurableYet");
        // Comprobación de servicio: NO realizada y declarada (fallo dentro
        // del resultado, nunca como rechazo de IPC ni dato inventado).
        let result = adapter.check_service(8123).await;
        assert!(!result.reachable);
        assert_eq!(result.engine, "strata");
        assert_eq!(result.identity, ServerIdentity::NotChecked);
        assert!(result.models.is_empty());
        assert_eq!(
            result.error_code.as_deref(),
            Some("engineNotConfigurableYet")
        );
        assert!(result.error.is_some());
    }
}
