//! Exclusión mutua de las operaciones de motor (T1.5B).
//!
//! # Qué es
//!
//! Una sola operación de motor a la vez —INSTALACIÓN (T1.5A), PREPARACIÓN
//! del entorno Python (T1.5B) o DESCARGA de un modelo de Strata (T1.7B-1)—:
//! la plaza compartida que todas las capas consultan antes de reservar su
//! trabajo. Es la MISMA exclusión que T1.5A fijó para las instalaciones
//! (plaza + guard que la libera aunque la tarea muera por pánico), extendida
//! a la unión de las operaciones: mientras una instalación está en curso,
//! una preparación (o una descarga de modelo) se rechaza (y viceversa).
//!
//! # Qué NO es
//!
//! No es una cola (lo rechazado no se encola ni sustituye: se declara y el
//! usuario reintenta cuando quiera) ni un gestor de procesos (el ciclo de
//! vida de los procesos lo fija la capa de procesos; aquí solo hay un dato:
//! qué operación ocupa la plaza). El flujo continuo de T1.5B (la preparación
//! que sigue a la instalación) es UNA sola operación: ocupa la plaza desde
//! el inicio de la instalación y no vuelve a adquirirla.
//!
//! # Concurrencia
//!
//! Un único mutex protege el dato (la plaza son solo datos: nunca se retiene
//! durante una instalación ni una preparación). El orden de bloqueo con los
//! managers es SIEMPRE estado-propio → plaza (ninguna ruta toma la plaza
//! antes que el estado propio), de modo que no hay ciclo de esperas.

#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;
use std::sync::Mutex;

/// Qué tipo de operación de motor ocupa la plaza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    /// Instalación de un paquete oficial (T1.5A, con su preparación
    /// continua T1.5B: es la MISMA operación).
    Install,
    /// Preparación independiente del entorno Python de una instalación
    /// (botón «Preparar», T1.5B).
    Prepare,
    /// Descarga de un modelo documentado de Strata (`strata install`,
    /// T1.7B-1): una sola operación de motor a la vez (misma plaza que la
    /// instalación y la preparación: la segunda concurrente se rechaza
    /// describiendo al ocupante).
    StrataModel,
    /// Descarga de un paquete `.basalt` desde su fuente oficial (T2): misma
    /// plaza compartida (una sola operación de motor a la vez).
    BasaltModel,
    /// Descarga de una versión nueva de ForJalAI (T16): al acabar se cierra, y
    /// cortaría lo que se estuviera bajando.
    AppUpdate,
}

impl OperationKind {
    /// Descripción honesta de la operación (la leen los mensajes de rechazo:
    /// se declara QUÉ ocupa la plaza, nunca se adivina).
    pub fn label(&self) -> UiText {
        match self {
            Self::Install => UiText::new("operation.label.install"),
            Self::Prepare => UiText::new("operation.label.prepare"),
            Self::StrataModel => UiText::new("operation.label.strataModel"),
            Self::BasaltModel => UiText::new("operation.label.basaltModel"),
            Self::AppUpdate => UiText::new("operation.label.appUpdate"),
        }
    }
}

/// Plaza compartida de operaciones de motor (una sola a la vez).
#[derive(Debug, Default)]
pub struct OperationGate {
    state: Mutex<Option<OperationKind>>,
}

impl OperationGate {
    /// Plaza vacía (libre).
    pub fn new() -> Self {
        Self::default()
    }

    /// Intenta adquirir la plaza para `kind`.
    ///
    /// - Libre → la ocupa y devuelve `Ok(())`.
    /// - Ocupada (por CUALQUIER operación) → devuelve `Err(ocupante)`: el
    ///   llamante rechaza con su código estable describiendo al ocupante.
    ///   No se encola ni sustituye.
    pub fn try_acquire(&self, kind: OperationKind) -> Result<(), OperationKind> {
        let mut state = self.lock_state();
        match *state {
            None => {
                *state = Some(kind);
                Ok(())
            }
            Some(occupant) => Err(occupant),
        }
    }

    /// Libera la plaza (lo llama el guard del manager que la adquirió; no se
    /// usa directamente).
    pub fn release(&self) {
        *self.lock_state() = None;
    }

    /// Qué operación ocupa la plaza ahora mismo (`None` = libre): lo
    /// consultan los mensajes de rechazo (qué ocupa), las pruebas y el
    /// diagnóstico.
    #[allow(dead_code)]
    pub fn current(&self) -> Option<OperationKind> {
        *self.lock_state()
    }

    /// Bloquea el estado recuperándose de un mutex envenenado (un pánico
    /// dentro del manager no debe dejar la plaza inutilizable para siempre).
    fn lock_state(&self) -> std::sync::MutexGuard<'_, Option<OperationKind>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("operation.label.install", &[]),
    UiCode::new("operation.label.prepare", &[]),
    UiCode::new("operation.label.strataModel", &[]),
    UiCode::new("operation.label.basaltModel", &[]),
    UiCode::new("operation.label.appUpdate", &[]),
];
