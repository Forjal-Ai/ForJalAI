//! Pruebas de los lectores concurrentes de stdout/stderr (Fase 2.1D.3D.1).
//!
//! Todo proceso auxiliar es el propio binario de pruebas relanzado en modo
//! ignorado (`native::helper_options`): nunca Basalt ni motores reales. Las
//! líneas de marca se identifican por prefijo (`OUT######`, `ERR######`,
//! `OUTFRAG_…`); el informe que libtest escribe en el stdout del auxiliar es
//! ruido conocido que los analizadores descartan por prefijo.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::{CaptureConfig, CaptureRunning, start_capture};
use crate::processes::logs::{
    LogBuffer, LogBufferLimits, LogQuery, LogRecord, LogSource, REDACTION_MARKER,
};
use crate::processes::windows::tests as native;
use crate::processes::windows::{FailPoint, TERMINATE_EXIT_CODE, set_fail_point};
use crate::processes::{OwnedProcess, SpawnedProcess, spawn_captured};

/// Tope duro de cualquier espera en estas pruebas.
const WAIT: Duration = Duration::from_secs(30);
/// Palanca de tiempo del join: muy por encima del drenaje final (300 ms).
const JOIN_LIMIT: Duration = Duration::from_secs(5);

/// Lanza el auxiliar con captura y devuelve proceso + captura en marcha.
fn spawn_capturado(
    mode: &str,
    extra: &[&str],
    generation: u64,
    buffer: Arc<Mutex<LogBuffer>>,
    config: CaptureConfig,
) -> (OwnedProcess, CaptureRunning) {
    let spawned = spawn_captured(native::helper_options(mode, extra))
        .unwrap_or_else(|e| panic!("no se pudo lanzar el auxiliar {mode}: {e}"));
    let SpawnedProcess { process, pipes } = spawned;
    let capture = start_capture(pipes, buffer, generation, config)
        .unwrap_or_else(|e| panic!("no se pudieron lanzar los lectores: {e}"));
    (process, capture)
}

/// Espera la terminación voluntaria del auxiliar y luego la salida acotada de
/// los lectores (tras EOF propio ya no hay nada que esperar de ellos).
fn terminar_auxiliar(mut capture: CaptureRunning, process: &OwnedProcess) -> u32 {
    let code = process
        .wait(WAIT)
        .expect("espera nativa")
        .unwrap_or_else(|| panic!("el auxiliar no terminó en {WAIT:?}"));
    let start = Instant::now();
    capture.join_all();
    assert!(
        start.elapsed() < JOIN_LIMIT,
        "join de los lectores superó {JOIN_LIMIT:?} tras EOF"
    );
    code
}

fn registros(buffer: &Arc<Mutex<LogBuffer>>) -> Vec<LogRecord> {
    buffer
        .lock()
        .expect("buffer sin envenenar")
        .recent(1_000_000)
}

fn mensajes(records: &[LogRecord], source: LogSource, prefix: &str) -> Vec<String> {
    records
        .iter()
        .filter(|r| r.source == source)
        .map(|r| r.message.clone())
        .filter(|m| m.starts_with(prefix))
        .collect()
}

/// 1. Lectura concurrente de ambos canales: con 30 000 líneas por canal
/// (≈300 KB, muy por encima del búfer del conducto) el auxiliar se bloquearía
/// contra el tope si un solo lector atendiera ambos cauces de forma secuencial;
/// que el auxiliar termine solo con código 0 prueba que dos lectores
/// concurrentes drenaron stdout y stderr a la vez.
#[test]
fn concurrent_readers_drain_both_channels() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let (process, capture) = spawn_capturado(
        native::MODE_BULK,
        &["30000"],
        1,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(
        code, 0,
        "el auxiliar debió salir por sí solo (canales drenados)"
    );

    // Propiedad concurrente: el auxiliar salió solo con código 0 (arriba),
    // imposible si un solo lector atendiera ambos canales (300 KB por cauce
    // superan el búfer del conducto). Aquí se comprueba la integridad dentro
    // del buffer circulado: lo almacenado (acotado) mantiene origen y marca
    // coherentes. Qué supervivientes quedan en la ventana tras 60 000
    // inserciones depende del orden de empuje de cada lector (los últimos en
    // publicarse), no de pérdida alguna: ambos deben haber empujado los
    // 30 000 + ruido, lo que se verifica por los descartes computados.
    let records = registros(&buffer);
    let (buffer_len, dropped_now) = {
        let b = buffer.lock().expect("buffer");
        (b.len(), b.dropped_records())
    };
    assert_eq!(
        buffer_len, 2000,
        "el buffer debe quedar en su tope de registros"
    );
    assert!(
        dropped_now >= 2 * 30_000 - 2000,
        "ambos lectores debieron empujar ~60 000 registros (descartados: {dropped_now})"
    );
    for record in &records {
        if record.message.starts_with("OUT") {
            assert_eq!(
                record.source,
                LogSource::Stdout,
                "línea OUT clasificada como {:?}",
                record.source
            );
        }
        if record.message.starts_with("ERR") {
            assert_eq!(
                record.source,
                LogSource::Stderr,
                "línea ERR clasificada como {:?}",
                record.source
            );
        }
    }
    let marca_any = records.iter().any(|r| {
        r.message.len() == 9 && (r.message.starts_with("OUT") || r.message.starts_with("ERR"))
    });
    assert!(
        marca_any,
        "deben sobrevivir registros de marca en la ventana"
    );
}

