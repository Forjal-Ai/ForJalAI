//! Lo común de las pruebas de las aplicaciones: el propio binario de pruebas relanzado
//! como programa inocuo, igual que en `processes/windows/tests.rs`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::cage::{Access, Cage};
use crate::processes::{ConfinedProcess, Confinement, SpawnOptions, spawn_confined};
use crate::projects::disk::Root;

/// Tope de cualquier espera.
pub(crate) const LIMIT: Duration = Duration::from_secs(45);

/// Un contenedor de usar y tirar: se borra al soltarlo.
pub(crate) struct TestCage {
    pub cage: Cage,
    name: String,
}

impl TestCage {
    pub(crate) fn new(tag: &str) -> Self {
        let name = format!("ForJalAI.Prueba.{}.{tag}", std::process::id());
        Self {
            cage: Cage::open(&name).expect("crear el contenedor"),
            name,
        }
    }
}

impl Drop for TestCage {
    fn drop(&mut self) {
        Cage::delete(&self.name);
    }
}

/// El binario de pruebas, copiado en `folder`. Un enlace físico no vale: los permisos
/// son del archivo, y dárselos a la carpeta cambiaría los del binario de verdad.
pub(crate) fn copy_of_this_program(folder: &Path) -> PathBuf {
    let copy = folder.join("programa.exe");
    std::fs::copy(std::env::current_exe().expect("current_exe"), &copy).expect("copiar");
    copy
}

pub(crate) fn own(folder: &Path) -> Root {
    Root::own(folder).expect("abrir la carpeta de prueba")
}

/// Lanza `entry` (una prueba ignorada, con su ruta entera) con esos datos.
pub(crate) fn launch(
    program: &Path,
    entry: &str,
    mode: &str,
    args: &[&str],
    confinement: &Confinement,
) -> ConfinedProcess {
    let mut options = SpawnOptions::new(program);
    options.args = ["--ignored", "--exact", "--nocapture", entry, mode]
        .iter()
        .chain(args)
        .map(ToString::to_string)
        .collect();
    options.hide_window = true;
    options.working_dir = program.parent().map(Path::to_path_buf);
    options.env = Some(minimal_env());
    spawn_confined(options, confinement).expect("lanzar el programa de prueba")
}

/// Lo que Windows necesita para arrancar un programa. Sin `LOCALAPPDATA`, dentro de un
/// contenedor falla con el error 203.
pub(crate) fn minimal_env() -> Vec<(String, String)> {
    [
        "SystemRoot",
        "windir",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "PATH",
    ]
    .iter()
    .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?)))
    .collect()
}

/// Un contenedor al que se le han dado estas carpetas.
pub(crate) fn caged(cage: &Cage, internet: bool, folders: &[(&Path, Access)]) -> Confinement {
    for (folder, access) in folders {
        cage.allow(&own(folder), *access).expect("dar permiso");
    }
    Confinement {
        memory_bytes: None,
        processes: None,
        container: Some(cage.container(internet).expect("capacidades")),
    }
}

/// Los datos que recibe un programa auxiliar detrás de su modo.
pub(crate) fn helper_args() -> Option<(String, Vec<String>)> {
    let mut args = std::env::args()
        .skip_while(|arg| arg != "--nocapture")
        .skip(2);
    Some((args.next()?, args.collect()))
}
