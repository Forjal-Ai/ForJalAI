//! Lo que le espera a quien arranca un modelo de Strata que no cabe (decisión 199).
//!
//! Strata reparte los expertos entre la tarjeta, la RAM y el disco, y lo deja escrito en su run
//! config. Leer del disco mientras se escribe es muy lento, y no se nota hasta que el modelo ya está
//! cargado: ForJalAI lo mira antes.

use std::path::Path;

use serde_json::Value;

use super::{EXPERT_STORE, StrataKind, Tuning, combine, effective_args};
use crate::engines::gguf;
#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

#[cfg(test)]
mod tests;

const SSD: &str = "--ssd-experts";
const RAM: &str = "--ram-experts-gb";
const CARD: &str = "--vram-experts-gb";
/// Strata cuenta los expertos en GiB.
const GIB: f64 = (1u64 << 30) as f64;

/// Lo que hay que saber de la run config con la que se arranca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strain {
    /// Una parte se lee del disco mientras escribe.
    SomeOnDisk,
    /// Nada va a la RAM: del disco se lee todo lo que no está en la tarjeta.
    AllOnDisk,
    /// Los expertos ocuparán estos bytes de RAM.
    InRam(u64),
}

impl Strain {
    /// Lo que se dice antes de arrancarlo. `None` = depende de la memoria que haya libre.
    pub fn warning(self) -> Option<UiText> {
        match self {
            Self::SomeOnDisk => Some(UiText::new("strataServe.slow.someOnDisk")),
            Self::AllOnDisk => Some(UiText::new("strataServe.slow.allOnDisk")),
            Self::InRam(_) => None,
        }
    }
}

/// La opción, con sus valores, tal como la verá el motor.
fn option<'a>(args: &'a [Vec<String>], name: &str) -> Option<&'a [String]> {
    let group = args.iter().rfind(|group| group[0] == name)?;
    Some(&group[1..])
}

fn number(args: &[Vec<String>], name: &str) -> Option<f64> {
    option(args, name)?.first()?.parse().ok()
}

/// Inkling en una tarjeta AMD.
fn inkling_on_amd(config: &Value) -> bool {
    StrataKind::of(config) == Some(StrataKind::Inkling)
        && config.get("backend").and_then(Value::as_str) == Some("hip")
}

/// ¿Deja la RAM sin usar, sin que nadie lo haya pedido?
///
/// En AMD, el motor de Inkling entiende `--ssd-experts` como «nada en la RAM»: lee del disco, en
/// cada token, todo lo que no está en la tarjeta, aunque lleve `--ram-experts-gb`. El configurador de
/// Strata escribe las dos cuando el modelo no cabe, contando con la RAM. Sin la primera, el motor usa
/// la RAM y lee del disco solo lo que no quepa. Medido en una Radeon RX 6650 XT con los motores
/// 0.1.83 y 0.1.99: de 1,2 a 6,5 tokens por segundo (2026-12-31).
pub(super) fn leaves_ram_unused(config: &Value) -> bool {
    let args = effective_args(config);
    inkling_on_amd(config)
        && option(&args, SSD).is_some()
        // Con 0, nadie cuenta con la RAM: es lo que se quiere.
        && number(&args, RAM).is_none_or(|gb| gb > 0.0)
}

/// Le quita la opción que la deja sin usar.
pub(super) fn use_the_ram(derived: &mut Value) {
    if !leaves_ram_unused(derived) {
        return;
    }
    // De las tres: si faltara solo en una, Strata creería que alguien la quitó a mano.
    for list in ["args", "args_written", "user_args"] {
        if let Some(args) = derived.get_mut(list).and_then(Value::as_array_mut) {
            args.retain(|arg| arg != SSD);
        }
    }
}

/// El archivo del modelo, si es un GGUF.
fn gguf_of(args: &[Vec<String>]) -> Option<&Path> {
    let model = Path::new(option(args, "--native")?.first()?);
    model
        .extension()?
        .eq_ignore_ascii_case("gguf")
        .then_some(model)
}

/// Los bytes de sus expertos que no van a la tarjeta. `None` = ninguno, o no se puede leer.
fn left_out_of_the_card(model: &Path, args: &[Vec<String>]) -> Option<u64> {
    let weights = gguf::read(model).ok()?.weights?;
    let experts: u64 = weights.layers.iter().map(|layer| layer.experts).sum();
    let in_card = number(args, CARD)? * GIB;
    Some(experts.saturating_sub(in_card as u64)).filter(|bytes| *bytes > 0)
}

/// Con qué se va a arrancar.
struct Launch {
    args: Vec<Vec<String>>,
    amd: bool,
    /// La run config, con los ajustes, pide leer del disco.
    disk: bool,
}

impl Launch {
    fn of(config: &Value, tuning: &Tuning) -> Self {
        let mut config = combine(config, tuning, Path::new(""));
        let disk = option(&effective_args(&config), SSD).is_some();
        use_the_ram(&mut config);
        Self {
            args: effective_args(&config),
            amd: inkling_on_amd(&config),
            disk,
        }
    }

    /// Nada para la RAM.
    fn only_disk(&self) -> bool {
        option(&self.args, SSD).is_some() && number(&self.args, RAM).is_none_or(|gb| gb <= 0.0)
    }

    /// El modelo, si lo que no va a la tarjeta se queda en la RAM: de un GGUF, el motor de AMD no
    /// lee nada del disco.
    fn kept_in_ram(&self) -> Option<&Path> {
        gguf_of(&self.args).filter(|_| self.amd && !self.only_disk())
    }
}

/// ¿Va a leer del disco mientras escribe? No abre el modelo: se puede preguntar a menudo.
pub fn on_disk(config: &Value, tuning: &Tuning) -> Option<Strain> {
    let launch = Launch::of(config, tuning);
    // Quien ha elegido en los ajustes leer del disco ya lo sabe.
    if !launch.disk || launch.kept_in_ram().is_some() || tuning.contains_key(EXPERT_STORE) {
        return None;
    }
    Some(if launch.only_disk() {
        Strain::AllOnDisk
    } else {
        Strain::SomeOnDisk
    })
}

/// Cómo va a ir con estos ajustes. `None` = cabe, o no se sabe. Para saber cuánta RAM va a ocupar
/// hay que abrir el modelo.
pub fn strain(config: &Value, tuning: &Tuning) -> Option<Strain> {
    on_disk(config, tuning).or_else(|| {
        let launch = Launch::of(config, tuning);
        left_out_of_the_card(launch.kept_in_ram()?, &launch.args).map(Strain::InRam)
    })
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("strataServe.slow.someOnDisk", &[]),
    UiCode::new("strataServe.slow.allOnDisk", &[]),
];
