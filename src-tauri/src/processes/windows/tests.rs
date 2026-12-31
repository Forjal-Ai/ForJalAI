//! Pruebas de la capa nativa de procesos (Fase 2.1D.1).
//!
//! El ejecutable auxiliar es el propio binario de pruebas re-ejecutándose en
//! modo ignorado ([`helper_entry`]): inocuo, aislado y sin dependencias. Nunca
//! se usa Basalt ni ningún motor real, y ninguna espera es infinita.

use std::path::{Path, PathBuf};
use std::process::exit;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::CreateHardLinkW;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

use super::{
    FailPoint, OwnedProcess, PipeReadHandle, SpawnOptions, SpawnedProcess, TERMINATE_EXIT_CODE,
    current_process_handle_count, probe_nesting, set_fail_point, spawn, spawn_captured, to_wide_os,
};
use crate::processes::error::ProcessError;

/// Ruta completa del test auxiliar, tal como la ve libtest.
pub(crate) const HELPER: &str = "processes::windows::tests::helper_entry";
/// Modos del auxiliar (prefijo `z` para que nunca coincidan con un nombre de
/// test al filtrar con `--exact`).
pub(crate) const MODE_SLEEP: &str = "zsleep";
pub(crate) const MODE_EXIT: &str = "zexit";
pub(crate) const MODE_ARGS: &str = "zargs";
pub(crate) const MODE_HEARTBEAT: &str = "zheartbeat";
pub(crate) const MODE_PROBE: &str = "zprobe";
/// Dormir N segundos y luego salir con un código concreto (usada por el
/// supervisor para simular una terminación espontánea tardía).
pub(crate) const MODE_EXIT_AFTER: &str = "zexitafter";
/// Escribir líneas de marca `OUT######`/`ERR######` en stdout/stderr para
/// ejercitar la captura de la Fase 2.1D.3A (arg: canal `out|err|both` y nº
/// de líneas).
pub(crate) const MODE_ECHO: &str = "zecho";
/// Escribir salida intensiva (≥ 600 KB) con dos hilos escritores simultáneos
/// en el auxiliar, uno por canal: obliga a lecturas concurrentes o el
/// auxiliar se bloquea contra el tope del conducto.
pub(crate) const MODE_BULK: &str = "zbulk";
/// Líneas troceadas (flush + pausa entre trozos) en ambos canales, terminando
/// con una última línea **sin** `\n` final (Fase 2.1D.3D.1: reensamblado y
/// cierre de línea en EOF).
pub(crate) const MODE_FRAG: &str = "zfrag";
/// Una línea con secreto reconocible en cada canal (redacción, 2.1D.3D.1).
pub(crate) const MODE_SECRET: &str = "zsecret";
/// Volcar lento: una línea `OUT######` cada 10 ms (mantiene el auxiliar vivo
/// mientras los lectores reciben tráfico; prueba de cancelación 2.1D.3D.1).
pub(crate) const MODE_SLOW: &str = "zslow";
/// Como [`MODE_SLOW`] pero el tráfico es SOLO de stderr: demuestra que el
/// plazo de inactividad de la capa de tareas cuenta CUALQUIER salida (un
/// canal basta para reiniciar el plazo; CORRECCIÓN 2 T1.7B).
pub(crate) const MODE_SLOW_ERR: &str = "zslowerr";
/// Divertido intensivo por los DOS conductos (prueba de estrés de canales de
/// la descarga de Strata, CORRECCIÓN 2 T1.7B): un hilo escribe por stdout
/// líneas jsonl de progreso (como el stdout real del setup en modo jsonl) y
/// otro hilo escribe por stderr texto humano (como el stderr del setup), muy
/// por encima del búfer de los conductos anónimos. Si un solo lector
/// atendiera ambos cauces de forma secuencial o dejara de drenar uno, el
/// auxiliar se bloquearía contra el conducto lleno y la tarea no volvería.
/// Argumento: número de líneas por canal (tope duro 100 000).
pub(crate) const MODE_CHATTER: &str = "zchatter";
/// Líneas con errores reconocibles por el motor de diagnóstico (Fase
/// 2.1D.3D.3). Casos: `basic` (dos líneas de puerto repetidas + una de CUDA),
/// `trunc` (una línea larga cuyo patrón cabe pero cuyo final se pierde),
/// `flood` (patrón primero y miles de líneas de relleno después: satura el
/// buffer y descarta la evidencia), `secret` (patrón + líneas con secretos)
/// y `live` (patrón y vivo: se puede detener en marcha).
pub(crate) const MODE_DIAG: &str = "zdiag";
/// Publica su propio PID en un fichero y duerme: permite verificar la
/// terminación completa cuando el PID no llega jamás al llamante (arranques
/// abortados por fallos inyectados de hilos).
pub(crate) const MODE_PID_SLEEP: &str = "zpidsleep";
/// Escucha en un puerto de loopback (lo publica en un fichero) y responde con
/// la identidad de salud de Basalt: ejercita la sonda de disponibilidad sin
/// motor real (Fase 2.1E.2B.1). Argumentos:
/// `[fichero_puerto] [comportamiento] [puerto_fijo]`, donde el comportamiento
/// es `basalt`/vacío (contesta como Basalt y sigue), `other` (contesta como
/// otro servicio) o `vanish` (contesta como Basalt a la primera petición y
/// se marcha: simula deterministamente «el dueño del socket desaparece
/// durante la verificación»), y `puerto_fijo` es opcional: ausente o `0`
/// enlaza un puerto efímero (lo publica en el fichero), un número dado
/// enlaza ese puerto concreto (permite al supervisor conocer el puerto ANTES
/// de lanzar, como en el flujo real de perfiles).
///
/// Desde la Fase 2.1E.3A los comportamientos distinguen la ruta pedida
/// (`GET /health` frente a `GET /v1/models`) para poder ejercitar también la
/// consulta del servicio gestionado:
/// * `basalt-models`: `/health` como Basalt y `/v1/models` con una lista de
///   dos modelos bien formada (verificación completa positiva).
/// * `mismatch`: `/v1/models` válida pero `/health` declarando otro motor
///   (identidad fallida ⇒ datos descartados).
/// * `badjson`: `/v1/models` responde 200 con un cuerpo que no es JSON.
/// * `models500`: `/v1/models` responde 500 (`/health` sigue siendo Basalt).
/// * `vanishmodels`: todo como `basalt-models`, pero tras responder a la
///   primera `/v1/models` cierra el listener y se marcha (determinismo de la
///   revalidación de titularidad posterior a la consulta HTTP).
///
/// Desde T1.7B-2 hay comportamientos que imitan al servicio de Strata
/// (solo lectura; NUNCA se lanza Strata real):
/// * `strata`: `/health` declarando `service == "strata"` con
///   `loaded == true` y `/v1/models` con la forma OpenAI-compatible de
///   Strata (verificada de solo lectura en `serve/server.py`).
/// * `strata-loading`: ídem pero con `loaded == false` («cargando»: la
///   sonda no puede afirmar disponibilidad mientras el modelo carga).
/// * `strata-serve`: como `strata` pero emite además en stdout los eventos
///   jsonl `starting` y `ready` del ciclo de vida de `serve` (con su propio
///   PID) antes de empezar a servir: ejercita la captura del supervisor y
///   la puerta del evento `ready` de la sonda.
/// * `strata-serve-flip`: como `strata-serve` pero con transición
///   determinista «cargando → listo» (las dos primeras `/health` dicen
///   `loaded: false`): la sonda gestiona debe persistir mientras el modelo
///   carga hasta el `listo`.
/// * `llama` (T7): las formas que documenta `llama-server` 1.2.0. Las dos
///   primeras `/health` contestan 503 «cargando»; después `ok`. Al chat contesta con
///   tiempos inventados; un cuarto argumento dice a cuántos tokens por segundo «escribe»,
///   «lee» y «reescribe» (`50,1000,50`; los dos últimos se pueden callar). Reescribe
///   cuando le piden un archivo completo.
/// * `llama-dies` / `llama-slow`: igual, pero al primer mensaje del chat el
///   proceso muere, o no contesta nunca.
/// * `llama-strict`: igual, pero rechaza que le digan cuánto pensar, como hace la
///   plantilla de algún modelo.
/// * `strata-fail`: escribe una línea que el motor de diagnóstico existente
///   reconoce (puerto en uso), el evento jsonl `failed` (fase `startup`,
///   código 6) y sale con ese código sin escuchar: fallo de arranque
///   diagnosticable con registros reales.
pub(crate) const MODE_LISTEN: &str = "zlisten";
/// Lanza como **hijo directo** suyo al listener (`zlisten`) y permanece vivo:
/// el puerto pasa a ser de un descendiente del Job Object del proceso
/// gestionado. Argumentos:
/// `[fichero_puerto] [fichero_pid_hijo] [comportamiento] [puerto_fijo]`
/// (publica el PID del listener en `fichero_pid_hijo`).
pub(crate) const MODE_LISTEN_CHILD: &str = "zlistenchild";
/// Como [`MODE_LISTEN_CHILD`] pero dos niveles: lanza a `zlistenchild`, que a
/// su vez lanza al listener. El dueño del socket es un **descendiente
/// indirecto**; `fichero_pid_hijo` lo publica el intermedio con el PID del
/// listener. Mismos argumentos que [`MODE_LISTEN_CHILD`].
pub(crate) const MODE_LISTEN_GRAND: &str = "zlistengrand";
/// Topología REAL de hand-over de Strata (T1.7B corrección, evidencia de
/// ejecución real 2026-12-12): el proceso gestionado (padre) lanza un hijo
/// que emite en stdout los eventos jsonl `starting`/`ready` del ciclo de
/// vida con su PROPIO pid (como el Control que recibe la línea de mando vía
/// `strata_cli/handover.py`) y sirve `/health` y `/v1/models` de Strata en un
/// puerto fijo. El hijo HEREDA stdout/stderr (el hand-over real usa
/// `subprocess.call` sin redirección), así que sus eventos llegan a la
/// captura del supervisor. El puerto lo posee el hijo (miembro del job), no
/// el gestionado. Argumentos:
/// `[fichero_puerto, fichero_pid_hijo, puerto_fijo]` (publica el PID del
/// hijo en `fichero_pid_hijo`).
pub(crate) const MODE_STRATA_HANDOVER: &str = "zstratahandover";
/// Imprime en stdout el valor de cada variable de entorno nombrada en los
/// argumentos (`NOMBRE=valor` o `NOMBRE=<absente>`): valida el viaje del
/// bloque de entorno personalizado de T1.5B (`SpawnOptions.env` →
/// `CreateProcessW` lpEnvironment → entorno del hijo).
pub(crate) const MODE_ENV: &str = "zenv";
/// Escribe un fichero a un ritmo CONOCIDO (CORRECCIÓN 3 T1.7B): simula una
/// descarga que escribe sostenidamente para ejercitar el sondeo de los
/// contadores de E/S del job. Argumentos: `[fichero, total_bytes,
/// total_ms]` (bloques de 1 MiB, pausa repartida entre bloques).
pub(crate) const MODE_WRITE_RATE: &str = "zwriterate";

/// Códigos de salida estables del auxiliar.
const EXIT_RUN_OK: u32 = 7;
const EXIT_PROBE_ALIVE: u32 = 0;
const EXIT_PROBE_DEAD: u32 = 3;

/// Tope duro de cualquier espera en las pruebas.
const WAIT_LIMIT: Duration = Duration::from_secs(45);

/// Serie para nombres de directorio de prueba únicos.
static DIR_SEQ: AtomicU32 = AtomicU32::new(0);

/// Directorio temporal exclusivo de una prueba, borrado al terminar.
pub(crate) struct TestDir {
    path: PathBuf,
}