/// 2. Separación de orígenes: toda línea `OUT######` acaba registrada como
/// `Stdout` y toda `ERR######` como `Stderr`, sin contaminación cruzada ni
/// mezcla de canales.
#[test]
fn sources_do_not_cross_contaminate() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let (process, capture) = spawn_capturado(
        native::MODE_ECHO,
        &["both", "300"],
        1,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(code, 0);

    let records = registros(&buffer);
    // Ninguna marca del otro canal puede aparecer en registros del canal.
    for record in &records {
        if record.message.starts_with("OUT") {
            assert_eq!(
                record.source,
                LogSource::Stdout,
                "línea OUT clasificada como {:?}",
                record.source
            );
        }
        if record.message.starts_with("ERR") {
            assert_eq!(
                record.source,
                LogSource::Stderr,
                "línea ERR clasificada como {:?}",
                record.source
            );
        }
    }
    let out = mensajes(&records, LogSource::Stdout, "OUT");
    let err = mensajes(&records, LogSource::Stderr, "ERR");
    assert_eq!(out.len(), 300, "stdout perdió líneas de marca");
    assert_eq!(err.len(), 300, "stderr perdió líneas de marca");
}

/// 3. Fragmentación de líneas: trozos sucesivos (flush + pausa) en el mismo
/// canal se reensamblan en un único registro, uno por línea física.
#[test]
fn fragmented_lines_are_reassembled_once() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let (process, capture) = spawn_capturado(
        native::MODE_FRAG,
        &[],
        1,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(code, 0);

    let records = registros(&buffer);
    let frag_out = mensajes(&records, LogSource::Stdout, "OUTFRAG");
    let frag_err = mensajes(&records, LogSource::Stderr, "ERRFRAG");
    assert_eq!(
        frag_out,
        vec!["OUTFRAG_A__DONE".to_string()],
        "trozos de stdout no reensamblados en un registro"
    );
    assert_eq!(
        frag_err,
        vec!["ERRFRAG_X".to_string()],
        "trozos de stderr no reensamblados en un registro"
    );
}

/// 4. EOF sin salto final: la última línea escrita sin `\n` debe publicarse
/// precisamente una vez al confirmarse EOF, ni perdida ni duplicada.
#[test]
fn last_line_without_trailing_newline_is_emitted_at_eof() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let (process, capture) = spawn_capturado(
        native::MODE_FRAG,
        &[],
        2,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(code, 0);

    let records = registros(&buffer);
    let tail: Vec<String> = records
        .iter()
        .filter(|r| r.message.contains("OUTTAILNONEWLINE"))
        .map(|r| r.message.clone())
        .collect();
    assert_eq!(
        tail,
        vec!["OUTTAILNONEWLINE".to_string()],
        "la línea final sin \\n debe emitirse exactamente una vez"
    );
    let registro = records
        .iter()
        .find(|r| r.message == "OUTTAILNONEWLINE")
        .expect("existencia");
    assert_eq!(registro.source, LogSource::Stdout);
}

