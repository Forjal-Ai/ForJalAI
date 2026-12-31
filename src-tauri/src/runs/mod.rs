//! Ejecutar lo que pide el modelo en Programar (T10, fases 1 y 2).
//!
//! Un programa que ha escrito un modelo, o que un archivo le ha pedido que ejecute, no se
//! puede dar por bueno. Lo que lo hace seguro no es mirarlo antes, sino dónde corre:
//! - en **una copia del proyecto** ([`bench`]), con lo que el modelo propone ya puesto. Los
//!   archivos del usuario no se tocan, tampoco sus permisos. Los paquetes que tiene instalados
//!   van también en la copia ([`packages`]);
//! - **encerrado** en el mismo contenedor de Windows que las aplicaciones
//!   ([`crate::apps::cage`]): no ve nada más del equipo, ni sale a Internet, ni llega al
//!   motor;
//! - **sin consola** ([`command`]): se entiende la orden y se arranca el programa;
//! - **con topes** ([`table`]) de tiempo, memoria, procesos y disco.
//!
//! Y aun así pregunta: la primera vez, o siempre, como quiera el usuario. Instalar paquetes
//! ([`install`]) lo pregunta cada vez.

pub(crate) mod bench;
pub(crate) mod command;
pub(crate) mod drive;
mod inner;
pub(crate) mod install;
pub(crate) mod packages;
pub(crate) mod run;
mod said;
pub(crate) mod table;
#[cfg(test)]
pub(crate) mod testing;
pub(crate) mod trial;
mod venv;

use crate::apps::plan::Homes;

/// Dónde se hacen las copias, junto a los programas de las aplicaciones. También da
/// nombre a sus contenedores.
const PLACE: &str = "_banco";

/// Borra lo que dejara un ForJalAI que se cerró a la fuerza.
pub(crate) fn sweep(homes: &Homes) {
    let place = homes.programs.join(PLACE);
    drive::sweep(&place);
    if place.exists() {
        for left in std::fs::read_dir(&place).into_iter().flatten().flatten() {
            let key = left.file_name().to_string_lossy().into_owned();
            crate::apps::cage::Cage::delete(&table::runner_of(homes, &key));
        }
        std::thread::spawn(move || std::fs::remove_dir_all(place));
    }
}
