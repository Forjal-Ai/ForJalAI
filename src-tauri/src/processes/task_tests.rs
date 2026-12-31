//! Pruebas de los procesos «de tarea» (T1.5B).
//!
//! Todo proceso auxiliar es el propio binario de pruebas relanzado en modo
//! ignorado (`native::helper_options`, el mecanismo ya verificado de la capa):
//! nunca Basalt ni motores reales, y ninguna espera es infinita (todo plazo
//! de tarea es acotado y explícito en cada prueba).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{TaskRequest, TaskResult, run_task_process};
use crate::processes::native_tests as native;
use crate::processes::{JobIoCounters, SpawnOptions};

/// Plazo duro de las esperas de estas pruebas (las tareas son de milisegundos;
/// esto solo acota cualquier imprevisto del entorno).
const WAIT: Duration = Duration::from_secs(30);

/// Lanza una tarea con el auxiliar en el modo dado y los plazos indicados.
fn run_helper(
    mode: &str,
    extra: &[&str],
    timeout: Option<Duration>,
    max_output_bytes: usize,
    cancel: Option<Arc<AtomicBool>>,
) -> TaskResult {
    run_helper_full(mode, extra, timeout, None, None, max_output_bytes, cancel)
}

/// Variante completa: plazos (total + inactividad) y observador de salida en
/// flujo (T1.5B).
fn run_helper_full(
    mode: &str,
    extra: &[&str],
    timeout: Option<Duration>,
    inactivity_timeout: Option<Duration>,
    on_output: Option<Arc<dyn Fn(&[u8]) + Send + Sync>>,
    max_output_bytes: usize,
    cancel: Option<Arc<AtomicBool>>,
) -> TaskResult {
    let mut request = TaskRequest::new(native::helper_options(mode, extra));
    request.timeout = timeout;
    request.inactivity_timeout = inactivity_timeout;
    request.on_output = on_output;
    request.max_output_bytes = max_output_bytes;
    request.cancel = cancel;
    run_task_process(request).unwrap_or_else(|e| panic!("la tarea {mode} falló: {e}"))
}

/// 1. Una tarea que termina con éxito recoge su código y su salida de ambos
///    conductos (marcas `OUT######`/`ERR######` del auxiliar `zecho`).
#[test]
fn una_tarea_exitosa_recoge_codigo_y_salida() {
    let result = run_helper(
        native::MODE_ECHO,
        &["both", "3"],
        Some(WAIT),
        super::DEFAULT_MAX_OUTPUT_BYTES,
        None,
    );
    assert_eq!(result.exit_code, Some(0));
    assert!(!result.timed_out && !result.cancelled);
    assert!(result.succeeded());
    assert!(!result.stdout_truncated && !result.stderr_truncated);
    let out_lines: Vec<&str> = result
        .stdout
        .lines()
        .filter(|l| l.starts_with("OUT"))
        .collect();
    let err_lines: Vec<&str> = result
        .stderr
        .lines()
        .filter(|l| l.starts_with("ERR"))
        .collect();
    assert_eq!(out_lines.len(), 3, "stdout: {}", result.stdout);
    assert_eq!(err_lines.len(), 3, "stderr: {}", result.stderr);
}

/// 2. Un código de salida distinto de cero se conserva tal cual (no se
///    confunde con éxito: `succeeded` exige código 0).
#[test]
fn un_codigo_de_salida_distinto_se_declara() {
    let result = run_helper(native::MODE_EXIT, &["7"], Some(WAIT), 1024, None);
    assert_eq!(result.exit_code, Some(7));
    assert!(!result.succeeded());
    assert!(!result.timed_out && !result.cancelled);
}

/// 3. El plazo agotado termina al proceso y lo DECLARA (`timed_out`, sin
///    código de salida): la espera de la tarea nunca es infinita. El auxiliar
///    `zsleep` duerme 30 s; la tarea debe morir muchísimo antes.
#[test]
fn el_plazo_agotado_termina_al_proceso_y_lo_declara() {
    let start = Instant::now();
    let result = run_helper(
        native::MODE_SLEEP,
        &["30"],
        Some(Duration::from_millis(300)),
        1024,
        None,
    );
    assert!(result.timed_out, "el plazo debió agotarse y declararse");
    assert_eq!(result.exit_code, None, "proceso terminado por la capa");
    assert!(!result.cancelled);
    assert!(
        start.elapsed() < WAIT,
        "la tarea debió volver acotada por su plazo"
    );
}