/// 5. Redacción de secretos: los valores reconocibles (`sk-…`, `password: …`)
/// no deben existir en ningún registro; su lugar lo ocupa la marca.
#[test]
fn secrets_are_redacted_in_records() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let (process, capture) = spawn_capturado(
        native::MODE_SECRET,
        &[],
        1,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(code, 0);

    let records = registros(&buffer);
    for record in &records {
        assert!(
            !record.message.contains("sk-abcdefghijklmnopqrstuvwxyz0123"),
            "secreto sk- sobrevivió: {}",
            record.message
        );
        assert!(
            !record.message.contains("MyVerySecretValue1234"),
            "secreto password sobrevivió: {}",
            record.message
        );
    }
    let out = mensajes(&records, LogSource::Stdout, "OUT");
    let err = mensajes(&records, LogSource::Stderr, "ERR");
    assert_eq!(out.len(), 1);
    assert!(
        out[0].contains(REDACTION_MARKER),
        "la línea de stdout debe contener la marca de redacción: {}",
        out[0]
    );
    assert_eq!(err.len(), 1);
    assert!(
        err[0].contains(REDACTION_MARKER),
        "la línea de stderr debe contener la marca de redacción: {}",
        err[0]
    );
}

/// 6. Conservación de la generación: registros de dos ejecuciones sucesivas
/// (generaciones 3 y 4) conservan cada cuál; las consultas por generación no
/// mezclan ejecuciones.
#[test]
fn generation_is_preserved_per_execution() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    for generation in 3..=4u64 {
        let (process, capture) = spawn_capturado(
            native::MODE_ECHO,
            &["out", "50"],
            generation,
            Arc::clone(&buffer),
            CaptureConfig::default(),
        );
        let code = terminar_auxiliar(capture, &process);
        assert_eq!(code, 0);
    }

    let stored = buffer.lock().expect("buffer");
    for generation in [3u64, 4u64] {
        let consulta = LogQuery {
            generation: Some(generation),
            limit: 10_000,
            ..LogQuery::default()
        };
        let propios = stored.query(&consulta);
        assert!(
            !propios.is_empty(),
            "no hay registros de la generación {generation}"
        );
        assert!(
            propios.iter().all(|r| r.generation == generation),
            "la consulta trajo otra generación"
        );
        let marcas = mensajes(&propios, LogSource::Stdout, "OUT");
        assert_eq!(
            marcas.len(),
            50,
            "la generación {generation} perdió líneas de marca"
        );
    }
    // Las dos ejecuciones conviven en el buffer con secuencias distintas.
    let todos = stored.recent(10_000);
    let gen3 = todos.iter().filter(|r| r.generation == 3).count();
    let gen4 = todos.iter().filter(|r| r.generation == 4).count();
    assert!(
        gen3 > 0 && gen4 > 0,
        "ambas ejecuciones deben coexistir (gen3={gen3}, gen4={gen4})"
    );
    let secuencias: std::collections::HashSet<u64> = todos.iter().map(|r| r.sequence).collect();
    assert_eq!(
        secuencias.len(),
        todos.len(),
        "las secuencias nunca se reutilizan"
    );
}

/// 7. Cancelación y liberación de lectores: con un auxiliar vivo volcando de
/// forma sostenida, los lectores se cancelan y sus hilos terminan en un tiempo
/// acotado; los conductos se liberan (RAII) y el auxiliar, aún vivo, puede
/// terminarse de inmediato. Ningún hilo sobrevive al join.
#[test]
fn cancelation_stops_readers_bounded() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let (process, mut capture) = spawn_capturado(
        native::MODE_SLOW,
        &["2000"],
        1,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    // Dejar que los lectores reciban tráfico durante un rato (1 línea/10 ms).
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        process.is_running().expect("estado"),
        "el auxiliar debe seguir vivo emitiendo"
    );

    capture.request_cancel();
    assert!(capture.stdout_mut().cancel_requested() && capture.stderr_mut().cancel_requested());
    let start = Instant::now();
    capture.join_all();
    let dur = start.elapsed();
    assert!(
        dur < JOIN_LIMIT,
        "los lectores no terminaron de forma acotada tras cancelar ({dur:?})"
    );
    // El lector ya atendió: hay registros del volcano parcial.
    assert!(!mensajes(&registros(&buffer), LogSource::Stdout, "OUT").is_empty());

    // Al cerrarse los conductos por el join, las escrituras del auxiliar se
    // rompen y `helper_slow` se rinde en silencio (diseño del auxiliar): el
    // hijo puede haber salido ya con 0 o seguir vivo si aún no había
    // intentado escribir. Ambas terminaciones son válidas; lo que se prueba
    // es que ningún handle ni hilo nuestro estorba el cierre (join acotado
    // arriba) y que el auxiliar muere de inmediato.
    let _ = process.terminate(); // tolera que ya haya muerto al cerrarse el conducto
    let code = process
        .wait(WAIT)
        .expect("espera")
        .expect("terminación acotada");
    assert!(
        code == TERMINATE_EXIT_CODE || code == 0,
        "código de salida inesperado tras cancelar: {code}"
    );
}

