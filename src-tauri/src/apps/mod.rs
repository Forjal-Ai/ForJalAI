//! Aplicaciones de este equipo que un modelo puede usar, por el protocolo MCP (T9,
//! fase 2).
//!
//! - **Las añade el usuario**, y ninguna arranca sin que lo confirme en una ventana de
//!   Windows con la orden entera.
//! - **Van encerradas** ([`cage`]): solo ven las carpetas que se les dé, no salen a
//!   Internet si no se les permite y no alcanzan la pantalla ni el portapapeles. Lo hace
//!   cumplir Windows.
//! - **Cada llamada pregunta.** Lo que devuelven es un dato, nunca una orden.

pub(crate) mod cage;
pub(crate) mod cards;
pub(crate) mod client;
pub(crate) mod config;
pub(crate) mod confirm;
pub(crate) mod fetch;
pub(crate) mod install;
pub(crate) mod keeper;
pub(crate) mod permit;
pub(crate) mod plan;
pub(crate) mod ready;
pub(crate) mod secrets;
pub(crate) mod turn;

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

/// Lo que se ve en lugar de una clave.
const HIDDEN: &str = "[clave tapada]";

/// Tapa en un texto los valores que no deben salir de aquí. Vienen de más largo a más
/// corto: si una clave lleva otra dentro, no queda a la vista un trozo.
pub(crate) fn hide(text: &str, secrets: &[String]) -> String {
    secrets
        .iter()
        .filter(|secret| !secret.is_empty())
        .fold(text.to_string(), |text, secret| {
            text.replace(secret.as_str(), HIDDEN)
        })
}

/// Lo mismo en todos los textos de un JSON.
pub(crate) fn hide_in(value: &mut serde_json::Value, secrets: &[String]) {
    use serde_json::Value;
    match value {
        Value::String(text) => *text = hide(text, secrets),
        Value::Array(items) => items.iter_mut().for_each(|item| hide_in(item, secrets)),
        Value::Object(fields) => {
            let named = std::mem::take(fields).into_iter();
            fields.extend(named.map(|(name, mut value)| {
                hide_in(&mut value, secrets);
                (hide(&name, secrets), value)
            }));
        }
        _ => {}
    }
}

/// Los textos de `protected/apps.rs`, que junta todo lo de aquí.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("app.error.already", &[]),
    UiCode::new("app.error.blank", &[]),
    UiCode::new(
        "app.error.changesCode",
        &[("name", ParamKind::Text), ("folder", ParamKind::Text)],
    ),
    UiCode::new("app.error.changedMeanwhile", &[]),
    UiCode::new("app.error.folderInside", &[("folder", ParamKind::Text)]),
    UiCode::new("app.error.gone", &[]),
    UiCode::new("app.error.manyFolders", &[("limit", ParamKind::Int)]),
    UiCode::new("app.error.needsFolder", &[]),
    UiCode::new("app.error.notReady", &[]),
    UiCode::new("app.error.programMissing", &[("program", ParamKind::Text)]),
    UiCode::new("app.error.tooLate", &[]),
    UiCode::new("app.error.unconfirmed", &[]),
    UiCode::new("app.trouble.cancelled", &[]),
    UiCode::new("app.trouble.changed", &[]),
    UiCode::new("app.trouble.died", &[]),
    UiCode::new("app.trouble.nonsense", &[]),
    UiCode::new("app.trouble.notStarted", &[("reason", ParamKind::UiText)]),
    UiCode::new("app.trouble.off", &[]),
    UiCode::new("app.trouble.refused", &[("reason", ParamKind::Text)]),
    UiCode::new("app.trouble.silent", &[]),
    UiCode::new("app.trouble.tooLong", &[]),
    UiCode::new("app.trouble.version", &[]),
];