/// 4. La cancelación COLABORATIVA termina al proceso y lo declara: el token
///    se activa en cuanto el auxiliar publicado su PID (hilo vigía), y la
///    tarea (máx. 20 s de plazo, respaldo acotado) debe volver `cancelled`.
#[test]
fn la_cancelacion_termina_al_proceso_y_lo_declara() {
    let dir = native::TestDir::new("task-cancel");
    let pid_file = dir.path().join("pid.txt");
    let cancel = Arc::new(AtomicBool::new(false));
    // Hilo vigía: activa el token en cuanto el auxiliar escribe su PID.
    let watcher = {
        let cancel = Arc::clone(&cancel);
        let pid_file = pid_file.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(10) {
                if std::fs::metadata(&pid_file).is_ok() {
                    cancel.store(true, Ordering::SeqCst);
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })
    };
    // `zpidsleep` publica su PID y duerme 30 s: la cancelación debe llegar
    // mientras vive. El plazo de 20 s es solo un respaldo acotado (si la
    // cancelación nunca llegara, la prueba falla por `timed_out`, no se cuelga).
    let result = run_helper(
        native::MODE_PID_SLEEP,
        &[pid_file.to_str().expect("ruta UTF-8"), "30"],
        Some(Duration::from_secs(20)),
        1024,
        Some(cancel),
    );
    watcher.join().expect("el vigía no panicó");
    assert!(result.cancelled, "la cancelación debió declararse");
    assert_eq!(result.exit_code, None);
    assert!(!result.timed_out);
}

/// 5. El tope de salida acota lo CONSERVADO y lo declara (truncado), pero el
///    hijo NO se bloquea: `zbulk` escribe ~20 KB por conducto desde dos hilos
///    escritores; con un tope de 1024 bytes el excedente se descarta y el
///    auxiliar termina solo con código 0 (si la capa dejara de drenar tras el
///    tope, el conducto se llenaría y el auxiliar se colgaría contra el
///    plazo).
#[test]
fn el_tope_de_salida_acota_lo_conservado_sin_bloquear_al_hijo() {
    let result = run_helper(native::MODE_BULK, &["2000"], Some(WAIT), 1024, None);
    assert_eq!(result.exit_code, Some(0), "el hijo debió terminar solo");
    assert!(result.stdout_truncated, "stdout superó el tope");
    assert!(result.stderr_truncated, "stderr superó el tope");
    assert!(result.stdout.len() <= 1024);
    assert!(result.stderr.len() <= 1024);
}

/// 6. Los valores por defecto de [`TaskRequest`] son acotados y declarados
///    (plazo total, tope de salida; sin inactividad, sin observador y sin
///    cancelación por defecto): la capa nunca espera sin plazo ni conserva
///    salida sin tope.
#[test]
fn los_valores_por_defecto_de_la_tarea_son_acotados() {
    let request = TaskRequest::new(SpawnOptions::new("C:\\ficticio\\python.exe"));
    let timeout = request.timeout.expect("el plazo total por defecto existe");
    assert!(timeout > Duration::ZERO && timeout < Duration::from_secs(3600));
    assert!(request.inactivity_timeout.is_none());
    assert!(request.on_output.is_none());
    // CORRECCIÓN 3 T1.7B: sin sondeo de E/S ni observador por defecto (la
    // capa nunca toca los contadores del job sin que se pida).
    assert!(request.io_poll_interval.is_none());
    assert!(request.io_observer.is_none());
    assert!(request.max_output_bytes > 0 && request.max_output_bytes <= 1024 * 1024);
    assert!(request.cancel.is_none());
}