impl TestDir {
    pub(crate) fn new(tag: &str) -> Self {
        let seq = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("reloj del sistema")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "law-proc21d-{tag}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("crear el directorio de prueba");
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        // Nunca toca los procesos: los procesos de cada prueba ya se limpiaron
        // al perderse de alcance su OwnedProcess (job KillOnJobClose).
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Enlace duro del auxiliar, solo si el entorno prohíbe anidar jobs. Se
/// conserva durante toda la sesión de pruebas y no se borra al terminar
/// (limitación documentada): lleva el PID en el nombre para poder
/// identificarlo, y cada nueva sesión intenta reutilizar/borrar el anterior.
fn linked_exe() -> &'static Path {
    static LINK: OnceLock<PathBuf> = OnceLock::new();
    LINK.get_or_init(|| {
        let exe = std::env::current_exe().expect("current_exe");
        let name = format!("law-proc21d-helper-{}.exe", std::process::id());
        let mut candidates = vec![std::env::temp_dir()];
        if let Some(parent) = exe.parent() {
            candidates.push(parent.to_path_buf());
        }
        for dir in candidates {
            let link = dir.join(&name);
            let _ = std::fs::remove_file(&link);
            let link_wide = to_wide_os(link.as_os_str()).expect("ruta del enlace en UTF-16");
            let exe_wide = to_wide_os(exe.as_os_str()).expect("ruta del auxiliar en UTF-16");
            // SAFETY: ambos punteros apuntan a UTF-16 terminados en NUL,
            // vivos durante la llamada; sin atributos de seguridad (nulo).
            let ok = unsafe { CreateHardLinkW(link_wide.as_ptr(), exe_wide.as_ptr(), ptr::null()) };
            if ok != 0 {
                return link;
            }
        }
        panic!(
            "el entorno de pruebas está dentro de un Job Object que prohíbe anidar y no ha sido \
             posible crear un enlace duro del auxiliar (posible TEMP en la consola pseudo del \
             terminal \\Base\\0); lanza cargo test desde una sesión sin ese job"
        )
    })
    .as_path()
}

/// Comprueba (una sola vez) si el entorno prohíbe crear jobs propios.
///
/// El sondeo se ejecuta SIEMPRE en un hilo dedicado: los puntos de fallo
/// inyectados son `thread_local`, y si el sondeo corriera en el hilo de la
/// prueba consumía el fallo activo del `JobObject::new()` real (rompía
/// `injected_failures_clean_up` cuando esta prueba es la primera en sondear).
fn nesting_denies_job() -> bool {
    static DENIES: OnceLock<bool> = OnceLock::new();
    *DENIES.get_or_init(|| {
        let handle = std::thread::spawn(probe_nesting);
        let outcome = match handle.join() {
            Ok(outcome) => outcome,
            Err(_) => Err(ProcessError::InvalidUnicode),
        };
        matches!(
            outcome,
            Err(ProcessError::Native {
                code: ERROR_ACCESS_DENIED,
                ..
            })
        )
    })
}

/// Ruta del ejecutable auxiliar (el binario de pruebas, o su enlace duro si
/// el entorno prohíbe anidar jobs).
pub(crate) fn helper_exe() -> PathBuf {
    if nesting_denies_job() {
        linked_exe().to_path_buf()
    } else {
        std::env::current_exe().expect("current_exe")
    }
}

/// Opciones para reejecutar este binario en modo auxiliar ignorado, sin
/// lanzarlo aún: permite que el supervisor lance sus propios auxiliares a
/// través de [`super::spawn`].
pub(crate) fn helper_options(mode: &str, extra: &[&str]) -> SpawnOptions {
    let mut args = vec![
        "--ignored".to_string(),
        "--exact".to_string(),
        HELPER.to_string(),
        mode.to_string(),
    ];
    args.extend(extra.iter().map(|s| (*s).to_string()));
    let mut options = SpawnOptions::new(helper_exe());
    options.args = args;
    options.hide_window = true;
    options
}

/// Reejecuta este binario en modo auxiliar ignorado, bajo nuestro control.
pub(crate) fn spawn_helper(mode: &str, extra: &[&str]) -> Result<OwnedProcess, ProcessError> {
    spawn(helper_options(mode, extra))
}

/// [`spawn_helper`] que aborta la prueba si el auxiliar no arranca.
pub(crate) fn must_spawn_helper(mode: &str, extra: &[&str]) -> OwnedProcess {
    spawn_helper(mode, extra)
        .unwrap_or_else(|e| panic!("no se pudo lanzar el auxiliar {mode}: {e}"))
}

/// Espera la terminación del auxiliar devolviendo su código de salida.
fn wait_exit(proc: &OwnedProcess, timeout: Duration) -> u32 {
    proc.wait(timeout)
        .expect("espera nativa")
        .unwrap_or_else(|| panic!("el auxiliar no terminó en {:?}", timeout))
}

/// Sondea si un PID existe consultando el kernel con derechos limitados.
/// Solo lee: nunca termina por PID (la red de seguridad es el job de cada
/// proceso, no este sondeo). Requiere [`tree_guard`] mientras dure.
pub(crate) fn probe_alive(pid: u32) -> bool {
    let proc = spawn_helper(MODE_PROBE, &[&pid.to_string()])
        .unwrap_or_else(|e| panic!("no se pudo lanzar el sondeo de PID {pid}: {e}"));
    match wait_exit(&proc, WAIT_LIMIT) {
        EXIT_PROBE_ALIVE => true,
        EXIT_PROBE_DEAD => false,
        other => panic!("sondeo de PID {pid} devolvió código inesperado {other}"),
    }
}

/// Espera (acotada) a que un PID desaparezca. `true` si desapareció.
///
/// El llamante DEBE sostener ya [`tree_guard`]: `std::sync::Mutex` no es
/// reentrante y volver a adquirirlo aquí desde el mismo hilo deadlocka para
/// siempre (causa de las pruebas colgadas +60 s de la ejecución anterior).
pub(crate) fn wait_pid_gone(pid: u32, timeout: Duration) -> bool {
    let start = Instant::now();
    loop {
        if !probe_alive(pid) {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Espera a que el latido escriba el PID de su hijo y lo devuelve.
fn wait_child_pid(file: &Path, timeout: Duration) -> u32 {
    wait_u32_file(file, timeout)
}

/// Espera a que un fichero contenga un `u32` (PID o puerto) y lo devuelve.
pub(crate) fn wait_u32_file(file: &Path, timeout: Duration) -> u32 {
    let start = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(file) {
            if let Ok(value) = text.trim().parse::<u32>() {
                return value;
            }
        }
        assert!(
            start.elapsed() < timeout,
            "{file:?} no llegó a contener un número en {timeout:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Serializa las pruebas que manipulan el árbol de procesos o cuentan handles
/// del proceso de pruebas, para que el ruido de unas no afecte a otras.
pub(crate) fn tree_guard() -> MutexGuard<'static, ()> {
    static TREE_LOCK: Mutex<()> = Mutex::new(());
    TREE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

// --- auxiliar de prueba (se relanza a sí mismo) ---

/// Punto de entrada del auxiliar: este mismo test, pero relanzado con
/// `--ignored --exact` y un modo que decide su comportamiento. Inocuo y con
/// límites duros en todos los modos.
#[test]
#[ignore = "auxiliar relanzado por las pruebas de procesos"]
fn helper_entry() {
    let argv: Vec<String> = std::env::args().collect();
    // argv: [exe, --ignored, --exact, HELPER, modo, extras...]
    let mode = argv
        .get(4)
        .map(String::as_str)
        .expect("el auxiliar necesita un modo (argv[4])");
    let extra: &[String] = &argv[5..];
    match mode {
        MODE_SLEEP => {
            // Dormir N segundos con tope duro de 30 s.
            let secs: u64 = extra
                .first()
                .and_then(|s| s.parse().ok())
                .unwrap_or(5)
                .min(30);
            std::thread::sleep(Duration::from_secs(secs));
            exit(0);
        }
        MODE_EXIT => {
            let code: i32 = extra
                .first()
                .and_then(|s| s.parse().ok())
                .expect("zexit necesita un código numérico");
            exit(code);
        }
        MODE_ARGS => helper_args(extra),
        MODE_HEARTBEAT => helper_heartbeat(extra),
        MODE_PROBE => helper_probe(extra),
        MODE_EXIT_AFTER => {
            // Dormir N segundos (tope duro 30 s) y salir con un código dado:
            // simula un servicio que muere espontáneamente tras estar listo.
            let secs: u64 = extra
                .first()
                .and_then(|s| s.parse().ok())
                .unwrap_or(2)
                .min(30);
            let code: i32 = extra
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(EXIT_RUN_OK as i32);
            std::thread::sleep(Duration::from_secs(secs));
            exit(code);
        }
        MODE_ECHO | MODE_BULK => {
            if mode == MODE_ECHO {
                helper_echo(extra);
            } else {
                helper_bulk(extra);
            }
        }
        MODE_FRAG => helper_frag(),
        MODE_SECRET => helper_secret(),
        MODE_SLOW => helper_slow(extra),
        MODE_SLOW_ERR => helper_slow_err(extra),
        MODE_CHATTER => helper_chatter(extra),
        MODE_DIAG => helper_diag(extra),
        MODE_PID_SLEEP => {
            // Publica su propio PID (fichero de la prueba) y duerme N segundos
            // con tope duro de 30 s.
            let outfile = extra
                .first()
                .expect("zpidsleep necesita un fichero de salida (argv)");
            let secs: u64 = extra
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(10)
                .min(30);
            std::fs::write(outfile, std::process::id().to_string())
                .expect("zpidsleep no pudo escribir su PID");
            std::thread::sleep(Duration::from_secs(secs));
            exit(0);
        }
        MODE_LISTEN => helper_listen(extra),
        MODE_LISTEN_CHILD => helper_listen_tree(extra, false),
        MODE_LISTEN_GRAND => helper_listen_tree(extra, true),
        MODE_STRATA_HANDOVER => helper_strata_handover(extra),
        MODE_WRITE_RATE => helper_write_rate(extra),
        MODE_ENV => {
            // Imprime `NOMBRE=valor` o `NOMBRE=<absente>` por cada variable
            // nombrada en los argumentos: valida el bloque de entorno
            // personalizado que recibió el hijo (T1.5B). Se escribe con
            // `BufWriter` + `flush` explícito (el mismo mecanismo que
            // `write_out_lines`) para que la salida llegue al conducto que
            // captura la capa de tarea.
            use std::io::Write;
            let mut out = std::io::BufWriter::with_capacity(1 << 15, std::io::stdout());
            for name in extra {
                let line = match std::env::var(name) {
                    Ok(value) => format!("{name}={value}\n"),
                    Err(_) => format!("{name}=<absente>\n"),
                };
                if out.write_all(line.as_bytes()).is_err() {
                    break;
                }
            }
            let _ = out.flush();
            exit(0);
        }
        other => panic!("modo auxiliar desconocido: {other}"),
    }
}

/// Escribe una marca solo si la lista de argumentos recibida por la línea de
/// órdenes (tras el par `input output`) es idéntica a la esperada (leída del
/// JSON de entrada). Así se ejercita el viaje de ida y vuelta real:
/// `join_command_line` → `CreateProcessW` → `CommandLineToArgvW` → `argv`.
fn helper_args(extra: &[String]) {
    let (input, output) = (&extra[0], &extra[1]);
    let expected: Vec<String> = serde_json::from_str(
        &std::fs::read_to_string(input).expect("no se pudo leer el JSON de argumentos"),
    )
    .expect("JSON de argumentos inválido");
    // `extra` ya excluye las 4 piezas fijas y el modo; descartamos también el
    // par `input output`: lo que sigue son los argumentos hostiles recibidos.
    let received: Vec<String> = extra[2..].to_vec();
    assert_eq!(
        received, expected,
        "el auxiliar no recibió los argumentos exactos"
    );
    std::fs::write(output, b"ok").expect("no se pudo escribir la marca de argumentos");
    exit(0);
}

/// Lanza un hijo durmiente, publica su PID y permanece vivo (30 s).
fn helper_heartbeat(extra: &[String]) {
    let outfile = &extra[0];
    let child = std::process::Command::new(std::env::current_exe().expect("current_exe"))
        .args(["--ignored", "--exact", HELPER, MODE_SLEEP, "30"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("el latido no pudo lanzar su hijo");
    let child_pid = child.id();
    std::fs::write(outfile, child_pid.to_string())
        .expect("el latido no pudo escribir el PID de su hijo");
    std::thread::sleep(Duration::from_secs(30));
    exit(0);
}

/// Sondeo de existencia de un PID: termina con `EXIT_PROBE_ALIVE` o
/// `EXIT_PROBE_DEAD`. Solo lee; no termina nada.
fn helper_probe(extra: &[String]) {
    let pid: u32 = extra[0].parse().expect("zprobe necesita un PID numérico");
    // SAFETY: OpenProcess con PROCESS_QUERY_LIMITED_INFORMATION (solo lectura
    // de estado). El handle, si es válido, se cierra obligatoriamente aquí.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        // `exit` toma i32; los códigos de prueba son bajos y seguros.
        exit(EXIT_PROBE_DEAD as i32);
    }
    // SAFETY: handle recién abierto por nosotros y aún sin cerrar.
    unsafe { CloseHandle(handle) };
    exit(EXIT_PROBE_ALIVE as i32);
}

// --- auxiliares de escucha HTTP (Fase 2.1E.2B.1) ---

/// Tope duro de vida de cualquier auxiliar listener: ni siquiera un bug del
/// propio auxiliar puede dejar un socket abierto más allá de ese plazo.
const LISTEN_LIFETIME: Duration = Duration::from_secs(25);
/// Tope duro de peticiones atendidas por un listener (contra ruido de
/// escaneos locales).
const LISTEN_REQUEST_CAP: usize = 32;

/// El cuerpo de una petición de la que ya se leyó `head`.
fn read_body(stream: &mut std::net::TcpStream, head: &[u8]) -> String {
    use std::io::Read;
    let mut request = head.to_vec();
    let mut buffer = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(&request).into_owned();
        if let Some((headers, _)) = text.split_once("\r\n\r\n") {
            let length: usize = headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, value)| value.trim().parse().ok())
                .unwrap_or(0);
            let body = &request[headers.len() + 4..];
            if body.len() >= length {
                return String::from_utf8_lossy(body).into_owned();
            }
        }
        match stream.read(&mut buffer) {
            Ok(n) if n > 0 => request.extend_from_slice(&buffer[..n]),
            _ => return String::new(),
        }
    }
}

/// Respuesta de chat con los `timings` que documenta llama.cpp. La primera
/// (el calentamiento) va diez veces más lenta y cada una de las siguientes un
/// 1 % más rápida. Sin los parámetros que fijan la prueba de velocidad no hay
/// tiempos.
fn llama_chat_json(body: &str, served: u32, speed: f64, read_speed: f64) -> String {
    let asked: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let fixed = asked["temperature"] == 0.0
        && asked["ignore_eos"] == true
        && asked["seed"].is_u64()
        && asked["stream"] == false;
    let written = asked["max_tokens"].as_u64().unwrap_or(0);
    let factor = if served == 1 {
        0.1
    } else {
        1.0 + f64::from(served - 2) * 0.01
    };
    let reused = asked["cache_prompt"] == true && served > 1;
    let (read, cached) = if reused { (1, 1_199) } else { (1_200, 0) };
    let mut answer = serde_json::json!({
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "…"},
                     "finish_reason": "length"}],
    });
    if fixed {
        answer["timings"] = serde_json::json!({
            "cache_n": cached,
            "prompt_n": read,
            "prompt_ms": f64::from(read) / (read_speed * factor) * 1000.0,
            "predicted_n": written,
            "predicted_ms": written as f64 / (speed * factor) * 1000.0,
        });
    }
    answer.to_string()
}

/// `zlisten`: publica el puerto de un bind propio en `127.0.0.1` y responde
/// JSON de salud. El bucle es no bloqueante con pausa acotada y dos topes
/// duros (tiempo y peticiones): el auxiliar jamás queda vivo indefinidamente.
fn helper_listen(extra: &[String]) {
    use std::io::{Read, Write};
    let portfile = extra
        .first()
        .expect("zlisten necesita un fichero de puerto (argv)");
    let behavior = extra.get(1).map(String::as_str).unwrap_or("basalt");
    // `strata-fail` (T1.7B-2): simula un fallo de arranque del servicio de
    // Strata: escribe en stderr una línea que el motor de diagnóstico
    // existente reconoce (puerto en uso) y en stdout el evento jsonl
    // `failed` (fase `startup`, código documentado 6) y sale con ese
    // código. NUNCA escucha: el supervisor detecta la terminación
    // inesperada y la vista de estado compone la frase llana sobre los
    // registros reales.
    if behavior == "strata-fail" {
        use std::io::Write;
        let mut err = std::io::stderr();
        let _ = writeln!(
            err,
            "error: could not bind to 0.0.0.0:8080: Address already in use"
        );
        let _ = err.flush();
        let mut out = std::io::stdout();
        let _ = writeln!(
            out,
            r#"{{"schema_version":1,"event":"failed","at":0,"phase":"startup","exit_code":6}}"#
        );
        let _ = out.flush();
        exit(6);
    }
    // Puerto fijo opcional (arg 3): si no se da o es 0, efímero.
    let fixed_port: u16 = extra.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut listener = Some(
        std::net::TcpListener::bind(("127.0.0.1", fixed_port))
            .unwrap_or_else(|e| panic!("zlisten no pudo enlazar en {fixed_port}: {e}")),
    );
    let port = listener
        .as_ref()
        .expect("listener")
        .local_addr()
        .expect("dirección del listener")
        .port();
    std::fs::write(portfile, port.to_string()).expect("zlisten no pudo publicar su puerto");
    // `strata-serve` y `strata-serve-flip`: emiten en stdout los eventos
    // jsonl de ciclo de vida (`starting` y `ready`) que emite
    // `strata serve --output jsonl` antes de servir (verificados de solo
    // lectura en `strata_cli/cli.py::_serve_jsonl` y `serve/server.py`): la
    // captura del supervisor los publica en el buffer de registros y la
    // sonda de Strata verifica la puerta del evento `ready` con el PID
    // propio del auxiliar. El PID viaja tal cual lo emitiría el servicio
    // (`os.getpid()` del proceso que sirve).
    if behavior == "strata-serve" || behavior == "strata-serve-flip" {
        use std::io::Write;
        let pid = std::process::id();
        let starting = format!(
            concat!(
                r#"{{"schema_version":1,"event":"starting","at":0,"profile":null,"#,
                r#""model_id":"modelo-strata","pid":{}}}"#
            ),
            pid
        );
        let ready = format!(
            concat!(
                r#"{{"schema_version":1,"event":"ready","at":0,"instance_id":"inst-prueba","#,
                r#""pid":{},"api_url":"http://127.0.0.1:{}","bound_host":"127.0.0.1","#,
                r#""bound_port":{},"model_id":"modelo-strata","model_state":"ready","#,
                r#""api_state":"ready"}}"#
            ),
            pid, port, port
        );
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{starting}");
        let _ = writeln!(out, "{ready}");
        let _ = out.flush();
    }
    listener
        .as_ref()
        .expect("listener")
        .set_nonblocking(true)
        .expect("zlisten no pudo activar no bloqueante");
    let started = Instant::now();
    let mut served = 0usize;
    // Contador de peticiones `/health` (lo usa `strata-serve-flip` para la
    // transición determinista «cargando → listo»).
    let mut health_served = 0usize;
    let mut chats_served = 0u32;
    let mut files_served = 0u32;
    let speeds: Vec<f64> = extra
        .get(3)
        .map(|list| list.split(',').filter_map(|it| it.parse().ok()).collect())
        .unwrap_or_default();
    let chat_speed = speeds.first().copied().unwrap_or(50.0);
    let read_speed = speeds.get(1).copied().unwrap_or(chat_speed * 20.0);
    let file_speed = speeds.get(2).copied().unwrap_or(chat_speed);
    while started.elapsed() < LISTEN_LIFETIME && served < LISTEN_REQUEST_CAP {
        match listener.as_mut().expect("listener").accept() {
            Ok((mut stream, _peer)) => {
                // En Windows la conexión aceptada HEREDA el modo no bloqueante
                // del listener: sin esto, `read` vuelve vacío si la petición
                // aún no ha llegado (el plazo de abajo no se aplica) y se
                // responde `/health` a quien pidió `/v1/models`.
                stream
                    .set_nonblocking(false)
                    .expect("zlisten no pudo volver a modo bloqueante");
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                let mut request = [0u8; 1024];
                // El contenido de la petición es irrelevante: siempre se
                // responde la misma salud.
                let n = stream.read(&mut request).unwrap_or(0);
                // ¿Es la comprobación de salud real de la sonda? La
                // precomprobación de titularidad conecta sin escribir nada,
                // así que `/health` distingue ambas (y ningún escaneo local
                // ajeno dispara el comportamiento especial).
                let is_health = request[..n].starts_with(b"GET /health");
                // Para los comportamientos con API de modelos (2.1E.3A) el
                // criterio es la ruta pedida: `/v1/models` es la petición
                // fuerte de la consulta; `/health`, la de identidad.
                let is_models = request[..n].starts_with(b"GET /v1/models");
                let is_props = request[..n].starts_with(b"GET /props");
                // Chat (T7, prueba de velocidad): hay que leer el cuerpo
                // entero, o al cerrar se perdería la respuesta.
                let is_chat = request[..n].starts_with(b"POST /v1/chat/completions");
                let chat_body = if is_chat {
                    read_body(&mut stream, &request[..n])
                } else {
                    String::new()
                };
                let is_file = chat_body.contains("Devuelve el archivo completo");
                match behavior {
                    "llama-dies" if is_chat => exit(7),
                    // Mucho más de lo que espera la prueba que lo cancela.
                    "llama-slow" if is_chat => std::thread::sleep(LISTEN_LIFETIME),
                    _ => {}
                }
                let llama_answers = behavior.starts_with("llama");
                let refused = behavior == "llama-strict" && chat_body.contains("reasoning_effort");
                if is_health {
                    health_served += 1;
                }
                const LLAMA_MODELS_JSON: &str = concat!(
                    r#"{"object":"list","models":[{"name":"modelo-llama","model":"modelo-llama"}],"#,
                    r#""data":[{"id":"modelo-llama","aliases":["modelo-llama"],"object":"model","#,
                    r#""created":1795899167,"owned_by":"llamacpp","#,
                    r#""architecture":{"input_modalities":["text"],"output_modalities":["text"]},"#,
                    r#""meta":{"n_ctx_train":40960,"n_params":1}}]}"#
                );
                // Lista canónica de modelos del auxiliar: la consumen las
                // pruebas de verificación completa y de identidad fallida.
                const MODELS_JSON: &str = concat!(
                    r#"{"object":"list","data":["#,
                    r#"{"id":"modelo-a","created":1795899167,"owned_by":"basalt","#,
                    r#""status":{"value":"loaded"},"asleep":false,"meta":{"n_ctx":1024}},"#,
                    r#"{"id":"modelo-b","owned_by":"basalt"}]}"#
                );
                // Lista de modelos con la forma OpenAI-compatible de Strata
                // (T1.7B-2, verificada de solo lectura en `serve/server.py`:
                // `data[].id`/`status.value`/`meta.n_ctx`/modalidades): la
                // parsea el MISMO parseador de Basalt.
                const STRATA_MODELS_JSON: &str = concat!(
                    r#"{"object":"list","data":["#,
                    r#"{"id":"modelo-strata","object":"model","created":1795899167,"#,
                    r#""owned_by":"strata","status":{"value":"loaded"},"#,
                    r#""max_model_len":32768,"context_length":32768,"#,
                    r#""limit":{"context":32768,"output":4096},"#,
                    r#""meta":{"n_ctx":32768,"llamaswap":{"max_output_tokens":4096}},"#,
                    r#""architecture":{"input_modalities":["text"],"output_modalities":["text"]}}]}"#
                );
                let health_basalt = r#"{"status":"ok","service":"basalt"}"#;
                let health_other = r#"{"status":"ok","service":"otro-motor"}"#;
                // `/health` de Strata (T1.7B-2): `service` es la identidad y
                // `loaded` distingue «cargando» de «listo» (verificado de
                // solo lectura en `serve/server.py`).
                let health_strata_loaded = concat!(
                    r#"{"status":"ok","service":"strata","loaded":true,"#,
                    r#""max_context":32768,"model":"modelo-strata","family":"qwen","#,
                    r#""images":false,"api_key":false,"image_generation":false}"#
                );
                let health_strata_loading = concat!(
                    r#"{"status":"ok","service":"strata","loaded":false,"#,
                    r#""max_context":32768,"model":"modelo-strata","family":"qwen","#,
                    r#""images":false,"api_key":false,"image_generation":false}"#
                );
                // El resto es igual: solo cambia lo que hace con el chat.
                let behavior = if llama_answers { "llama" } else { behavior };
                let (status_code, body): (u16, String) = match (behavior, is_models) {
                    ("llama", false) if refused => (500, r#"{"error":{"code":500}}"#.into()),
                    ("llama", false) if is_chat => {
                        let (served, speed) = if is_file {
                            (&mut files_served, file_speed)
                        } else {
                            (&mut chats_served, chat_speed)
                        };
                        *served += 1;
                        let answer = llama_chat_json(&chat_body, *served, speed, read_speed);
                        (200, answer)
                    }
                    ("llama", true) => (200, LLAMA_MODELS_JSON.to_string()),
                    ("llama", false) if is_props => (
                        200,
                        concat!(
                            r#"{"default_generation_settings":{"n_ctx":8192},"#,
                            r#""total_slots":4,"build_info":"b13368-0abc123"}"#
                        )
                        .to_string(),
                    ),
                    ("llama", false) if health_served <= 2 => (
                        503,
                        r#"{"error":{"code":503,"message":"Loading model","type":"unavailable_error"}}"#
                            .to_string(),
                    ),
                    ("llama", false) => (200, r#"{"status":"ok"}"#.to_string()),
                    ("basalt-models", true) => (200, MODELS_JSON.to_string()),
                    ("basalt-models", false) => (200, health_basalt.to_string()),
                    ("mismatch", true) => (200, MODELS_JSON.to_string()),
                    ("mismatch", false) => (200, health_other.to_string()),
                    ("badjson", true) => (200, "esto-no-es-json{".to_string()),
                    ("badjson", false) => (200, health_basalt.to_string()),
                    ("models500", true) => (500, r#"{"error":"fallo de carga"}"#.to_string()),
                    ("models500", false) => (200, health_basalt.to_string()),
                    ("vanishmodels", true) => (200, MODELS_JSON.to_string()),
                    ("vanishmodels", false) => (200, health_basalt.to_string()),
                    ("strata", true) => (200, STRATA_MODELS_JSON.to_string()),
                    ("strata", false) => (200, health_strata_loaded.to_string()),
                    ("strata-loading", _) => (200, health_strata_loading.to_string()),
                    ("strata-serve", true) => (200, STRATA_MODELS_JSON.to_string()),
                    ("strata-serve", false) => (200, health_strata_loaded.to_string()),
                    ("strata-serve-flip", true) => (200, STRATA_MODELS_JSON.to_string()),
                    // Transición determinista «cargando → listo» CON los
                    // eventos jsonl del ciclo de vida: la sonda gestiona
                    // debe persistir mientras el modelo carga.
                    ("strata-serve-flip", false) if health_served <= 2 => {
                        (200, health_strata_loading.to_string())
                    }
                    ("strata-serve-flip", false) => (200, health_strata_loaded.to_string()),
                    ("other", _) => (200, health_other.to_string()),
                    _ => (200, health_basalt.to_string()),
                };
                let status_text = if status_code == 200 {
                    "OK"
                } else {
                    "Internal Server Error"
                };
                let response = format!(
                    "HTTP/1.1 {status_code} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                served += 1;
                if behavior == "vanishmodels" && is_models {
                    // Misma determinística que `vanish` (ver comentario allá):
                    // primero se CIERRA el listener (la fila `LISTEN` sale de
                    // la tabla TCP antes de que el consultante revalide la
                    // titularidad), después la respuesta ya quedó en el búfer
                    // del kernel y el proceso se marcha.
                    let _ = listener.take();
                    drop(stream);
                    exit(0);
                }
                if behavior == "vanish" && is_health {
                    // El hijo desaparece justo tras responder al `/health` de
                    // la sonda. El orden hace determinista la revalidación de
                    // titularidad posterior: primero se CIERRA el socket de
                    // escucha (la fila `LISTEN` sale de la tabla TCP del kernel
                    // antes de que la sonda revalide) y solo después se corta
                    // la conexión y el proceso. Si dependiera del orden de
                    // limpieza del kernel al morir el proceso, la revalidación
                    // podría ver aún el puerto adjudicado al hijo (carrera
                    // observada en ejecución). La respuesta ya quedó en el
                    // búfer del kernel: la sonda la lee aunque el proceso muera
                    // a continuación.
                    let _ = listener.take();
                    drop(stream);
                    exit(0);
                }
                drop(stream);
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break,
        }
    }
    exit(0);
}

/// `zlistenchild` / `zlistengrand`: lanza (directa o indirectamente) al
/// listener y permanece vivo hasta que el Job Object lo termine. El hijo se
/// crea con `std::process::Command`, que omite el flag de escape, así que el
/// hijo **hereda el Job Object** del auxiliar: exactamente el caso Basalt →
/// Python que la sonda debe aceptar.
fn helper_listen_tree(extra: &[String], indirect: bool) {
    let started = Instant::now();
    let portfile = extra
        .first()
        .expect("listener en árbol necesita fichero de puerto (argv)");
    let childpidfile = extra.get(1).expect("fichero de PID del listener (argv)");
    let behavior = extra.get(2).map(String::as_str).unwrap_or("basalt");
    let fixed_port = extra.get(3).map(String::as_str).unwrap_or("0");
    let child_mode = if indirect {
        MODE_LISTEN_CHILD
    } else {
        MODE_LISTEN
    };
    // Los argumentos del hijo según su modo: `zlisten` recibe
    // `[fichero de puerto, comportamiento, fijo]`; `zlistenchild` añade el
    // fichero de PID entre medias.
    let mut child_args = vec![
        "--ignored".to_string(),
        "--exact".to_string(),
        HELPER.to_string(),
        child_mode.to_string(),
        portfile.clone(),
    ];
    if indirect {
        child_args.push(childpidfile.clone());
    }
    child_args.push(behavior.to_string());
    child_args.push(fixed_port.to_string());
    let mut child = std::process::Command::new(std::env::current_exe().expect("current_exe"))
        .args(child_args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("no se pudo lanzar el listener");
    if !indirect {
        // El listener es hijo directo nuestro: publicamos su PID. En el caso
        // indirecto lo publica el intermedio (así el fichero siempre contiene
        // el PID del listener real, con un solo escritor).
        std::fs::write(childpidfile, child.id().to_string())
            .expect("no se pudo publicar el PID del listener");
    }
    // Esperar al listener es obligatorio dos veces: mantiene vivo al árbol
    // hasta que el Job Object lo termine, y **recoge (reap)** su proceso al
    // morir. Si aquí solo se durmiera, la handle del `Child` de std dejaría
    // el PID visible para `OpenProcess` aunque el listener hubiera muerto, y
    // `wait_pid_gone` no lo vería desaparecer jamás. Tras el reap, el padre
    // aguanta hasta el mismo tope duro del listener: así una prueba puede
    // comprobar que el proceso gestionado sigue vivo tras la marcha del
    // listener (la sonda no mata a nadie), y el Job Object sigue barriendo el
    // árbol entero si algo lo termina antes del tope.
    let status = child.wait();
    // Marca de recolección: el padre deja constancia objetiva de que el
    // listener terminó (con su código). Las pruebas la usan en lugar de
    // «PID ausente» porque un Job Object vivo sostiene referencias a sus
    // procesos: el PID de un miembro ya muerto sigue siendo abreble por
    // `OpenProcess` mientras el job exista, y sondear su desaparición sería
    // una espera imposible.
    let _ = std::fs::write(
        format!("{childpidfile}.exited"),
        match status {
            Ok(status) => status.code().unwrap_or(-1).to_string(),
            Err(_) => "wait-error".to_string(),
        },
    );
    let slept = started.elapsed();
    if slept < LISTEN_LIFETIME {
        std::thread::sleep(LISTEN_LIFETIME - slept);
    }
    exit(0);
}

/// `zstratahandover`: la topología REAL de hand-over de Strata (T1.7B
/// corrección). El gestionado (padre) lanza al hijo `zlisten strata-serve`
/// SIN redirigir stdout/stderr: el hijo hereda los conductos del padre (como
/// el `subprocess.call` del hand-over real de `strata_cli/handover.py`), así
/// que sus eventos jsonl —emitidos con el PID del HIJO— llegan a la captura
/// del supervisor, y el puerto lo posee el hijo (miembro del job). El padre
/// publica el PID del hijo, lo espera y permanece vivo hasta el tope duro
/// (mantiene el árbol vivo mientras la prueba sondea).
fn helper_strata_handover(extra: &[String]) {
    let started = Instant::now();
    let portfile = extra
        .first()
        .expect("zstratahandover necesita fichero de puerto (argv)");
    let childpidfile = extra
        .get(1)
        .expect("zstratahandover necesita fichero de PID del hijo (argv)");
    let fixed_port = extra.get(2).map(String::as_str).unwrap_or("0");
    // El hijo HEREDA stdout/stderr: sin redirección alguna (a diferencia de
    // `helper_listen_tree`, que los anula porque allí el hijo solo escucha).
    let mut child = std::process::Command::new(std::env::current_exe().expect("current_exe"))
        .args([
            "--ignored".to_string(),
            "--exact".to_string(),
            HELPER.to_string(),
            MODE_LISTEN.to_string(),
            portfile.clone(),
            "strata-serve".to_string(),
            fixed_port.to_string(),
        ])
        .spawn()
        .expect("no se pudo lanzar el hijo del traspaso");
    std::fs::write(childpidfile, child.id().to_string())
        .expect("no se pudo publicar el PID del hijo");
    // Esperar al hijo: mantiene vivo al árbol hasta que el Job Object lo
    // termine y recoge su proceso al morir (misma razón que en
    // `helper_listen_tree`).
    let status = child.wait();
    let _ = std::fs::write(
        format!("{childpidfile}.exited"),
        match status {
            Ok(status) => status.code().unwrap_or(-1).to_string(),
            Err(_) => "wait-error".to_string(),
        },
    );
    let slept = started.elapsed();
    if slept < LISTEN_LIFETIME {
        std::thread::sleep(LISTEN_LIFETIME - slept);
    }
    exit(0);
}

// --- auxiliares de salida para la captura (Fase 2.1D.3A) ---
//
// El auxiliar es el propio binario de pruebas relanzado con `--ignored`, así
// que libtest también escribe su informe en stdout del hijo: las líneas de
// marca se identifican por prefijo fijo (`OUT######`/`ERR######`) y los
// analizadores de las pruebas descartan ese ruido por prefijo. Es una
// limitación conocida: la capa de logs real recibirá el informe como cualquier
// otra línea del proceso.

/// Nº máximo de líneas por canal que el auxiliar aceptará escribir (tope
/// duro contra líneas de órdenes malformadas).
const ECHO_LINE_CAP: usize = 300_000;

/// Escribe `n` líneas `OUT######` en stdout. Si el lector desaparece, se rinde
/// sin pánico (el proceso terminará igualmente con código fijo).
fn write_out_lines(n: usize) {
    use std::io::Write;
    let mut w = std::io::BufWriter::with_capacity(1 << 15, std::io::stdout());
    for i in 1..=n {
        if w.write_all(format!("OUT{i:06}\n").as_bytes()).is_err() {
            return;
        }
    }
    let _ = w.flush();
}

/// Escribe `n` líneas `ERR######` en stderr. Mismas garantías que
/// [`write_out_lines`].
fn write_err_lines(n: usize) {
    use std::io::Write;
    let mut w = std::io::BufWriter::with_capacity(1 << 15, std::io::stderr());
    for i in 1..=n {
        if w.write_all(format!("ERR{i:06}\n").as_bytes()).is_err() {
            return;
        }
    }
    let _ = w.flush();
}

/// `zecho canal n`: escribe `n` líneas (tope [`ECHO_LINE_CAP`]) en el canal
/// indicado: `out`, `err` o `both`. Secuencial y sin dormir.
fn helper_echo(extra: &[String]) {
    let target = extra.first().map(String::as_str).unwrap_or("both");
    let n = extra
        .get(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(4)
        .min(ECHO_LINE_CAP);
    match target {
        "out" => write_out_lines(n),
        "err" => write_err_lines(n),
        "both" => {
            write_out_lines(n);
            write_err_lines(n);
        }
        other => panic!("modo zecho desconocido: {other}"),
    }
    exit(0);
}

/// `zbulk n`: dos hilos escritores simultáneos, uno por canal, `n` líneas de
/// 10 bytes cada una (con n = 30 000 son ~300 KB por canal, muy por encima
/// del búfer del conducto anónimo). Si un solo lector atendiera ambos cauces
/// de forma secuencial, el auxiliar se bloquearía hasta el tope de la prueba;
/// por eso fuerza lecturas concurrentes. Tope duro de n: 100 000.
fn helper_bulk(extra: &[String]) {
    let n = extra
        .first()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10)
        .min(100_000);
    let t_out = std::thread::spawn(move || write_out_lines(n));
    let t_err = std::thread::spawn(move || write_err_lines(n));
    // El auxilio jamás se queda vivo por un hilo colgado: los joins solo
    // pueden durar hasta que los lectores drenen (o hasta que el job mate al
    // auxiliar desde el lado del padre).
    t_out.join().ok();
    t_err.join().ok();
    exit(0);
}

/// `zwriterate <fichero> <total_bytes> <total_ms>`: escribe `total_bytes`
/// en `fichero` en bloques de 1 MiB con la pausa repartida entre bloques
/// (ritmo conocido ≈ `total_bytes / total_ms`). Simula una descarga que
/// escribe sostenidamente (CORRECCIÓN 3 T1.7B): los contadores de E/S del
/// job deben reflejarlo. Topes duros: 64 MiB y 20 s (la prueba jamás se
/// queda colgada). Al terminar sale con `exit(0)` explícito (mismo criterio
/// que `zslow`: nunca el informe de libtest con un conducto roto).
fn helper_write_rate(extra: &[String]) {
    use std::io::Write;
    let file = extra
        .first()
        .expect("zwriterate necesita un fichero destino (argv)");
    let total: u64 = extra
        .get(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8 << 20)
        .min(64 << 20);
    let span_ms: u64 = extra
        .get(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(2_000)
        .clamp(200, 20_000);
    let block = 1usize << 20;
    let blocks = total.div_ceil(block as u64) as usize;
    let pause = Duration::from_millis((span_ms / blocks.max(1) as u64).max(1));
    let payload = vec![0xA5u8; block];
    let mut f = std::fs::File::create(file).expect("zwriterate no pudo crear el fichero");
    for _ in 0..blocks {
        if f.write_all(&payload).is_err() {
            break;
        }
        std::thread::sleep(pause);
    }
    let _ = f.flush();
    exit(0);
}

/// `zfrag`: escribe una línea de stdout en tres trozos (flush + pausa entre
/// ellos) y una de stderr en dos; termina con una última línea de stdout
/// **sin** `\n` que solo puede salir al confirmarse EOF. Todo el modo dura
/// menos de un segundo (pausas de 40 ms).
fn helper_frag() {
    use std::io::Write;
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    // stdout: una línea física en tres escrituras.
    let _ = out.write_all(b"OUTFRAG_A");
    let _ = out.flush();
    std::thread::sleep(Duration::from_millis(40));
    let _ = out.write_all(b"__DONE");
    let _ = out.flush();
    std::thread::sleep(Duration::from_millis(40));
    let _ = out.write_all(b"\n");
    let _ = out.flush();
    // stderr: una línea física en dos escrituras.
    let _ = err.write_all(b"ERRFRAG_");
    let _ = err.flush();
    std::thread::sleep(Duration::from_millis(40));
    let _ = err.write_all(b"X\n");
    let _ = err.flush();
    // Última línea sin salto final: solo el cierre (EOF) la publica.
    let _ = out.write_all(b"OUTTAILNONEWLINE");
    let _ = out.flush();
    exit(0);
}

/// `zsecret`: una línea con secreto reconocible en cada canal (stdout con
/// clave `sk-…`, stderr con par `password: …`). El auxiliar nunca sabe si el
/// lector redactará: solo escribe las líneas tal cual.
fn helper_secret() {
    use std::io::Write;
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    let _ = out.write_all(b"OUTapi_key=sk-abcdefghijklmnopqrstuvwxyz0123 end\n");
    let _ = out.flush();
    let _ = err.write_all(b"ERR password: MyVerySecretValue1234 end\n");
    let _ = err.flush();
    exit(0);
}

/// `zslow n`: una línea `OUT######` cada 10 ms, `n` veces (tope duro 3000 =
/// 30 s). Mantiene al auxiliar vivo emitiendo de forma sostenida.
///
/// Al romperse el conducto se sale con `exit(0)` **explícito**, no con
/// `return`: al volver a `helper_entry`, libtest intentaría escribir su
/// informe final en un stdout cuyo conducto acaba de cerrarse el lector, y ese
/// escrito roto pánico en el auxiliar (saldría con 101). Así el auxiliar solo
/// puede terminar con los códigos que las pruebas admiten (0 por conducto
/// roto/normal, o el de terminación forzada si lo matan antes).
fn helper_slow(extra: &[String]) {
    use std::io::Write;
    let n = extra
        .first()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100)
        .min(3000);
    let mut w = std::io::stdout();
    for i in 1..=n {
        if w.write_all(format!("OUT{i:06}\n").as_bytes()).is_err() || w.flush().is_err() {
            exit(0);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    exit(0);
}

/// `zslowerr n`: como `zslow` pero el tráfico es SOLO de stderr: el plazo de
/// inactividad de la capa de tareas debe contar CUALQUIER salida de
/// cualquier canal (CORRECCIÓN 2 T1.7B).
fn helper_slow_err(extra: &[String]) {
    use std::io::Write;
    let n = extra
        .first()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100)
        .min(3000);
    let mut w = std::io::stderr();
    for i in 1..=n {
        if w.write_all(format!("ERR{i:06}\n").as_bytes()).is_err() || w.flush().is_err() {
            exit(0);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    exit(0);
}

/// `zchatter n`: estrés de los DOS conductos a la vez (ver [`MODE_CHATTER`]).
/// stdout: líneas jsonl de progreso con `done_bytes` SIEMPRE creciente (la
/// forma real del instalador en modo jsonl), ciclando etiquetas de fases
/// distintas (`modelo`, `Verifying modelo`, `dflash2.safetensors`,
/// `tokenizer.json`). stderr: texto humano (lo que el setup escribe ahí en
/// modo jsonl). Los dos hilos escritores van en paralelo, como en el setup
/// real (el hilo principal emite el jsonl mientras los de descarga escriben
/// líneas humanas). Con n grande, cada canal supera con holgura el búfer del
/// conducto anónimo: un drenaje que se atrofe bloquea a este auxiliar.
fn helper_chatter(extra: &[String]) {
    use std::io::Write;
    let n = extra
        .first()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1000)
        .min(100_000);
    let labels = [
        "modelo",
        "Verifying modelo",
        "dflash2.safetensors",
        "tokenizer.json",
    ];
    let t_out = std::thread::spawn(move || {
        let mut w = std::io::BufWriter::with_capacity(1 << 15, std::io::stdout());
        for i in 1..=n {
            let label = labels[(i / 500) % labels.len()];
            let line = format!(
                "{{\"schema_version\":1,\"event\":\"progress\",\"label\":\"{label}\",\"done_bytes\":{},\"total_bytes\":{}}}\n",
                i * 1000,
                n * 1000 + 1000
            );
            if w.write_all(line.as_bytes()).is_err() {
                break;
            }
            if i % 64 == 0 {
                let _ = w.flush();
            }
        }
        let _ = w.flush();
    });
    let t_err = std::thread::spawn(move || {
        let mut w = std::io::BufWriter::with_capacity(1 << 15, std::io::stderr());
        for i in 1..=n {
            let line = format!("=== texto humano {i}: la descarga va en camino ===\n");
            if w.write_all(line.as_bytes()).is_err() {
                break;
            }
            if i % 64 == 0 {
                let _ = w.flush();
            }
        }
        let _ = w.flush();
    });
    // Los joins solo pueden durar hasta que el lector drene (o hasta que el
    // job mate al auxiliar desde el lado del padre): jamás se queda vivo por
    // un hilo colgado.
    t_out.join().ok();
    t_err.join().ok();
    exit(0);
}

/// Líneas de error tal y como las emitiría un motor (inglés, frases que las
/// reglas del diagnóstico reconocen). El auxiliar no sabe ni le importa si
/// alguien las analizará: solo las escribe.
const DIAG_PORT: &[u8] = b"OUTerror: could not bind to 0.0.0.0:8080: Address already in use\n";
const DIAG_CUDA: &[u8] = b"ERRggml_backend_cuda: CUDA initialization failed (error code 3)\n";

/// `zdiag caso`: salida orientada al motor de diagnóstico (Fase 2.1D.3D.3).
/// - `basic`: dos líneas de puerto idénticas (deduplicación) + una de CUDA.
/// - `trunc`: línea de puerto con 18 000 bytes de relleno detrás: el patrón
///   cabe pero el registro se trunca por el límite por registro (16 KiB).
/// - `flood`: la línea de puerto primero y 5 000 de relleno después: el
///   buffer (2 000 registros) descarta la evidencia.
/// - `secret`: línea de puerto (con un secreto pegado, para que la evidencia
///   del hallazgo llegue ya redactada al motor) más dos líneas sueltas con
///   secretos reconocibles.
/// - `live`: lo mismo que `basic` y se queda vivo: el llamante puede
///   detenerlo en marcha y diagnosticar después.
///
/// Se flushea cada grupo antes del siguiente para que el orden de llegada al
/// buffer sea el orden escrito (el auxiliar escribe a un conducto: stdout va
/// a bloque hasta el flush).
fn helper_diag(extra: &[String]) {
    use std::io::Write;
    let case = extra.first().map(String::as_str).unwrap_or("basic");
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    match case {
        "basic" => {
            let _ = out.write_all(DIAG_PORT);
            let _ = out.write_all(DIAG_PORT);
            let _ = out.flush();
            let _ = err.write_all(DIAG_CUDA);
        }
        "trunc" => {
            // Una sola línea física: patrón en la cabecera y relleno detrás,
            // para que el truncado (16 KiB por registro) afecte al registro
            // que confirma el patrón, no a otro inocuo.
            let _ = out.write_all(b"OUTerror: could not bind: Address already in use ");
            let _ = out.write_all(&[b'y'; 18_000]);
            let _ = out.write_all(b"\n");
        }
        "flood" => {
            let _ = out.write_all(DIAG_PORT);
            let _ = out.flush();
            write_out_lines(5_000);
        }
        "secret" => {
            // El secreto va pegado a la línea del patrón: si algo llegara sin
            // redactar hasta el motor, aparecería en la evidencia del hallazgo.
            let _ = out.write_all(
                b"OUTerror: could not bind: Address already in use api_key=sk-abcdefghijklmnopqrstuvwxyz0123\n",
            );
            let _ = out.write_all(b"OUTapi_key=sk-abcdefghijklmnopqrstuvwxyz0123 end\n");
            let _ = out.flush();
            let _ = err.write_all(b"ERR password: MyVerySecretValue1234 end\n");
        }
        "live" => {
            let _ = out.write_all(DIAG_PORT);
            let _ = out.write_all(DIAG_PORT);
            let _ = out.flush();
            let _ = err.write_all(DIAG_CUDA);
            let _ = err.flush();
            // Una línea final y vivo: el supervisor puede detenerlo en marcha.
            let _ = writeln!(out, "OUTREADY");
            let _ = out.flush();
            std::thread::sleep(Duration::from_secs(30));
        }
        other => panic!("modo zdiag desconocido: {other}"),
    }
    let _ = out.flush();
    let _ = err.flush();
    exit(0);
}

// --- las 13 pruebas exigidas ---

/// 1. Creación de un proceso propio (y consulta de estado, prueba 2).
#[test]
fn spawn_own_process_and_query_state() {
    let proc = must_spawn_helper(MODE_SLEEP, &["3"]);
    // PID propio real, no nulo.
    assert_ne!(proc.process_id(), 0);
    // Estado: vivo mientras duerme.
    assert!(proc.is_running().expect("estado del proceso"));
    // Termina solo (el tope del propio auxiliar es de 3 s).
    assert!(
        proc.wait(Duration::from_secs(30))
            .expect("espera")
            .is_some(),
        "el auxiliar debió terminar por sí solo"
    );
    // Estado: muerto tras terminar.
    assert!(!proc.is_running().expect("estado tras terminar"));
    assert_eq!(wait_exit(&proc, Duration::from_secs(5)), 0);
}

/// 3. Obtención del código de salida (voluntario, cero y distinto de cero).
#[test]
fn own_exit_code() {
    let proc = must_spawn_helper(MODE_EXIT, &["7"]);
    assert_eq!(wait_exit(&proc, WAIT_LIMIT), EXIT_RUN_OK);
    let proc = must_spawn_helper(MODE_EXIT, &["0"]);
    assert_eq!(wait_exit(&proc, WAIT_LIMIT), 0);
}

/// 4. Terminación de un proceso propio.
#[test]
fn terminate_own_process() {
    let proc = must_spawn_helper(MODE_SLEEP, &["30"]);
    assert!(proc.is_running().expect("estado"));
    proc.terminate().expect("terminar un proceso propio");
    assert!(!proc.is_running().expect("estado tras terminar"));
    assert_eq!(
        wait_exit(&proc, Duration::from_secs(10)),
        TERMINATE_EXIT_CODE,
        "el código debe ser el que imprimimos al terminar"
    );
}

/// 5. Terminación de descendientes mediante Job Object.
#[test]
fn job_kills_inherited_descendants() {
    let _guard = tree_guard();
    let dir = TestDir::new("desc");
    let outfile = dir.path().join("hijo.pid");
    let parent = must_spawn_helper(MODE_HEARTBEAT, &[outfile.to_str().unwrap()]);
    let parent_pid = parent.process_id();
    let child_pid = wait_child_pid(&outfile, Duration::from_secs(20));
    assert!(probe_alive(parent_pid), "el padre debería estar vivo");
    assert!(probe_alive(child_pid), "el hijo debería estar vivo");
    // Soltar el objeto propietario cierra el job: KillOnJobClose debe matar
    // al padre Y al hijo heredado, sin tocar ningún otro PID.
    drop(parent);
    assert!(
        wait_pid_gone(parent_pid, Duration::from_secs(15)),
        "el padre no murió al cerrarse el Job Object"
    );
    assert!(
        wait_pid_gone(child_pid, Duration::from_secs(15)),
        "el descendiente sobrevivió al cierre del Job Object"
    );
}

/// 6. Ejecutable inexistente (y ruta relativa rechazada).
#[test]
fn missing_executable_is_rejected() {
    let dir = TestDir::new("missing");
    let err = spawn(SpawnOptions::new(dir.path().join("no-existe-21d.exe")))
        .expect_err("un ejecutable inexistente debe fallar");
    assert_eq!(err.code(), "executableNotFound");
    assert_eq!(err, ProcessError::ExecutableNotFound);
    // Ruta relativa: rechazada antes de tocar la API (sin buscar en PATH).
    let err = spawn(SpawnOptions::new("basalt.exe")).expect_err("la ruta relativa debe fallar");
    assert_eq!(
        err,
        ProcessError::InvalidExePath(PathBuf::from("basalt.exe")),
        "solo se aceptan rutas absolutas"
    );
}

/// 7. Fallo de creación o asignación: limpieza con fallos inyectados.
#[test]
fn injected_failures_clean_up() {
    let _guard = tree_guard();

    // a) Fallo al crear el job: aún no se creó nada, no hay nada que limpiar.
    set_fail_point(FailPoint::JobCreate);
    let err = spawn_helper(MODE_SLEEP, &["1"]).expect_err("fallo inyectado en el job");
    assert_eq!(err, ProcessError::Injected("CreateJobObjectW"));

    // b) Fallo al configurar el job: el job creado se cierra solo (RAII).
    set_fail_point(FailPoint::JobSet);
    let err = spawn_helper(MODE_SLEEP, &["1"]).expect_err("fallo inyectado en la información");
    assert_eq!(err, ProcessError::Injected("SetInformationJobObject"));

    // c) Fallo al asignar: el candidato (creado suspendido) se terminará y
    // sus handles se cerrarán en la propia llamada a spawn.
    set_fail_point(FailPoint::JobAssign);
    let err = spawn_helper(MODE_SLEEP, &["1"]).expect_err("fallo inyectado en la asignación");
    assert_eq!(
        err,
        ProcessError::Injected("AssignProcessToJobObject"),
        "el candidato recién creado debe limpiarse dentro de spawn"
    );

    // d) Fallo al reanudar: candidato ya contenido pero suspendido; también
    // se termina antes de devolver el error.
    set_fail_point(FailPoint::JobResume);
    let err = spawn_helper(MODE_SLEEP, &["1"]).expect_err("fallo inyectado en la reanudación");
    assert_eq!(err, ProcessError::Injected("ResumeThread"));

    // Tras todos los fallos, un lanzamiento sano posterior funciona: no quedó
    // ningún recurso nuestro impidiendo el progreso.
    let proc = must_spawn_helper(MODE_SLEEP, &["1"]);
    assert!(
        proc.wait(Duration::from_secs(30))
            .expect("espera")
            .is_some()
    );
}

/// 8. Rutas con espacios y Unicode (copia del auxiliar con nombre exótico).
#[test]
fn paths_with_spaces_and_unicode() {
    let dir = TestDir::new("unicode");
    let exe = dir
        .path()
        .join("el auxiliar con espacios — ñáü€ 中文 🦊.exe");
    std::fs::copy(std::env::current_exe().expect("current_exe"), &exe)
        .expect("no se pudo copiar el auxiliar con ruta Unicode");
    let mut options = SpawnOptions::new(&exe);
    options.args = vec![
        "--ignored".into(),
        "--exact".into(),
        HELPER.into(),
        MODE_EXIT.into(),
        "7".into(),
    ];
    options.hide_window = true;
    let proc = spawn(options).expect("el auxiliar con ruta Unicode debería lanzarse");
    assert_eq!(wait_exit(&proc, WAIT_LIMIT), EXIT_RUN_OK);
}

/// 9. Argumentos con comillas y contrabarras: viaje de ida y vuelta exacto.
#[test]
fn args_with_quotes_and_backslashes_round_trip() {
    let dir = TestDir::new("args");
    let args: Vec<String> = vec![
        "simple".into(),
        "con espacio".into(),
        "comilla\"interna".into(),
        "\\comienzo".into(),
        "final\\con\\contrabarras\\".into(),
        "\"entre comillas\"".into(),
        "mezcla\" de \"todo\" \\".into(),
        "".into(),
    ];
    let input = dir.path().join("args.json");
    let output = dir.path().join("marca.txt");
    std::fs::write(&input, serde_json::to_vec(&args).expect("serializar args"))
        .expect("escribir args");
    let mut options = SpawnOptions::new(helper_exe());
    options.args = vec![
        "--ignored".into(),
        "--exact".into(),
        HELPER.into(),
        MODE_ARGS.into(),
        input.to_str().unwrap().into(),
        output.to_str().unwrap().into(),
    ];
    // Los argumentos hostiles viajan DE VERDAD por la línea de órdenes: el
    // auxiliar los compara con el JSON (ida y vuelta exacta).
    options.args.extend(args.into_iter());
    options.hide_window = true;
    let proc = spawn(options).expect("el auxiliar de argumentos debería lanzarse");
    assert_eq!(wait_exit(&proc, WAIT_LIMIT), 0);
    assert_eq!(
        std::fs::read_to_string(&output)
            .unwrap_or_default()
            .as_str(),
        "ok",
        "el auxiliar no recibió la lista exacta de argumentos (ver su salida)"
    );
}

/// 10. Rechazo de caracteres NUL interiores (y textos no Unicode).
#[test]
fn interior_nul_is_rejected() {
    // NUL en la ruta del ejecutable.
    let mut options = SpawnOptions::new(PathBuf::from("C:\\directorio\\con\0nul.exe"));
    options.hide_window = true;
    let err = spawn(options).expect_err("una ruta con NUL debe rechazarse");
    assert_eq!(err.code(), "invalidUnicode");
    // NUL en un argumento.
    let mut options = SpawnOptions::new(helper_exe());
    options.args = vec!["arg con \0 nul".into()];
    options.hide_window = true;
    let err = spawn(options).expect_err("un argumento con NUL debe rechazarse");
    assert_eq!(err, ProcessError::InvalidUnicode);
    // NUL en el directorio de trabajo.
    let mut options = SpawnOptions::new(helper_exe());
    options.working_dir = Some(PathBuf::from("C:\\trabajo\0"));
    options.hide_window = true;
    let err = spawn(options).expect_err("un directorio con NUL debe rechazarse");
    assert_eq!(err.code(), "invalidWorkingDir");
}

/// 11. Liberación de handles: muchos lanzamientos no acumulan handles.
///
/// El delta medido del proceso de pruebas debe ser pequeño; con una fuga real
/// de los tres handles (job, proceso, hilo) por ciclo, se acumularían ~1000
/// handles y la aserción saltaría.
#[test]
fn handles_are_released() {
    let _guard = tree_guard();
    // Calentamiento: el primer lanzamiento abre librerías/estado por demanda.
    let proc = must_spawn_helper(MODE_EXIT, &["0"]);
    assert_eq!(wait_exit(&proc, WAIT_LIMIT), 0);
    let before = current_process_handle_count();
    for _ in 0..300 {
        let proc = must_spawn_helper(MODE_EXIT, &["5"]);
        assert_eq!(wait_exit(&proc, WAIT_LIMIT), 5);
    }
    let after = current_process_handle_count();
    assert!(
        after.abs_diff(before) < 32,
        "fuga de handles: {before} -> {after} tras 300 lanzamientos"
    );
}

/// 12. Limpieza al abandonar el objeto propietario: cerrar el job mata al
/// proceso y a su árbol sin que nosotros terminemos nada explícitamente.
#[test]
fn dropping_owner_kills_whole_tree() {
    let _guard = tree_guard();
    let dir = TestDir::new("drop");
    let outfile = dir.path().join("hijo.pid");
    let parent = must_spawn_helper(MODE_HEARTBEAT, &[outfile.to_str().unwrap()]);
    let parent_pid = parent.process_id();
    let child_pid = wait_child_pid(&outfile, Duration::from_secs(20));
    drop(parent); // sin terminate: solo soltar el objeto propietario
    assert!(
        wait_pid_gone(parent_pid, Duration::from_secs(15)),
        "el proceso no murió al abandonarse el objeto propietario"
    );
    assert!(
        wait_pid_gone(child_pid, Duration::from_secs(15)),
        "el árbol del proceso sobrevivió al abandono"
    );
}

/// 13. Conservación de un proceso auxiliar externo no gestionado: lo que no
/// creamos nosotros sigue vivo intacto.
#[test]
fn external_unmanaged_process_is_untouched() {
    let _guard = tree_guard();
    let dir = TestDir::new("ext");
    let outfile = dir.path().join("hijo.pid");
    // Auxiliar externo NO gestionado: lanzado con std::process::Command, fuera
    // de cualquier job nuestro. Solo duerme y terminará por sí solo; nosotros
    // nunca lo terminamos (su limpieza es su propio tope interno).
    let mut external = std::process::Command::new(helper_exe())
        .args(["--ignored", "--exact", HELPER, MODE_SLEEP, "12"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("no se pudo lanzar el auxiliar externo");
    let external_pid = external.id();
    // Proceso propio bajo job, conviviendo con el externo.
    let owned = must_spawn_helper(MODE_HEARTBEAT, &[outfile.to_str().unwrap()]);
    let child_pid = wait_child_pid(&outfile, Duration::from_secs(20));
    assert!(probe_alive(external_pid), "el externo debió arrancar");
    // Al morir nuestro árbol, el externo tiene que quedar intacto.
    drop(owned);
    assert!(
        wait_pid_gone(child_pid, Duration::from_secs(15)),
        "el descendiente gestionado debió morir con su job"
    );
    assert!(
        probe_alive(external_pid),
        "hemos terminado un proceso externo que no nos pertenece"
    );
    // Espera acotada a que termine solo (su tope interno es de 12 s) y se
    // recolecta: la prueba no deja procesos vivos tras de sí.
    let start = Instant::now();
    let status = loop {
        if let Ok(Some(status)) = external.try_wait() {
            break status;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "el externo no terminó por sí solo (¿lo matamos nosotros?)"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(status.success(), "el externo debería terminar con código 0");
}

// ------------------------------------------------------------------
// Captura nativa de stdout/stderr (spawn_captured) — Fase 2.1D.3A
// ------------------------------------------------------------------

/// Lanza el helper externo con captura de stdout y stderr.
fn must_spawn_captured_helper(mode: &str, extra: &[&str]) -> SpawnedProcess {
    let spawned =
        spawn_captured(helper_options(mode, extra)).expect("spawn_captured debería tener éxito");
    assert!(
        !spawned.pipes.stdout.is_eof().expect("is_eof de stdout"),
        "stdout recién lanzado no debería estar en EOF"
    );
    assert!(
        !spawned.pipes.stderr.is_eof().expect("is_eof de stderr"),
        "stderr recién lanzado no debería estar en EOF"
    );
    spawned
}

/// Lee de forma no bloqueante hasta EOF, con límite externo de tiempo.
fn drain_until_eof(mut pipe: PipeReadHandle, timeout: Duration) -> Vec<u8> {
    let inicio = Instant::now();
    let mut data = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        match pipe.read_available(&mut buf) {
            Ok(0) => {
                if pipe.is_eof().expect("is_eof durante el drenado") {
                    assert!(
                        inicio.elapsed() < timeout,
                        "el pipe no alcanzó EOF antes del límite de tiempo"
                    );
                    return data;
                }
            }
            Ok(n) => data.extend_from_slice(&buf[..n]),
            Err(err) => panic!("read_available no debería fallar: {err:?}"),
        }
        if Instant::now().elapsed() >= timeout {
            panic!("se superó el límite de tiempo sin EOF");
        }
    }
}

/// Drena ambos conductos hasta EOF (helper en modo eco: siempre termina). Tras
/// el drenado, la posesión de cada conducto queda en el estado vacío de
/// `Default`: ya no puede volver a leerse.
fn drain_both(spawned: &mut SpawnedProcess) -> (Vec<u8>, Vec<u8>) {
    let stdout = drain_until_eof(std::mem::take(&mut spawned.pipes.stdout), WAIT_LIMIT);
    let stderr = drain_until_eof(std::mem::take(&mut spawned.pipes.stderr), WAIT_LIMIT);
    (stdout, stderr)
}

/// Lee un conducto hasta EOF y, mientras tanto, comprueba que el otro nunca
/// recibe una sola **línea de marca** (su prefijo seguido de dígitos). Devuelve
/// los datos del primero; deja los dos conductos en posesión vacía (`Default`)
/// tras acreditar el EOF de ambos.
///
/// Nota: el auxiliar es el propio binario de pruebas relanzado, y libtest
/// escribe su informe en el stdout del hijo; por eso el canal que no se usa
/// puede contener ruido del informe, pero nunca marcas del otro canal.
fn drain_one_check_other(
    principal: &mut PipeReadHandle,
    secundario: &mut PipeReadHandle,
    aguja_secundaria: &[u8],
) -> Vec<u8> {
    let inicio = Instant::now();
    let mut buf = [0u8; 16 * 1024];
    let mut dato = Vec::new();
    loop {
        match principal.read_available(&mut buf) {
            Ok(0) => {
                if principal.is_eof().expect("is_eof durante el drenado") {
                    break;
                }
            }
            Ok(n) => dato.extend_from_slice(&buf[..n]),
            Err(err) => panic!("read_available no debería fallar: {err:?}"),
        }
        // El canal secundario no debe recibir marcas del otro canal (sí puede
        // contener el informe de libtest del auxiliar: no son marcas).
        match secundario.read_available(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                assert!(
                    !contains_marker_line(&buf[..n], aguja_secundaria),
                    "el canal secundario recibió marcas {aguja_secundaria:?}: {:?}",
                    String::from_utf8_lossy(&buf[..n])
                );
            }
            Err(err) => panic!("read_available en el canal secundario: {err:?}"),
        }
        assert!(
            inicio.elapsed() < WAIT_LIMIT,
            "el conducto principal no alcanzó EOF antes del límite"
        );
    }
    // EOF acreditado en el principal. El kernel baja los handles de escritura
    // del auxiliar en orden indefinido durante la salida del proceso, así que
    // el EOF del secundario puede ser observable unos instantes después que el
    // del principal (carrera real, no un fallo de detección). Se espera la
    // condición real — EOF del secundario — con límite externo, drenando a la
    // vez cualquier resto tamponado (que tampoco puede contener marcas: con
    // datos pendientes, `is_eof` devuelve `Ok(false)` hasta que se leen).
    loop {
        match secundario.read_available(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                assert!(
                    !contains_marker_line(&buf[..n], aguja_secundaria),
                    "el canal secundario recibió marcas {aguja_secundaria:?} tras el EOF del principal: {:?}",
                    String::from_utf8_lossy(&buf[..n])
                );
            }
            Err(err) => panic!("read_available en el canal secundario: {err:?}"),
        }
        if secundario.is_eof().expect("is_eof del canal secundario") {
            break;
        }
        assert!(
            inicio.elapsed() < WAIT_LIMIT,
            "el canal secundario no alcanzó EOF tras el del principal (límite superado)"
        );
    }
    let _ = std::mem::take(principal);
    let _ = std::mem::take(secundario);
    dato
}

/// Lee de forma bloqueante (hilo lector dedicado) hasta EOF.
fn read_until_eof_blocking(pipe: PipeReadHandle) -> Vec<u8> {
    let mut data = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        match pipe.read_blocking(&mut buf) {
            Ok(Some(n)) => data.extend_from_slice(&buf[..n]),
            Ok(None) => return data,
            Err(err) => panic!("read_blocking no debería fallar: {err:?}"),
        }
    }
}

/// Extrae la secuencia de números de las líneas de marca `PREFIX######` y
/// valida que sean exactamente 1..=count sin duplicados.
fn marker_sequence(data: &[u8], prefix: &str, count: usize) -> Vec<u64> {
    let valores: Vec<u64> = String::from_utf8_lossy(data)
        .lines()
        .filter_map(|linea| linea.strip_prefix(prefix))
        .map(|rest| {
            rest.parse::<u64>()
                .unwrap_or_else(|_| panic!("línea de marca malformada: {rest:?}"))
        })
        .collect();
    assert_eq!(
        valores.len(),
        count,
        "faltan o se duplican mensajes de {prefix} ({})",
        valores.len()
    );
    assert_eq!(
        valores,
        (1..=count as u64).collect::<Vec<_>>(),
        "las marcas de {prefix} no conservan el orden ni la integridad"
    );
    valores
}

/// Búsqueda simple de una subsecuencia de bytes.
fn contains_bytes(data: &[u8], aguja: &[u8]) -> bool {
    data.windows(aguja.len()).any(|ventana| ventana == aguja)
}

/// Comprueba si algún inicio de línea del buffer es una marca: el prefijo
/// seguido únicamente de dígitos (el informe de libtest no lo es).
fn contains_marker_line(data: &[u8], aguja: &[u8]) -> bool {
    String::from_utf8_lossy(data).lines().any(|linea| {
        linea
            .strip_prefix(std::str::from_utf8(aguja).unwrap_or_default())
            .is_some_and(|resto| !resto.is_empty() && resto.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// stdout capturado llega íntegro y en orden; stderr permanece vacío.
#[test]
fn captures_stdout_channel() {
    let _guard = tree_guard();
    const N: usize = 6;
    let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["out", &N.to_string()]);
    let stdout =
        drain_one_check_other(&mut spawned.pipes.stdout, &mut spawned.pipes.stderr, b"ERR");
    marker_sequence(&stdout, "OUT", N);
    assert!(
        !contains_bytes(&stdout, b"ERR"),
        "stdout no debe contener datos de stderr"
    );
    spawned
        .process
        .wait(WAIT_LIMIT)
        .expect("wait del proceso capturado");
}

/// stderr capturado llega íntegro y en orden; stdout permanece vacío.
#[test]
fn captures_stderr_channel() {
    let _guard = tree_guard();
    const N: usize = 6;
    let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["err", &N.to_string()]);
    let stderr =
        drain_one_check_other(&mut spawned.pipes.stderr, &mut spawned.pipes.stdout, b"OUT");
    marker_sequence(&stderr, "ERR", N);
    assert!(
        !contains_bytes(&stderr, b"OUT"),
        "stderr no debe contener datos de stdout"
    );
    spawned
        .process
        .wait(WAIT_LIMIT)
        .expect("wait del proceso capturado");
}

/// Ambos canales funcionan de forma simultánea e independiente, sin
/// perder ni duplicar mensajes ni contaminarse entre sí.
#[test]
fn capture_channels_are_independent() {
    let _guard = tree_guard();
    const N: usize = 8;
    let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["both", &N.to_string()]);
    let (stdout, stderr) = drain_both(&mut spawned);
    marker_sequence(&stdout, "OUT", N);
    marker_sequence(&stderr, "ERR", N);
    assert!(
        !contains_bytes(&stdout, b"ERR"),
        "stdout contaminado con datos de stderr"
    );
    assert!(
        !contains_bytes(&stderr, b"OUT"),
        "stderr contaminado con datos de stdout"
    );
    spawned
        .process
        .wait(WAIT_LIMIT)
        .expect("wait del proceso capturado");
}

/// Caudal grande simultáneo en ambos canales con lectores bloqueantes
/// en hilos separados: se reciben todos los mensajes, sin pérdida.
#[test]
fn capture_bulk_output_concurrent_readers() {
    let _guard = tree_guard();
    const N: usize = 30_000;
    let mut spawned = must_spawn_captured_helper(MODE_BULK, &[&N.to_string()]);
    let stdout = std::mem::take(&mut spawned.pipes.stdout);
    let stderr = std::mem::take(&mut spawned.pipes.stderr);
    let hilo_stdout = std::thread::spawn(move || read_until_eof_blocking(stdout));
    let hilo_stderr = std::thread::spawn(move || read_until_eof_blocking(stderr));
    // Límite externo: si los lectores se colgaran, se termina al helper
    // para liberarlos (nunca se espera indefinidamente).
    let inicio = Instant::now();
    while spawned.process.is_running().expect("is_running") {
        if inicio.elapsed() >= WAIT_LIMIT {
            let _ = spawned.process.terminate();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = spawned.process.wait(Duration::from_secs(5));
    let resultado_stdout = hilo_stdout.join();
    let resultado_stderr = hilo_stderr.join();
    assert!(
        resultado_stdout.is_ok(),
        "el lector de stdout no terminó antes del límite"
    );
    assert!(
        resultado_stderr.is_ok(),
        "el lector de stderr no terminó antes del límite"
    );
    let stdout = resultado_stdout.unwrap();
    let stderr = resultado_stderr.unwrap();
    marker_sequence(&stdout, "OUT", N);
    marker_sequence(&stderr, "ERR", N);
    assert!(
        !contains_bytes(&stdout, b"ERR"),
        "stdout contaminado con datos de stderr"
    );
    assert!(
        !contains_bytes(&stderr, b"OUT"),
        "stderr contaminado con datos de stdout"
    );
}

/// 150 lanzamientos con captura consecutivos sin crecimiento de handles
/// ni procesos huérfanos.
#[test]
fn capture_releases_handles() {
    let _guard = tree_guard();
    // Ronda de calentamiento fuera de la medición.
    let mut pre = must_spawn_captured_helper(MODE_ECHO, &["both", "1"]);
    let _ = drain_both(&mut pre);
    pre.process
        .wait(WAIT_LIMIT)
        .expect("wait del precalentamiento");
    let baseline = current_process_handle_count();
    for i in 0..150 {
        let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["both", "1"]);
        let _ = drain_both(&mut spawned);
        spawned
            .process
            .wait(WAIT_LIMIT)
            .unwrap_or_else(|_| panic!("captura {i} no terminó limpiamente"));
    }
    let delta = current_process_handle_count().saturating_sub(baseline);
    assert!(
        delta < 32,
        "fuga de handles: {delta} handles adicionales tras 150 capturas (baseline {baseline})"
    );
}

/// Fallo al montar los conductos: ninguna creación parcial queda abierta
/// y el siguiente lanzamiento sano funciona.
#[test]
fn capture_cleanup_on_pipe_setup_failure() {
    let _guard = tree_guard();
    let baseline = current_process_handle_count();

    // a) Fallo en la primera CreatePipe: no hay nada creado que limpiar.
    set_fail_point(FailPoint::PipeCreate);
    let err = spawn_captured(helper_options(MODE_ECHO, &["both", "1"]))
        .err()
        .expect("fallo inyectado en la creación de conductos");
    assert_eq!(
        err.code(),
        "pipeSetup",
        "fallo de montaje sin causa Win32 atribuible"
    );

    // b) Fallo en la segunda CreatePipe: el primer par (lectura +
    // escritura de stdout) debe cerrarse dentro de la llamada.
    set_fail_point(FailPoint::PipeCreateSecond);
    let err = spawn_captured(helper_options(MODE_ECHO, &["both", "1"]))
        .err()
        .expect("fallo inyectado en el segundo conducto");
    assert!(
        matches!(
            err,
            ProcessError::Native {
                api: "CreatePipe",
                ..
            }
        ),
        "el fallo de CreatePipe debe conservarse como error nativo: {err:?}"
    );

    let delta = current_process_handle_count().saturating_sub(baseline);
    assert!(
        delta < 8,
        "fuga de handles tras fallos de montaje: {delta} (baseline {baseline})"
    );

    // c) Un lanzamiento sano posterior funciona: no quedó nada nostro
    // impidiendo el progreso.
    let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["both", "1"]);
    let (stdout, stderr) = drain_both(&mut spawned);
    marker_sequence(&stdout, "OUT", 1);
    marker_sequence(&stderr, "ERR", 1);
    spawned
        .process
        .wait(WAIT_LIMIT)
        .expect("wait del lanzamiento sano");
}

/// Fallo al asignar el job con captura: el candidato se termina y se
/// cierran los cinco handles (2 lecturas, 2 escrituras, NUL) y el job.
#[test]
fn capture_cleanup_on_job_assign_failure() {
    let _guard = tree_guard();
    let baseline = current_process_handle_count();

    set_fail_point(FailPoint::JobAssign);
    let err = spawn_captured(helper_options(MODE_ECHO, &["both", "1"]))
        .err()
        .expect("fallo inyectado en la asignación al job");
    assert_eq!(
        err,
        ProcessError::Injected("AssignProcessToJobObject"),
        "el candidato recién creado debe limpiarse dentro de spawn_captured"
    );

    let delta = current_process_handle_count().saturating_sub(baseline);
    assert!(
        delta < 8,
        "fuga de handles tras el fallo de asignación: {delta} (baseline {baseline})"
    );

    // Lanzamiento sano posterior: nada nuestro quedó impidiendo el paso.
    let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["both", "1"]);
    let (stdout, stderr) = drain_both(&mut spawned);
    marker_sequence(&stdout, "OUT", 1);
    marker_sequence(&stderr, "ERR", 1);
    spawned
        .process
        .wait(WAIT_LIMIT)
        .expect("wait del lanzamiento sano");
}

/// `spawn` clásico (sin redirección) y `spawn_captured` coexisten: el
/// primero conserva stdout/stderr heredados del padre.
#[test]
fn plain_spawn_and_capture_coexist() {
    let _guard = tree_guard();
    // Sin captura: auxiliar de verificación propia (exit 7) — la ruta
    // heredada debe seguir funcionando igual que antes.
    let proc = must_spawn_helper(MODE_EXIT, &["7"]);
    assert_eq!(wait_exit(&proc, WAIT_LIMIT), EXIT_RUN_OK);
    // Con captura a continuación.
    let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["both", "2"]);
    let (stdout, stderr) = drain_both(&mut spawned);
    marker_sequence(&stdout, "OUT", 2);
    marker_sequence(&stderr, "ERR", 2);
    spawned
        .process
        .wait(WAIT_LIMIT)
        .expect("wait del proceso capturado");
    // Y sin captura otra vez, con captura intercalada de nuevo.
    let proc = must_spawn_helper(MODE_SLEEP, &["1"]);
    assert!(proc.wait(WAIT_LIMIT).expect("espera").is_some());
    let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["both", "2"]);
    let (stdout, stderr) = drain_both(&mut spawned);
    marker_sequence(&stdout, "OUT", 2);
    marker_sequence(&stderr, "ERR", 2);
    spawned
        .process
        .wait(WAIT_LIMIT)
        .expect("wait del proceso capturado");
}

/// La captura no toca procesos externos: lo que no lanzamos nosotros
/// sigue vivo intacto durante todo el ciclo de capturas.
#[test]
fn capture_does_not_touch_external_processes() {
    let _guard = tree_guard();
    // Auxiliar externo NO gestionado (std::process::Command, fuera de
    // cualquier job nuestro): solo duerme y termina por sí solo.
    let mut external = std::process::Command::new(helper_exe())
        .args(["--ignored", "--exact", HELPER, MODE_SLEEP, "8"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("no se pudo lanzar el auxiliar externo");
    let external_pid = external.id();
    assert!(probe_alive(external_pid), "el externo debió arrancar");
    // Ciclo de lanzamientos con captura mientras el externo convive.
    for i in 0..3 {
        let mut spawned = must_spawn_captured_helper(MODE_ECHO, &["both", "2"]);
        let (stdout, stderr) = drain_both(&mut spawned);
        marker_sequence(&stdout, "OUT", 2);
        marker_sequence(&stderr, "ERR", 2);
        spawned
            .process
            .wait(WAIT_LIMIT)
            .unwrap_or_else(|_| panic!("captura {i} no terminó limpiamente"));
        assert!(
            probe_alive(external_pid),
            "hemos terminado un proceso externo que no nos pertenece"
        );
    }
    // Espera acotada a que termine solo (su tope interno) y se recolecta:
    // la prueba no deja procesos vivos tras de sí.
    let inicio = Instant::now();
    let status = loop {
        if let Ok(Some(status)) = external.try_wait() {
            break status;
        }
        assert!(
            inicio.elapsed() < Duration::from_secs(30),
            "el externo no terminó por sí solo (¿lo matamos nosotros?)"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(status.success(), "el externo debería terminar con código 0");
}

// ── Handle del Job Object y pertenencia (Fase 2.1E.2B.1) ───────────────────

/// Listener externo lanzado desde este proceso de pruebas con
/// `std::process::Command`, fuera de todo Job Object que nosotros creemos:
/// un tercero que posee un socket real pero jamás es miembro de un job
/// propio. Se recolecta (kill + wait) al perderse de alcance: la prueba no
/// deja procesos vivos tras de sí.
pub(crate) struct ExternalListener {
    child: std::process::Child,
    /// Conserva vivo el directorio del fichero de puerto mientras dura el
    /// listener.
    _dir: TestDir,
    /// Puerto de loopback que el externo está escuchando.
    pub port: u16,
}

impl ExternalListener {
    /// Lanza `zlisten` externo y espera (acotado) a que publique su puerto.
    /// Requiere [`tree_guard`] mientras se le usa.
    pub(crate) fn spawn(tag: &str, behavior: &str) -> Self {
        let dir = TestDir::new(tag);
        let portfile = dir.path().join("port.txt");
        let child = std::process::Command::new(helper_exe())
            .args([
                "--ignored",
                "--exact",
                HELPER,
                MODE_LISTEN,
                &portfile.to_string_lossy(),
                behavior,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("no se pudo lanzar el listener externo");
        let port = wait_u32_file(&portfile, WAIT_LIMIT) as u16;
        Self {
            child,
            _dir: dir,
            port,
        }
    }

    pub(crate) fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for ExternalListener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Un [`JobHandle`](super::JobHandle) contiene al proceso principal, a sus
/// descendientes directos e indirectos (la pertenencia se hereda al nacer),
/// y EXCLUYE terminantemente a procesos externos. Un proceso desaparecido se
/// distingue (`Ok(None)`) de un externo (`Ok(Some(false))`) y de un fallo
/// (`Err`): el llamante nunca puede confundirlos y afirmar pertenencia sin
/// evidencia.
#[test]
fn job_handle_contiene_arbol_y_excluye_externos() {
    let _guard = tree_guard();
    let dir = TestDir::new("jobhandle");
    let portfile = dir.path().join("port.txt");
    let childpidfile = dir.path().join("listener-pid.txt");
    // Principal → hijo intermedio → nieto listener: dos niveles de heredero.
    let owned = must_spawn_helper(
        MODE_LISTEN_GRAND,
        &[
            &portfile.to_string_lossy(),
            &childpidfile.to_string_lossy(),
            "basalt",
        ],
    );
    let main_pid = owned.process_id();
    let listener_pid = wait_u32_file(&childpidfile, WAIT_LIMIT);
    assert_ne!(listener_pid, main_pid, "el listener es un descendiente");

    // El handle vive solo dentro de este bloque: al cerrarse, la última
    // referencia al job queda en el `OwnedProcess` y `KILL_ON_JOB_CLOSE`
    // podrá barrer el árbol cuando lo liberemos.
    {
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        assert_eq!(
            job.contains_process(main_pid),
            Ok(Some(true)),
            "el proceso principal pertenece a su propio job"
        );
        assert_eq!(
            job.contains_process(listener_pid),
            Ok(Some(true)),
            "la pertenencia se hereda hasta el descendiente indirecto"
        );

        // Tercero vivo, dueño de otro socket, lanzado fuera de nuestro job.
        let external = ExternalListener::spawn("jobhandle-ext", "basalt");
        assert_eq!(
            job.contains_process(external.pid()),
            Ok(Some(false)),
            "un proceso externo jamás es miembro de nuestro job"
        );
        let external_pid = external.pid();
        drop(external);
        assert!(
            wait_pid_gone(external_pid, Duration::from_secs(10)),
            "el externo no se recolectó"
        );
    }

    // Liberamos el proceso: sin ya ninguna handle del job abierta, el job se
    // cierra y barre el árbol entero (principal, intermedio y listener).
    drop(owned);
    assert!(
        wait_pid_gone(listener_pid, Duration::from_secs(15)),
        "el descendiente listener no murió con el job"
    );

    // Proceso desaparecido: `Ok(None)`, distinguible de externo y de error.
    // Se consulta con el job de otro proceso vivo: la desaparición se
    // determina al abrir el proceso consultado, antes de tocar el job, así
    // que el job empleado es irrelevante.
    let other = must_spawn_helper(MODE_SLEEP, &["2"]);
    let other_job = other
        .job_handle()
        .expect("handle del job de un proceso vivo");
    assert_eq!(
        other_job.contains_process(listener_pid),
        Ok(None),
        "un PID desaparecido se informa como desaparición, no como pertenencia ni como externo"
    );
    drop(other_job);
    drop(other);
}

/// Un PID inexistente se reporta como desaparición (`Ok(None)`), no como
/// fallo: la sonda lo trata fail-closed pero con el diagnóstico correcto.
#[test]
fn job_handle_informa_desaparicion_de_pid() {
    let _guard = tree_guard();
    let owned = must_spawn_helper(MODE_SLEEP, &["3"]);
    let job = owned
        .job_handle()
        .expect("handle del job de un proceso vivo");
    // `0xFFFF_FFFE`: ningún `CreateProcess` genera un PID así (el espacio
    // útil queda muy por debajo); es inexistente de forma estable.
    assert_eq!(job.contains_process(0xFFFF_FFFE), Ok(None));
    // PID 0 («System Idle») tampoco es abrible como proceso normal: jamás
    // debe reportarse como miembro.
    assert!(
        !matches!(job.contains_process(0), Ok(Some(true))),
        "PID 0 no puede ser miembro de nada"
    );
    drop(job);
    drop(owned);
}

/// Duplicar y liberar el handle del job en cada sondeo no acumula handles en
/// el proceso: el tope de tolerancia cubre solo el ruido de hilos ajenos de
/// libtest.
#[test]
fn job_handle_no_fuga_handles() {
    let _guard = tree_guard();
    let owned = must_spawn_helper(MODE_SLEEP, &["3"]);
    let base = current_process_handle_count();
    for _ in 0..64 {
        let job = owned.job_handle().expect("duplicación del handle del job");
        assert_eq!(
            job.contains_process(owned.process_id()),
            Ok(Some(true)),
            "cada duplicación debe seguir consultando el job"
        );
        // El handle se libera aquí, en cada iteración (igual que el vigilante).
    }
    let after = current_process_handle_count();
    assert!(
        after.abs_diff(base) <= 8,
        "fuga de handles al duplicar el job: {base} -> {after}"
    );
}
