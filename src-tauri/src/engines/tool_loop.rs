//! Las herramientas de un turno: qué son, quién las ejecuta y cómo se cuenta lo
//! que hacen (T8, fase 2b).
//!
//! Rust hace la lista antes de empezar. El modelo solo puede pedir lo que está en
//! ella, y la interfaz no puede añadir nada.

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use serde::Serialize;
use serde_json::Value;

use crate::apps::permit::Ticket;
use crate::apps::turn::PermissionDto;
use crate::storage::StoredChange;

/// Lo que se enseña y se guarda de lo que pide el modelo, como mucho.
const MAX_SHOWN_CHARS: usize = 300;

/// Una herramienta que el modelo puede pedir.
pub(crate) struct Tool {
    /// De dónde sale: `project`, las de leer un proyecto; `skill`, las de las habilidades;
    /// `app`, las de una aplicación.
    pub source: &'static str,
    /// Las de una aplicación no se saben hasta que contesta (T9, fase 2c).
    pub name: Cow<'static, str>,
    /// Cómo se apunta en el paso, si no es por su nombre.
    pub label: Option<String>,
    /// El dato en el que el modelo escribe un texto largo, si lo tiene: se enseña
    /// mientras lo escribe, que puede llevar minutos (T8, fase 3a).
    pub writes: Option<&'static str>,
    /// Como la pide el motor (`{"type":"function","function":{…}}`).
    pub definition: Value,
    /// Qué va a mirar, para enseñarlo mientras lo hace.
    pub aim: Box<dyn Fn(&Value) -> Aim + Send + Sync>,
    /// Si hay que preguntar al usuario antes de usarla. `None` = no hace falta nunca.
    pub asks: Option<Box<dyn Fn(&Value) -> Leave + Send + Sync>>,
    /// Cómo va, si hay algo que contar mientras tanto (T10, fase 2).
    pub progress: Option<Arc<Progress>>,
    pub run: Box<dyn Fn(&Value, &AtomicBool) -> ToolOutcome + Send + Sync>,
}

/// Lo que está haciendo una herramienta que tarda (T10, fase 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Stage {
    /// Preparando los paquetes: archivos copiados y los que hay que copiar.
    Copying,
    /// Bajando paquetes: bytes, y cero, que npm no dice cuánto falta.
    Installing,
    /// Resumiendo lo que ya no cabe: tokens leídos y los que hay que leer; con cero, los que
    /// lleva escritos.
    Summarizing,
}

/// Cómo va una herramienta. Quien trabaja lo apunta y quien espera lo mira.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    stage: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
}

impl Progress {
    /// Hay que copiar estos más.
    pub(crate) fn copying(&self, files: u64) {
        if files > 0 {
            if self.stage.swap(1, Ordering::Relaxed) != 1 {
                self.done.store(0, Ordering::Relaxed);
                self.total.store(0, Ordering::Relaxed);
            }
            self.total.fetch_add(files, Ordering::Relaxed);
        }
    }

    pub(crate) fn one_more(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn installing(&self, bytes: u64) {
        self.stage.store(2, Ordering::Relaxed);
        self.done.store(bytes, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
    }

    /// Ya no hay nada que contar.
    pub(crate) fn rest(&self) {
        self.stage.store(0, Ordering::Relaxed);
    }

    pub(crate) fn now(&self) -> Option<(Stage, u64, u64)> {
        let stage = match self.stage.load(Ordering::Relaxed) {
            1 => Stage::Copying,
            2 => Stage::Installing,
            _ => return None,
        };
        let (done, total) = (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        );
        Some((stage, done, total))
    }
}

/// Si el usuario deja hacer una llamada (T9, fase 2c).
pub(crate) enum Leave {
    /// Ya lo permitió para toda la conversación.
    Given,
    Ask(Box<Question>),
}

/// Lo que se le pregunta, y por dónde llega su respuesta.
pub(crate) struct Question {
    pub shown: PermissionDto,
    pub ticket: Ticket,
}

/// Dónde mira un paso y qué busca.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Aim {
    pub target: Option<String>,
    pub query: Option<String>,
}

impl Aim {
    /// Lo escribe el modelo: sin caracteres invisibles y con un máximo.
    pub(crate) fn shown(value: Option<&Value>) -> Option<String> {
        let text: String = value?
            .as_str()?
            .chars()
            .filter(|c| !c.is_control() && !is_invisible(*c))
            .take(MAX_SHOWN_CHARS)
            .collect();
        (!text.trim().is_empty()).then_some(text)
    }
}

/// Marcas que cambian el orden de lectura o no se ven: servirían para enseñar
/// una ruta que no es la pedida.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Lo que ha hecho una herramienta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolOutcome {
    /// Lo que lee el modelo.
    pub text: String,
    /// La línea que queda en su lugar cuando ya no cabe.
    pub brief: String,
    pub end: StepEnd,
    /// Lo que propone cambiar, ya guardado (T8, fase 3a). Al instalar un paquete, lo que npm
    /// cambia en `package.json` (T10, fase 2).
    pub changes: Vec<StoredChange>,
    /// Lo que se añade desde aquí a las instrucciones: las de una habilidad (T9).
    pub adds: Option<String>,
    /// Lo que ha contestado una aplicación, para que el usuario pueda verlo. No se
    /// guarda (T9, fase 2c).
    pub reads: Option<String>,
}

/// Cómo ha acabado un paso. Nunca lleva lo que se ha leído.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct StepEnd {
    /// Por qué no se ha podido; `None` si ha ido bien.
    pub error: Option<&'static str>,
    pub first_line: Option<i64>,
    pub last_line: Option<i64>,
    /// Líneas del archivo, resultados o archivos que hay en total.
    pub total: Option<i64>,
    /// No se le ha dado todo al modelo.
    pub cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum StepStatus {
    /// Espera a que el usuario deje hacerlo. No se guarda nunca así.
    Waiting,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl StepStatus {
    /// Como se guarda.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Un paso, como viaja a la interfaz y se guarda: qué, dónde y cómo acabó.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Step {
    /// Su número dentro de la respuesta, desde 1.
    pub position: i64,
    pub source: String,
    pub tool: String,
    pub target: Option<String>,
    pub query: Option<String>,
    pub status: StepStatus,
    pub error: Option<String>,
    pub first_line: Option<i64>,
    pub last_line: Option<i64>,
    pub total: Option<i64>,
    pub cut: bool,
    pub elapsed_ms: Option<i64>,
    /// Ya no cabía: al modelo solo le queda una línea que dice qué miró.
    pub dropped: bool,
    /// Lo que se envió a una aplicación, en JSON (T9, fase 2c).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    /// Qué decidió el usuario: `once`, `conversation`, `before` (lo había permitido antes)
    /// o `no`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    /// Lo que contestó la aplicación. Se enseña mientras se vea la conversación y no se
    /// guarda.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reads: Option<String>,
}