/// 7. Un lanzamiento inválido (ejecutable inexistente) se propaga como error
///    de la capa SIN crear proceso ni colgarse: la tarea no es un mundo
///    paralelo de recuperación de errores. El ejecutable se pide dentro de un
///    directorio EXISTENTE (el caso `ERROR_FILE_NOT_FOUND` que la capa
///    traduce a `executableNotFound`; una ruta entera inexistente puede
///    devolver `ERROR_PATH_NOT_FOUND`, que la capa conserva como error
///    nativo deliberadamente).
#[test]
fn un_lanzamiento_invalido_se_propaga_como_error() {
    let dir = native::TestDir::new("task-missing");
    let missing = dir.path().join("python-inexistente.exe");
    let request = TaskRequest::new(SpawnOptions::new(missing));
    let error = run_task_process(request).expect_err("el lanzamiento debió rechazarse");
    // El error es de la capa nativa (ejecutable no encontrado), no un fallo
    // de la propia tarea.
    assert_eq!(error.code(), "executableNotFound");
}

// ---------------------------------------------------------------------------
// T1.5B: entorno del hijo, plazos de inactividad y observador en flujo
// ---------------------------------------------------------------------------

/// 8. El entorno personalizado (bloque exacto de [`SpawnOptions::env`]) llega
///    AL HIJO: el auxiliar `zenv` informa lo que ve. El bloque dado SUSTITUYE
///    al del padre (no se mezcla): las variables del bloque viajan y las que
///    no están en él no aparecen (así el entorno saneado de la preparación —
///    sin `PYTHONPATH`/`PYTHONHOME`/`PIP_*`/`VIRTUAL_ENV` heredados y con
///    `PYTHONNOUSERSITE=1`— es el que recibe el Python/pip del hijo).
#[test]
fn el_entorno_personalizado_llega_al_hijo() {
    let mut options = native::helper_options(
        native::MODE_ENV,
        &["LAWA_TEST_MARKER", "PYTHONNOUSERSITE", "PYTHONPATH"],
    );
    // Entorno saneado a lo T1.5B: marcador de prueba + la variable de Python
    // que la preparación fija; SIN las variables que se eliminan.
    options.env = Some(vec![
        ("LAWA_TEST_MARKER".to_string(), "presente".to_string()),
        ("PYTHONNOUSERSITE".to_string(), "1".to_string()),
    ]);
    let result = run_task_process(TaskRequest::new(options)).expect("la tarea zenv se completa");
    assert!(result.succeeded(), "zenv sale con 0: {result:?}");
    let stdout = result.stdout.clone();
    assert!(
        stdout.contains("LAWA_TEST_MARKER=presente"),
        "el bloque viajó al hijo: {stdout}"
    );
    assert!(stdout.contains("PYTHONNOUSERSITE=1"), "{stdout}");
    // El bloque SUSTITUYE al entorno del padre: `PYTHONPATH` no iba en él y
    // el hijo no lo ve (aunque el progenitor lo tuviera).
    assert!(stdout.contains("PYTHONPATH=<absente>"), "{stdout}");
}

/// 8b. T1.5B — corrección del fallo real de la validación manual: un entorno
/// heredado que contiene una variable oculta de Windows («=C:», nombre con
/// «=») hace que la capa de procesos RECHECE el lanzamiento. El error dice
/// QUÉ parte se rechazó (el ENTORNO) y qué variable (el nombre, nunca el
/// valor). La preparación ya no entrega ese entorno (lista permitida en
/// `engines/prepare.rs`), pero la capa lo sigue rechazando con un diagnóstico
/// exacto en vez del genérico `invalidUnicode`.
#[test]
fn un_entorno_con_nombre_invalido_se_rechaza_al_lanzar() {
    let mut options = native::helper_options(native::MODE_EXIT, &["0"]);
    options.env = Some(vec![
        ("=C:".to_string(), "C:\\".to_string()),
        ("SYSTEMROOT".to_string(), "C:\\Windows".to_string()),
    ]);
    let err = run_task_process(TaskRequest::new(options))
        .expect_err("un nombre de variable con «=» debe rechazarse");
    assert_eq!(err.code(), "invalidEnvironment");
    let msg = err.to_string();
    assert!(
        // T3b 4b-3 (D6 A): el código del texto dice la parte rechazada.
        msg.contains("process.error.invalidEnvironment"),
        "el error debe decir la parte rechazada (entorno): {msg}"
    );
    assert!(
        msg.contains("=C:"),
        "el error debe nombrar la variable: {msg}"
    );
}

