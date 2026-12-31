//! Errores del dominio de procesos, con mensajes legibles en lenguaje natural.
//!
//! Los mensajes van dirigidos al usuario final: explican qué ha pasado y qué
//! puede hacer, sin tecnicismos ni trazas de pila. El frontend nunca recibirá
//! errores crudos de Win32.

use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};
use std::path::PathBuf;

/// Error de la capa nativa de creación y terminación de procesos propios.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessError {
    /// La ruta del ejecutable no es absoluta o contiene un carácter NUL.
    InvalidExePath(PathBuf),
    /// El directorio de trabajo indicado no es absoluto o contiene un NUL.
    InvalidWorkingDir(PathBuf),
    /// Algún texto (ruta, argumento o directorio) contiene un carácter NUL o
    /// no puede representarse en UTF-16 válido.
    InvalidUnicode,
    /// Una variable del ENTORNO del hijo no puede representarse en el bloque
    /// de `CreateProcessW`: nombre vacío, con NUL o con `=` interior (p. ej.
    /// las variables ocultas de Windows `=C:`/`=ExitCode`) o valor con NUL.
    /// El lanzamiento se rechaza ANTES de `CreateProcessW` (no se ejecuta
    /// ningún proceso). El campo es el nombre de la variable ofensora (nunca
    /// su valor).
    InvalidEnvironment(String),
    /// El ejecutable indicado no existe o no puede abrirse.
    ExecutableNotFound,
    /// Un lanzamiento de proceso ya no está activo: este objeto ya no es dueño
    /// de ningún proceso (se terminó o se liberó).
    ProcessGone,
    /// No se pudo preparar la redirección de stdout/stderr para la captura de
    /// registros. No se lanza ningún proceso cuando esto falla.
    PipeSetup,
    /// Un fallo de una API nativa de Windows. `api` identifica la llamada y
    /// `code` es el código de error devuelto por `GetLastError`.
    Native {
        /// Nombre de la API de Windows que falló.
        api: &'static str,
        /// Código devuelto por `GetLastError` en el momento del fallo.
        code: u32,
    },
    /// Punto de inyección de fallos activo solo en pruebas, para ejercitar
    /// los caminos de limpieza de forma determinista.
    #[cfg(test)]
    Injected(&'static str),
}

impl ProcessError {
    /// Identificador estable (camelCase) para que la interfaz diferencie el
    /// tipo de fallo sin depender del texto del mensaje.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidExePath(_) => "invalidExePath",
            Self::InvalidWorkingDir(_) => "invalidWorkingDir",
            Self::InvalidUnicode => "invalidUnicode",
            Self::InvalidEnvironment(_) => "invalidEnvironment",
            Self::ExecutableNotFound => "executableNotFound",
            Self::PipeSetup => "pipeSetup",
            Self::ProcessGone => "processGone",
            Self::Native { .. } => "nativeError",
            #[cfg(test)]
            Self::Injected(_) => "injectedFailure",
        }
    }

    /// Código nativo de Windows si el error proviene de una API Win32, `None`
    /// en los demás casos. Sirve para distinguir códigos conocidos (p. ej.
    /// `ERROR_ACCESS_DENIED` frente a `ERROR_INVALID_PARAMETER`) sin exponer
    /// el error crudo a otras capas.
    pub fn windows_error(&self) -> Option<u32> {
        match self {
            Self::Native { code, .. } => Some(*code),
            _ => None,
        }
    }
}

impl ProcessError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::InvalidExePath(path) => {
                UiText::new("process.error.invalidExePath").text("path", format!("{path:?}"))
            }
            Self::InvalidWorkingDir(path) => {
                UiText::new("process.error.invalidWorkingDir").text("path", format!("{path:?}"))
            }
            Self::InvalidUnicode => UiText::new("process.error.invalidUnicode"),
            Self::InvalidEnvironment(name) => {
                UiText::new("process.error.invalidEnvironment").text("name", name.to_string())
            }
            Self::ExecutableNotFound => UiText::new("process.error.executableNotFound"),
            Self::PipeSetup => UiText::new("process.error.pipeSetup"),
            Self::ProcessGone => UiText::new("process.error.processGone"),
            Self::Native { api, code } => UiText::new("process.error.native")
                .text("api", api.to_string())
                .text("code", format!("{code:#010X}")),
            #[cfg(test)]
            Self::Injected(api) => {
                UiText::new("process.error.injected").text("api", api.to_string())
            }
        }
    }
}

impl std::fmt::Display for ProcessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

impl std::error::Error for ProcessError {}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("process.error.invalidExePath", &[("path", ParamKind::Text)]),
    UiCode::new(
        "process.error.invalidWorkingDir",
        &[("path", ParamKind::Text)],
    ),
    UiCode::new("process.error.invalidUnicode", &[]),
    UiCode::new(
        "process.error.invalidEnvironment",
        &[("name", ParamKind::Text)],
    ),
    UiCode::new("process.error.executableNotFound", &[]),
    UiCode::new("process.error.pipeSetup", &[]),
    UiCode::new("process.error.processGone", &[]),
    UiCode::new(
        "process.error.native",
        &[("api", ParamKind::Text), ("code", ParamKind::Text)],
    ),
    UiCode::new("process.error.injected", &[("api", ParamKind::Text)]),
];