/// 8. Saturación del buffer: límites pequeños no impiden el avance; el buffer
/// mantiene sus topes, informa de descartes y discontinuidad, y el lector
/// termina solo por EOF sin colgarse.
#[test]
fn buffer_saturation_keeps_limits_and_progress() {
    let limits = LogBufferLimits {
        max_records: 50,
        total_bytes: 400,
        record_bytes: 40,
    };
    let buffer = Arc::new(Mutex::new(LogBuffer::with_limits(limits)));
    let (process, capture) = spawn_capturado(
        native::MODE_ECHO,
        &["both", "4000"],
        1,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(code, 0, "el auxiliar debe terminar pese al lector lento");

    let stored = buffer.lock().expect("buffer");
    assert!(
        stored.len() <= 50,
        "el buffer superó max_records: {}",
        stored.len()
    );
    assert!(
        stored.stored_bytes() <= 400,
        "el buffer superó total_bytes: {}",
        stored.stored_bytes()
    );
    assert!(stored.dropped_records() > 0, "no se computaron descartes");
    assert!(
        stored.has_discontinuity(),
        "debe haber discontinuidad por descartes"
    );
    // Las secuencias no se reutilizan ni con descartes masivos.
    assert!(
        stored.first_sequence().expect("primera") > 1,
        "el buffer perdió la cuenta de secuencias"
    );
}

/// 9. Propagación del truncado (Fase 2.1D.3D.2): una línea física que supera
/// el límite de ensamblado debe marcar el registro como `truncated`, aunque el
/// trozo que sobrevive quepa entero en el límite por registro. Con el límite
/// de ensamblado por defecto, las mismas líneas no se marcan truncadas.
#[test]
fn physical_line_truncation_marks_record() {
    // Fase A (gen 5): límite de ensamblado de 4 bytes → cada `OUT######` (9
    // bytes físicos) se recorta: sobreviven los 4 primeros y se marca truncado.
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let tiny = CaptureConfig {
        max_line_bytes: 4,
        ..CaptureConfig::default()
    };
    let (process, capture) = spawn_capturado(
        native::MODE_ECHO,
        &["out", "20"],
        5,
        Arc::clone(&buffer),
        tiny,
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(code, 0);

    let stored = buffer.lock().expect("buffer");
    let gen5 = stored.recent(10_000);
    let marcas: Vec<&LogRecord> = gen5
        .iter()
        .filter(|r| r.generation == 5 && r.message.starts_with("OUT"))
        .collect();
    assert!(
        marcas.len() >= 15,
        "el límite de ensamblado no puede impedir la salida: {}",
        marcas.len()
    );
    assert!(
        marcas.iter().all(|r| r.truncated),
        "toda línea física recortada al ensamblar debe dar registro truncado"
    );
    assert!(stored.truncated_records() > 0);
    drop(stored);

    // Fase B (gen 6): mismos datos, límites por defecto → nada truncado.
    let (process, capture) = spawn_capturado(
        native::MODE_ECHO,
        &["out", "20"],
        6,
        Arc::clone(&buffer),
        CaptureConfig::default(),
    );
    let code = terminar_auxiliar(capture, &process);
    assert_eq!(code, 0);

    let stored = buffer.lock().expect("buffer");
    let gen6 = stored.recent(10_000);
    let marcas6: Vec<&LogRecord> = gen6
        .iter()
        .filter(|r| r.generation == 6 && r.message.starts_with("OUT"))
        .collect();
    assert!(!marcas6.is_empty(), "la gen 6 debe tener sus líneas");
    assert!(
        marcas6.iter().all(|r| !r.truncated),
        "con límites por defecto no debe marcarse nada truncado"
    );
}

// --- Tests 10-11 (Fase 2.1D.3D.4): la creación de los dos hilos lectores es
// fallible (`Builder::spawn`). Con el fallo inyectado, `start_capture` debe
// devolver el error **sin pánico**, cerrar ambos conductos y no dejar hilos
// vivos. La inyección es determinista y no agota recursos reales.

/// Lanza el auxiliar con captura, pero sin crear lectores (el llamante
/// decide cuándo y con qué inyección se lanzan).
fn lanzar_auxiliar_sin_lectores(mode: &str, extra: &[&str]) -> SpawnedProcess {
    spawn_captured(native::helper_options(mode, extra))
        .unwrap_or_else(|e| panic!("no se pudo lanzar el auxiliar {mode}: {e}"))
}

/// Termina forzosamente al auxiliar y devuelve su código de salida.
fn terminar_forzoso_proceso(process: &OwnedProcess) -> u32 {
    process
        .terminate()
        .expect("terminación forzada del auxiliar");
    process
        .wait(WAIT)
        .expect("espera nativa")
        .unwrap_or_else(|| panic!("el auxiliar no terminó en {WAIT:?}"))
}

/// 10. Fallo inyectado del **primer** lector: `start_capture` devuelve el
/// error al instante (ningún hilo llegó a existir), el buffer queda vacío y
/// el llamante conserva el proceso intacto y terminable.
#[test]
fn first_reader_thread_failure_returns_error_without_panicking() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let SpawnedProcess { process, pipes } =
        lanzar_auxiliar_sin_lectores(native::MODE_SLOW, &["3000"]);
    set_fail_point(FailPoint::ReaderThread);
    let started = Instant::now();
    let result = start_capture(pipes, Arc::clone(&buffer), 9, CaptureConfig::default());
    match result {
        Err(error) => assert!(
            started.elapsed() < JOIN_LIMIT,
            "la llamada fallida debe volver de inmediato y sin pánico: {error}"
        ),
        Ok(mut capture) => {
            capture.cancel_and_join_all();
            panic!("el fallo inyectado debía devolver error");
        }
    }
    assert_eq!(
        buffer.lock().expect("buffer").len(),
        0,
        "sin lectores no puede publicarse registro alguno"
    );
    // En esta ruta ambos extremos de lectura quedan cerrados al devolver el
    // error, así que el auxiliar puede haber muerto ya por rotura de tubería
    // si su escritura (cada 10 ms) se adelantó a la terminación. Ambos
    // desenlaces son legítimos; lo que no puede ocurrir es que el proceso
    // quede inmanejable tras el fallo.
    if process.is_running().expect("consulta de vida del auxiliar") {
        let code = terminar_forzoso_proceso(&process);
        assert_eq!(
            code, TERMINATE_EXIT_CODE,
            "la terminación forzada del hijo vivo debe surtir efecto"
        );
    } else {
        process
            .wait(WAIT)
            .expect("espera nativa")
            .expect("el auxiliar ya extinguido debe exponer su código de salida");
    }
}

/// 11. Fallo inyectado del **segundo** lector: el lector de stdout ya
/// lanzado se cancela y une **antes** de devolver el error (join acotado),
/// de modo que no queda ningún lector activo: el auxiliar sigue emitiendo
/// una línea cada 10 ms, pero el buffer deja de crecer tras el fallo.
#[test]
fn second_reader_thread_failure_joins_the_first_reader() {
    let buffer = Arc::new(Mutex::new(LogBuffer::new()));
    let SpawnedProcess { process, pipes } =
        lanzar_auxiliar_sin_lectores(native::MODE_SLOW, &["3000"]);
    set_fail_point(FailPoint::ReaderThreadSecond);
    let result = start_capture(pipes, Arc::clone(&buffer), 10, CaptureConfig::default());
    match result {
        Err(_) => {}
        Ok(mut capture) => {
            capture.cancel_and_join_all();
            panic!("el fallo inyectado debía devolver error");
        }
    }
    // Al devolver el error, el lector ya creado había sido cancelado y unido:
    // desde aquí el auxiliar emite sin interrupción y nada puede entrar.
    thread::sleep(Duration::from_millis(200));
    let len_after = buffer.lock().expect("buffer").len();
    thread::sleep(Duration::from_millis(600)); // ≫ final_drain (300 ms)
    assert_eq!(
        buffer.lock().expect("buffer").len(),
        len_after,
        "tras el fallo no puede quedar ningún lector activo"
    );
    // El auxiliar se autosale: al unir al primer lector se cerró el extremo de
    // lectura de stdout y su siguiente escritura (cada 10 ms) rompe la tubería.
    // Que termine sin haberlo nosotros forzados confirma que el join cerró de
    // verdad el conducto (no quedó ningún lector activo que lo poseyera). El
    // PID sigue visible hasta cerrar nuestros handles (zombie), así que se
    // observa la salida sobre el handle propio, no con `wait_pid_gone`.
    process
        .wait(WAIT)
        .expect("espera nativa")
        .expect("el auxiliar debía autosalirse al romperse su stdout tras el join del lector");
}