/// 8c. T1.5B — el entorno que la preparación entrega tras la lista permitida
/// (solo variables del sistema base + `PYTHONNOUSERSITE=1`) NO contiene
/// nombres inválidos: la capa de procesos lo acepta y el lanzamiento
/// procede (frente al entorno sucio heredado que antes lo abortaba).
#[test]
fn el_entorno_saneado_por_la_lista_permitida_lanza_con_exito() {
    let mut options = native::helper_options(native::MODE_EXIT, &["0"]);
    // Lo que `sanitized_environment_from` produce: permitidas + fijada.
    options.env = Some(vec![
        ("SYSTEMROOT".to_string(), "C:\\Windows".to_string()),
        ("PATH".to_string(), "C:\\Windows".to_string()),
        ("PYTHONNOUSERSITE".to_string(), "1".to_string()),
    ]);
    let result = run_task_process(TaskRequest::new(options)).expect("el entorno saneado lanza");
    assert!(result.succeeded(), "zexit sale con 0: {result:?}");
}

/// 9. El plazo de INACTIVIDAD (T1.5B): sin salida en ningún conducto durante
///    su plazo, la capa termina al proceso y lo DECLARA (`inactivity_timed_out`,
///    sin código de salida). `zsleep 30` no emite nada: con inactividad de
///    300 ms y SIN plazo total, la tarea debe morir muchísimo antes.
#[test]
fn la_inactividad_termina_al_proceso_y_lo_declara() {
    let start = Instant::now();
    let result = run_helper_full(
        native::MODE_SLEEP,
        &["30"],
        None,
        Some(Duration::from_millis(300)),
        None,
        1024,
        None,
    );
    assert!(
        result.inactivity_timed_out,
        "la inactividad debió declararse: {result:?}"
    );
    assert!(!result.timed_out && !result.cancelled);
    assert_eq!(result.exit_code, None, "proceso terminado por la capa");
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "la tarea debió volver acotada por su plazo de inactividad"
    );
}

/// 10. Toda salida REINICIA el plazo de inactividad: `zslow 150` emite una
///     línea cada 10 ms (~1,5 s de tráfico sostenido); con inactividad de
///     300 ms y plazo total de 15 s, la tarea debe vivir hasta su término
///     natural (nunca se aborta una tarea que reporta progreso).
#[test]
fn la_salida_reinicia_el_plazo_de_inactividad() {
    let result = run_helper_full(
        native::MODE_SLOW,
        &["150"],
        Some(Duration::from_secs(15)),
        Some(Duration::from_millis(300)),
        None,
        64 * 1024,
        None,
    );
    assert_eq!(result.exit_code, Some(0), "el hijo debió terminar solo");
    assert!(!result.inactivity_timed_out && !result.timed_out);
    assert!(result.succeeded());
}

/// 10b. CORRECCIÓN 2 T1.7B — el plazo de inactividad cuenta CUALQUIER
///     salida, de CUALQUIER canal: `zslowerr 150` emite tráfico SOLO por
///     stderr (stdout callado); con la misma inactividad de 300 ms y plazo
///     total de 15 s, la tarea debe vivir hasta su término natural. Si la
///     capa solo contara stdout (o un canal en particular), el plazo se
///     agotaría y se declararía `inactivity_timed_out` falsamente.
#[test]
fn el_tráfico_de_un_solo_canal_reinicia_la_inactividad() {
    let result = run_helper_full(
        native::MODE_SLOW_ERR,
        &["150"],
        Some(Duration::from_secs(15)),
        Some(Duration::from_millis(300)),
        None,
        64 * 1024,
        None,
    );
    assert_eq!(result.exit_code, Some(0), "el hijo debió terminar solo");
    assert!(!result.inactivity_timed_out && !result.timed_out);
    assert!(result.succeeded());
    // El tráfico fue SOLO de stderr: lo declarado es veraz. El auxiliar no
    // escribió NADA por stdout; el único artefacto es el cabecero del PROPIO
    // binario de pruebas (libtest imprime «running 1 test» al arrancar y el
    // auxiliar sale con exit(0) antes de cualquier informe): ruido del
    // Lanzador, no tráfico del auxiliar.
    let helper_stdout: Vec<&str> = result
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && *line != "running 1 test")
        .collect();
    assert!(
        helper_stdout.is_empty(),
        "stdout del auxiliar debió estar callado: {helper_stdout:?}"
    );
    assert!(result.stderr.lines().any(|line| line.starts_with("ERR")));
}

