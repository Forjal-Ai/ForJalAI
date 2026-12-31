//! El proceso que abre los archivos: este mismo programa, llamado con [`MARK`].
//!
//! Nace encerrado ([`super::client`]) y no toca nada más: el archivo le llega por su entrada y lo que
//! ha leído sale por su salida, una línea de JSON por cada cosa que dice. No recibe ninguna ruta, y
//! aunque la recibiera no podría abrirla.

use std::io::{BufWriter, Read as _, Write as _};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
};

use super::read::{read, read_photo};
use super::tables::{self, Answer, Sheet};
use super::{MAX_FILE_BYTES, Problem, Reading};

/// Con este argumento, ForJalAI no abre ninguna ventana.
pub(crate) const MARK: &str = "--leer-documento";
/// Cambia si cambia lo que se dicen.
pub(super) const VERSION: u32 = 1;
/// Lo que puede ocupar el encargo, sin el archivo.
const MAX_ORDER_BYTES: u64 = 128 * 1024 * 1024;
/// Un archivo muy enredado gasta mucha pila. Se reserva, pero solo ocupa lo que se use.
const STACK: usize = 64 * 1024 * 1024;

/// Lo que se le pide. Detrás van los bytes del archivo.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Order {
    Read {
        name: String,
    },
    /// Las letras de una imagen: detrás van sus puntos, en grises.
    Look {
        name: String,
        width: u32,
        height: u32,
    },
    /// Una cuenta: las tablas van con ella, y no hay archivo.
    Count {
        sheets: Vec<Sheet>,
        sql: String,
    },
    /// Lo que haría un archivo malintencionado que se hiciera con este proceso.
    #[cfg(test)]
    Attack(super::client::tests::Attack),
}

/// Lo que contesta, por este orden: que ya está, cómo va y cómo ha acabado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Said {
    Hello(u32),
    /// Hechas y en total.
    At(u32, u32),
    Read(Reading),
    Counted(Answer),
    /// SQLite no entiende la orden: lo que dice.
    Wrong(String),
    Failed(Problem),
    #[cfg(test)]
    Attacked(Vec<String>),
}

/// ¿Se ha llamado a este programa para leer un archivo?
pub(crate) fn asked() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|first| first == MARK)
}

/// Lee lo que le den y acaba. Un fallo de una librería cierra solo este proceso.
pub(crate) fn serve() {
    // Sin la ventana de «ha dejado de funcionar»: nadie sabría de qué es.
    // SAFETY: solo cambia cómo se avisa de los fallos de este proceso.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    say(&Said::Hello(VERSION));
    let work = std::thread::Builder::new().stack_size(STACK).spawn(|| {
        let Some((order, bytes)) = order() else {
            return Said::Failed(Problem::Damaged);
        };
        match order {
            Order::Read { name } => {
                let tell = |done: u32, total: u32| say(&Said::At(done, total));
                read(&name, bytes, &tell).map_or_else(Said::Failed, Said::Read)
            }
            Order::Look {
                name,
                width,
                height,
            } => read_photo(&name, (width, height), bytes).map_or_else(Said::Failed, Said::Read),
            Order::Count { sheets, sql } => {
                tables::ask(&sheets, &sql).map_or_else(Said::Wrong, Said::Counted)
            }
            #[cfg(test)]
            Order::Attack(attack) => super::client::tests::attack(&attack),
        }
    });
    let said = work.ok().and_then(|work| work.join().ok());
    say(&said.unwrap_or(Said::Failed(Problem::Damaged)));
}

/// El encargo: lo que mide en cuatro bytes, él, y el archivo hasta el final.
fn order() -> Option<(Order, Vec<u8>)> {
    let mut input = std::io::stdin().lock();
    let mut size = [0; 4];
    input.read_exact(&mut size).ok()?;
    let size = u64::from(u32::from_le_bytes(size));
    if size > MAX_ORDER_BYTES {
        return None;
    }
    let mut order = Vec::new();
    input.by_ref().take(size).read_to_end(&mut order).ok()?;
    let order = serde_json::from_slice(&order).ok()?;
    let mut bytes = Vec::new();
    input
        .take(MAX_FILE_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some((order, bytes))
}

/// Si ya no hay quien escuche, da igual lo que se diga.
pub(super) fn say(said: &Said) {
    let mut out = BufWriter::new(std::io::stdout().lock());
    let _ = serde_json::to_writer(&mut out, said)
        .map_err(std::io::Error::from)
        .and_then(|()| out.write_all(b"\n"))
        .and_then(|()| out.flush());
}