/// 11. El observador de salida EN FLUJO (`on_output`, T1.5B) recibe los bytes
///     de cada lectura mientras la tarea vive (el conteo de paquetes de pip
///     se construye sobre él) y lo recogido es consistente con lo conservado.
#[test]
fn el_observador_recibe_la_salida_en_flujo() {
    let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
    let sink = Arc::clone(&seen);
    let observer: Arc<dyn Fn(&[u8]) + Send + Sync> = Arc::new(move |bytes| {
        if let Ok(mut guard) = sink.lock() {
            guard.extend_from_slice(bytes);
        }
    });
    let result = run_helper_full(
        native::MODE_ECHO,
        &["both", "3"],
        Some(WAIT),
        None,
        Some(observer),
        8192,
        None,
    );
    assert!(result.succeeded());
    let observed =
        String::from_utf8_lossy(&seen.lock().expect("mutex del observador")).into_owned();
    assert!(observed.contains("OUT"), "stdout en flujo: {observed}");
    assert!(observed.contains("ERR"), "stderr en flujo: {observed}");
    // Consistencia: lo observado en flujo y lo conservado coinciden (marcas).
    assert!(result.stdout.contains("OUT") && result.stderr.contains("ERR"));
}

/// 12. Sin plazo total NI de inactividad, la única cota de la tarea es la
///     salida natural del hijo (o la cancelación del llamante): `zsleep 1`
///     termina solo con código 0 y ninguna cota se declara. (T1.5B: `pip
///     install` se lanza SIN tope total; su acotamiento real es la
///     inactividad, que esta tarea no fija.)
#[test]
fn sin_plazo_total_la_tarea_termina_por_su_cuenta() {
    let result = run_helper_full(native::MODE_SLEEP, &["1"], None, None, None, 1024, None);
    assert_eq!(result.exit_code, Some(0));
    assert!(!result.timed_out && !result.inactivity_timed_out && !result.cancelled);
    assert!(result.succeeded());
}

/// 13. CORRECCIÓN 3 T1.7B — sondeo de E/S del job: un hijo FALSO
///     (`zwriterate`: el propio binario de pruebas relanzado —nunca un
///     motor real—) escribe 8 MiB a un fichero a un ritmo conocido (≈ 4
///     MiB/s, en bloques de 1 MiB con pausa repartida). La capa sondea los
///     contadores del job (`JobObjectBasicAndIoAccountingInformation`) y
///     los notifica al observador: llegan muestras sostenidas, las
///     escrituras medidas reflejan lo que escribió el hijo (margen
///     acotado: los contadores cubren TODO el árbol, incluido el ruido
///     propio del binario de pruebas) y la velocidad calculada con las
///     muestras queda dentro del margen del ritmo conocido.
#[test]
fn el_sondeo_de_evi_mide_la_tasa_de_un_hijo_falso() {
    let dir = native::TestDir::new("task-io-rate");
    let target = dir.path().join("descarga.ficticia");
    let mib = 1_048_576u64;
    let total_bytes: u64 = 8 * mib;
    let span_ms: u64 = 2_000; // ≈ 2 s de escritura → ritmo conocido ≈ 4 MiB/s
    let samples = Arc::new(Mutex::new(Vec::<(Instant, JobIoCounters)>::new()));
    let collector = {
        let samples = Arc::clone(&samples);
        move |counters: JobIoCounters| {
            if let Ok(mut guard) = samples.lock() {
                guard.push((Instant::now(), counters));
            }
        }
    };
    let mut request = TaskRequest::new(native::helper_options(
        native::MODE_WRITE_RATE,
        &[
            target.to_str().expect("ruta UTF-8"),
            &total_bytes.to_string(),
            &span_ms.to_string(),
        ],
    ));
    request.timeout = Some(Duration::from_secs(30));
    request.io_poll_interval = Some(Duration::from_millis(100));
    request.io_observer = Some(Arc::new(collector));
    let result = run_task_process(request).expect("la tarea de E/S se completa");
    assert_eq!(result.exit_code, Some(0), "el hijo debió terminar solo");
    // El hijo escribió todo lo que prometió.
    assert_eq!(
        std::fs::metadata(&target).expect("el fichero existe").len(),
        total_bytes
    );
    let samples = samples.lock().expect("mutex de muestras").clone();
    // Muestras sostenidas (≈ 2 s de escritura / sondeo de 100 ms).
    assert!(samples.len() >= 10, "muestras recibidas: {}", samples.len());
    // Las escrituras medidas cubren lo escrito por el hijo (margen
    // ACOTADO: los contadores cubren todo el árbol —ruido propio del
    // binario de pruebas—; nunca ilimitado).
    let last_writes = samples.last().expect("alguna muestra").1.write_bytes;
    assert!(
        last_writes >= total_bytes,
        "escrituras medidas ({last_writes}) ≥ escritas ({total_bytes})"
    );
    assert!(
        last_writes < total_bytes + (16 * mib),
        "margen de ruido desmedido: {last_writes}"
    );
    // La velocidad con las muestras queda dentro del margen del ritmo
    // conocido (≈ 4 MiB/s; margen declarado [1,5, 12] MiB/s: la ventana de
    // muestreo no incluye el arranque del hijo, que es ruido).
    let first = samples.first().expect("alguna muestra");
    let last = samples.last().expect("alguna muestra");
    let span_secs = last.0.duration_since(first.0).as_secs_f64();
    assert!(span_secs > 0.0, "la ventana de muestras tiene duración");
    let speed = last.1.write_bytes.saturating_sub(first.1.write_bytes) as f64 / span_secs;
    assert!(
        speed >= 1.5 * mib as f64 && speed <= 12.0 * mib as f64,
        "velocidad medida fuera del margen conocido: {speed} B/s"
    );
}

/// 13b. CORRECCIÓN 3 T1.7B — la actividad MEDIDA reinicia el plazo de
///     inactividad: `zwriterate` escribe sostenidamente ~4 s SIN emitir
///     nada por los conductos; con plazo de inactividad de 2 s, el
///     comportamiento anterior (solo salida) habría terminado al hijo a
///     los 2 s. Con el sondeo de E/S activo, los contadores que avanzan
///     son actividad real: la tarea vive hasta su término natural y NO se
///     declara `inactivity_timed_out`.
#[test]
fn la_actividad_medida_reinicia_el_plazo_de_inactividad() {
    let dir = native::TestDir::new("task-io-inactividad");
    let target = dir.path().join("descarga.ficticia");
    let total_bytes: u64 = 8 << 20;
    let span_ms: u64 = 4_000; // ~4 s de escritura, sin salida por conductos
    let mut request = TaskRequest::new(native::helper_options(
        native::MODE_WRITE_RATE,
        &[
            target.to_str().expect("ruta UTF-8"),
            &total_bytes.to_string(),
            &span_ms.to_string(),
        ],
    ));
    request.timeout = Some(Duration::from_secs(30));
    // Inactividad de 2 s < vida del hijo (~4 s): solo la actividad medida
    // puede mantener viva la tarea.
    request.inactivity_timeout = Some(Duration::from_secs(2));
    request.io_poll_interval = Some(Duration::from_millis(100));
    request.io_observer = Some(Arc::new(|_| {}));
    let result = run_task_process(request).expect("la tarea de E/S se completa");
    assert_eq!(result.exit_code, Some(0), "el hijo debió terminar solo");
    assert!(
        !result.inactivity_timed_out,
        "la actividad medida no debió declarar inactividad: {result:?}"
    );
    assert!(!result.timed_out && !result.cancelled);
}
