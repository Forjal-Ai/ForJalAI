//! Tests del supervisor de procesos (Fase 2.1D.2).
//!
//! Cubren las dieciséis propiedades enumeradas de la fase. Todos los tiempos
//! están acotados con límites explícitos y toda espera tiene un plazo máximo:
//! ningún test puede quedarse bloqueado si una propiedad se rompe.
//!
//! Se reutilizan los ayudantes de los tests nativos (`crate::processes::
//! windows::tests`): el ejecutable de prueba (helper) con modos deterministas
//! controlados por argumentos, la sonda de vida por PID y la barrera de árbol
//! que serializa las pruebas que manipulan el árbol de procesos.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::ManagedLaunch;
use super::ReadinessProbe;
use super::Started;
use super::Supervisor;
use super::SupervisorConfig;
use super::SupervisorError;
use super::SupervisorState;
use super::Turn;
use crate::processes::capture::CaptureConfig;
use crate::processes::windows;
use crate::processes::windows::{FailPoint, set_fail_point};

mod native {
    //! Acceso a los ayudantes de los tests nativos (reutilizados aquí).
    #![allow(unused_imports)]
    pub(crate) use crate::processes::windows::tests::*;
}

use native::MODE_EXIT_AFTER;
use native::MODE_SLEEP;
use native::MODE_SLOW;

/// Espera máxima de cualquier transición del supervisor (el helper de prueba
/// vive como máximo 30 s por diseño).
const WAIT_LIMIT: Duration = Duration::from_secs(30);

/// Espera máxima para que un PID desaparezca del sistema.
const PID_GONE_LIMIT: Duration = Duration::from_secs(15);

/// Configuración rápida para tests: todo por debajo del segundo salvo el
/// tiempo de vida de los procesos del helper.
fn fast_config() -> SupervisorConfig {
    SupervisorConfig {
        ready_timeout: Duration::from_millis(8_000),
        poll_interval: Duration::from_millis(40),
        monitor_interval: Duration::from_millis(80),
        stop_timeout: Duration::from_secs(3),
    }
}

/// Sonda lista que implementa [`ReadinessProbe`] sobre un cierre.
struct FnProbe<F: Fn(u32) -> bool + Send + Sync> {
    f: F,
}

impl<F: Fn(u32) -> bool + Send + Sync + 'static> ReadinessProbe for FnProbe<F> {
    fn is_ready(&self, pid: u32, _job: &crate::processes::JobHandle) -> bool {
        (self.f)(pid)
    }
}

fn fn_probe<F: Fn(u32) -> bool + Send + Sync + 'static>(f: F) -> Arc<dyn ReadinessProbe> {
    Arc::new(FnProbe { f })
}

fn always_true_probe() -> Arc<dyn ReadinessProbe> {
    fn_probe(|_| true)
}

/// Espera a que el supervisor alcance uno de los estados dados, con plazo.
fn wait_state(sup: &Supervisor, states: &[SupervisorState], limit: Duration) -> SupervisorState {
    let deadline = Instant::now() + limit;
    loop {
        let state = sup.status().state;
        if states.contains(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "espera de estado agotada (esperaba {states:?})"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Espera acotada a que se cumpla una condición sobre el estado.
fn wait_until<F: FnMut(&super::SupervisorStatus) -> bool>(
    sup: &Supervisor,
    limit: Duration,
    mut cond: F,
) {
    let deadline = Instant::now() + limit;
    loop {
        if cond(&sup.status()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "condición no alcanzada en {limit:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Espera acotada a que `watchers_alive` llegue a un valor exacto.
fn wait_watchers(shared: &super::Shared, expected: usize, limit: Duration) {
    let deadline = Instant::now() + limit;
    loop {
        let alive = shared.watchers_alive.load(Ordering::Relaxed);
        if alive == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "watchers_alive={alive}, esperaba {expected}, tras {limit:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Test 1: el estado inicial es `Stopped` y todas las métricas están a cero.
#[test]
fn estado_inicial_es_stopped() {
    let sup = Supervisor::new(fast_config());
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Stopped);
    assert_eq!(status.start_requests, 0);
    assert_eq!(status.stop_requests, 0);
    assert_eq!(status.restart_requests, 0);
    assert_eq!(status.ready_count, 0);
    assert_eq!(status.unexpected_terminations, 0);
    assert_eq!(status.generation, 0);
    assert_eq!(status.pid, None);
    assert_eq!(status.exit_code, None);
    assert_eq!(status.uptime_ms, None);
    assert!(status.last_error.is_none());
}

/// Test 2: un arranque válido pasa a `Starting`, no declara listo a un
/// proceso sin servicio, y la parada fuerza la terminación con seguimiento.
#[test]
fn arranque_valido_pasa_a_starting_y_parada_fuerza_terminacion() {
    // La barrera se sostiene porque la prueba consulta el árbol de procesos.
    let _guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-starting");

    let sup = Supervisor::new(fast_config());
    assert_eq!(sup.stopped_ago(), None, "aún no se ha parado ninguno");
    // Proceso vivo pero sin servicio: la sonda siempre responde falso.
    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        fn_probe(|_| false),
    )
    .expect("el arranque debe ser aceptado");

    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Starting);
    assert_eq!(status.generation, 1);
    let pid = status.pid.expect("pid tras el arranque");
    assert_eq!(status.start_requests, 1);
    assert_eq!(
        status.ready_count, 0,
        "el proceso existe pero el servicio no"
    );
    // La consulta de estado no puede bloquearse: devolvió al instante.
    assert_eq!(sup.stopped_ago(), None, "sigue en marcha");

    sup.stop();
    assert!(
        sup.stopped_ago().is_some_and(|ago| ago < WAIT_LIMIT),
        "quien arranque otro sabe que la tarjeta puede estar soltando memoria"
    );
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Stopped);
    assert_eq!(status.stop_requests, 1);
    assert_eq!(status.pid, None);
    assert_eq!(
        status.exit_code,
        Some(windows::TERMINATE_EXIT_CODE),
        "la parada siempre es forzosa (TerminateProcess)"
    );
    assert_eq!(
        status.generation, 2,
        "la parada también avanza la generación"
    );
    assert_eq!(status.unexpected_terminations, 0, "fue una parada pedida");

    // El proceso debe haber desaparecido de verdad del sistema.
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    assert!(!native::probe_alive(pid));
}

/// Test 3: la sonda confirma el servicio con el PID correcto y el estado pasa
/// a `Ready`. Solo entonces cuenta la disponibilidad.
#[test]
fn servicio_disponible_pasa_a_ready() {
    let _dir = native::TestDir::new("sup-ready");
    let sup = Supervisor::new(fast_config());

    // La sonda registra el PID que ve (para verificar que el supervisor le
    // pasa el real, no un valor fijo).
    let seen = Arc::new(AtomicU32::new(0));
    let seen2 = Arc::clone(&seen);
    let probe = fn_probe(move |pid| {
        seen2.store(pid, Ordering::Relaxed);
        true
    });

    sup.start(&native::helper_options(MODE_SLEEP, &["20"]), probe)
        .expect("arranque");

    let state = wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    assert_eq!(state, SupervisorState::Ready);
    let status = sup.status();
    assert_eq!(status.ready_count, 1);
    assert_eq!(status.start_requests, 1);
    assert_eq!(status.generation, 1);
    assert!(status.uptime_ms.is_some());

    // La sonda recibe el PID real del proceso (permite verificar la
    // correspondencia servicio ↔ proceso, no «algo contesta ⇒ listo»).
    assert_eq!(
        seen.load(Ordering::Relaxed),
        status.pid.expect("pid"),
        "la sonda debe recibir el pid del proceso supervisado"
    );

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(
        sup.status().ready_count,
        1,
        "el histórico de Ready se conserva"
    );
}

/// Test 4: lanzamientos concurrentes: solo uno gana; los demás reciben
/// `AlreadyActive` y no se crea ningún segundo proceso ni vigilante.
#[test]
fn lanzamientos_simultaneos_solo_lanza_una_vez() {
    let _dir = native::TestDir::new("sup-duplicado");
    let sup = Arc::new(Supervisor::new(fast_config()));

    let mut handles = Vec::new();
    for _ in 0..6 {
        let sup = Arc::clone(&sup);
        handles.push(thread::spawn(move || {
            sup.start(
                &native::helper_options(MODE_SLEEP, &["20"]),
                always_true_probe(),
            )
        }));
    }
    let resultados: Vec<Result<(), SupervisorError>> =
        handles.into_iter().map(|h| h.join().unwrap()).collect();
    let ganadores = resultados.iter().filter(|r| r.is_ok()).count();
    assert_eq!(ganadores, 1, "exactamente un arranque debe tener éxito");
    for err in resultados.iter().filter_map(|r| r.as_ref().err()) {
        assert_eq!(
            err,
            &SupervisorError::AlreadyActive,
            "el rechazo debe ser tipado"
        );
        assert_eq!(err.code(), "alreadyActive");
    }

    let status = sup.status();
    assert_eq!(status.start_requests, 1, "los rechazados no cuentan");
    assert_eq!(status.generation, 1, "solo se creó una generación");
    assert!(
        matches!(
            status.state,
            SupervisorState::Starting | SupervisorState::Ready
        ),
        "hubo una doble reserva: {:?}",
        status.state
    );
    // Un solo vigilante para un solo proceso (el contador lo mantienen los
    // propios hilos: se espera acotadamente a que el ganador publique).
    wait_watchers(&sup.shared, 1, WAIT_LIMIT);

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    wait_watchers(&sup.shared, 0, WAIT_LIMIT);
}

/// Test 5: una parada durante `Starting` cancela el arranque y termina el
/// proceso ya creado.
#[test]
fn parada_durante_arranque_cancela_y_termina() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-cancel");
    let sup = Supervisor::new(fast_config());

    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("arranque");
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Starting);
    let pid = status.pid.expect("pid");

    sup.stop();
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Stopped);
    assert_eq!(status.stop_requests, 1);
    assert_eq!(status.exit_code, Some(windows::TERMINATE_EXIT_CODE));
    assert_eq!(
        status.generation, 2,
        "la parada invalida la generación en curso"
    );

    // Tanto si el vigilante llegó a publicar Ready como si no, el proceso debe
    // morir: la parada es forzosa.
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    assert!(!native::probe_alive(pid));

    // La parada es idempotente: desde `Stopped` no vuelve a hacer nada.
    sup.stop();
    assert_eq!(sup.status().stop_requests, 1);
    let _ = &guard;
}

/// Test 6: reinicio controlado reemplaza el proceso y avanza la generación.
#[test]
fn reinicio_controlado_es_secuenciado() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-reinicio");
    let sup = Supervisor::new(fast_config());

    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("arranque 1");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let pid1 = sup.status().pid.expect("pid 1");

    sup.restart(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("reinicio");
    let status = sup.status();
    assert!(
        matches!(
            status.state,
            SupervisorState::Starting | SupervisorState::Ready
        ),
        "tras el reinicio el supervisor está relanzando ({})",
        format!("{:?}", status.state)
    );
    assert_eq!(status.restart_requests, 1);
    assert_eq!(
        status.generation, 3,
        "el reinicio avanza la generación dos veces: parada (→2) y arranque (→3)"
    );
    assert_eq!(
        status.start_requests, 2,
        "el reinicio incluyó un arranque nuevo"
    );
    let pid2 = status.pid.expect("pid 2");
    assert_ne!(pid1, pid2, "el reinicio lanza un proceso distinto");

    // El proceso anterior debe haber desaparecido (terminación forzosa).
    assert!(native::wait_pid_gone(pid1, PID_GONE_LIMIT));

    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let status = sup.status();
    assert_eq!(status.generation, 3);
    assert_eq!(status.pid, Some(pid2));
    assert_eq!(
        status.ready_count, 2,
        "el reinicio volvió a verificar el servicio"
    );

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(native::wait_pid_gone(pid2, PID_GONE_LIMIT));
    let _ = &guard;
}

/// Test 7: un ejecutable inexistente se registra como error sin dejar estados
/// ni procesos colgados.
#[test]
fn ejecutable_inexistente_no_deja_estado_colgado() {
    let _dir = native::TestDir::new("sup-inexistente");
    let mut opts = native::helper_options(MODE_SLEEP, &["1"]);
    opts.program = std::env::temp_dir().join("law-no-existe-21d2.exe");

    let sup = Supervisor::new(fast_config());
    let err = sup
        .start(&opts, always_true_probe())
        .expect_err("debe fallar el arranque");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    assert_eq!(err.code(), "spawnFailed");

    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    let status = sup.status();
    assert_eq!(status.pid, None, "sin proceso asociado");
    assert!(
        status.last_error.is_some(),
        "el fallo debe quedar registrado"
    );
    assert_eq!(status.start_requests, 1);
    assert_eq!(status.ready_count, 0);
    assert_eq!(status.unexpected_terminations, 0);

    // Tras el fallo, el estado sigue siendo consultable al instante y la
    // recuperación requiere una petición explícita (nunca automática).
    let _ = sup.status();
    sup.stop(); // cierra el ciclo Error → Stopped sin tocar nada más
    assert_eq!(sup.status().state, SupervisorState::Stopped);
}

/// Test 8: si el Job Object no puede crearse o el proceso no puede asignarse,
/// el arranque se rechaza y no queda ningún proceso propio vivo.
#[test]
fn fallo_job_object_rechaza_arranque_sin_dejar_restos() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-fallojob");
    let sup = Supervisor::new(fast_config());

    // Opciones construidas antes de inyectar: el sondeo de anidado corre en
    // su propio hilo, pero preferimos no arriesgar el orden.
    let opts = native::helper_options(MODE_SLEEP, &["20"]);

    // Caso A: el job no puede crearse. Inyección local al hilo: `start` lanza
    // en el hilo llamante y el punto de fallo se consume en ese mismo `spawn`.
    set_fail_point(FailPoint::JobCreate);
    let err = sup
        .start(&opts, always_true_probe())
        .expect_err("sin job no hay arranque seguro");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    assert_eq!(sup.status().pid, None);

    // Caso B: el proceso se creó (suspendido) pero no pudo asignarse al job:
    // la capa nativa debe rechazar el arranque y terminar al candidato. Aquí
    // solo comprobamos el rechazo y la recuperación; la limpieza del
    // candidato la verifican por separado los tests nativos de 2.1D.1.
    set_fail_point(FailPoint::JobAssign);
    let err = sup
        .start(&opts, always_true_probe())
        .expect_err("sin asignación al job no hay arranque seguro");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    let status = sup.status();
    assert_eq!(status.pid, None, "sin proceso asociado tras el rechazo");
    assert!(status.last_error.is_some());
    assert_eq!(
        status.start_requests, 2,
        "los dos intentos quedaron contados"
    );
    // Sin alternativas: el supervisor no lanzó vigilante para procesos sin job.
    assert_eq!(sup.shared.watchers_alive.load(Ordering::Relaxed), 0);

    // Recuperación explícita: sin el punto de fallo, el arranque funciona.
    sup.start(&opts, always_true_probe())
        .expect("arranque de recuperación");
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Starting);
    assert_eq!(status.generation, 3);
    let pid = status.pid.expect("pid de recuperación");

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    let _ = &guard;
}

/// Test 9: si el servicio nunca responde, la espera caduca con un error
/// claro y el proceso lanzado se termina, no queda suelto.
#[test]
fn servicio_no_disponible_caduca_y_termina_el_proceso() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-caduca");
    let mut config = fast_config();
    config.ready_timeout = Duration::from_millis(300);
    let sup = Supervisor::new(config);

    // La sonda captura el PID real: tras la caducidad el status ya no lo
    // muestra, pero debemos poder seguir la pista del proceso terminado.
    let seen = Arc::new(AtomicU32::new(0));
    let seen2 = Arc::clone(&seen);

    // Proceso vivo pero «sordo»: nunca hay servicio, aunque el proceso exista.
    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        fn_probe(move |pid| {
            seen2.store(pid, Ordering::Relaxed);
            false
        }),
    )
    .expect("lanzamiento aceptado");
    assert_eq!(sup.status().state, SupervisorState::Starting);

    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    let status = sup.status();
    assert!(
        status
            .last_error
            .as_ref()
            .is_some_and(|e| e.has("supervisor.last.notReady")),
        "el error debe describir la caducidad: {:?}",
        status.last_error
    );
    assert_eq!(status.ready_count, 0);
    assert_eq!(status.pid, None, "el recurso se libera al fallar");
    assert_eq!(
        status.unexpected_terminations, 0,
        "la terminación la provocó el supervisor, no fue espontánea"
    );

    // El código de salida se registra justo después de terminar al proceso.
    wait_until(&sup, WAIT_LIMIT, |s| s.exit_code.is_some());
    let status = sup.status();
    assert_eq!(status.exit_code, Some(windows::TERMINATE_EXIT_CODE));

    // Y el proceso debe haber desaparecido de verdad.
    let pid = seen.load(Ordering::Relaxed);
    assert_ne!(pid, 0, "la sonda debió ver el pid real");
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    let _ = &guard;
}

/// Test 10: una terminación espontánea mientras está listo se detecta y
/// registra con el código de salida real.
#[test]
fn terminacion_inesperada_se_detecta_y_registra() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-inesperada");
    let sup = Supervisor::new(fast_config());

    // El helper duerme 1 s y sale con código 23: muere estando disponible.
    sup.start(
        &native::helper_options(MODE_EXIT_AFTER, &["1", "23"]),
        always_true_probe(),
    )
    .expect("arranque");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let pid = sup.status().pid.expect("pid");

    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    let status = sup.status();
    assert_eq!(status.unexpected_terminations, 1);
    assert!(
        sup.stopped_ago().is_some_and(|ago| ago < WAIT_LIMIT),
        "caerse solo también deja la tarjeta soltando memoria"
    );
    assert_eq!(status.exit_code, Some(23), "el código real del helper");
    assert_eq!(status.pid, None);
    assert!(status.last_error.is_some());
    assert!(status.uptime_ms.is_some());
    assert_eq!(
        status.generation, 1,
        "la detección no cambia la generación del proceso muerto"
    );

    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));

    // Ningún reinicio automático: tras el aviso, el supervisor espera.
    thread::sleep(Duration::from_millis(400));
    assert_eq!(sup.status().state, SupervisorState::Error);
    assert_eq!(sup.status().start_requests, 1);

    // `stop` desde `Error` solo cierra el ciclo (no hay nada que matar).
    sup.stop();
    assert_eq!(sup.status().state, SupervisorState::Stopped);
    assert_eq!(sup.status().exit_code, Some(23), "cierra el ciclo");
    let _ = &guard;
}

/// Test 11: el código de salida queda registrado tanto en la terminación
/// espontánea como en la parada pedida.
#[test]
fn codigo_salida_se_registra_en_ambas_vias() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-codigos");
    let sup = Supervisor::new(fast_config());

    // Vía espontánea: código 42.
    sup.start(
        &native::helper_options(MODE_EXIT_AFTER, &["1", "42"]),
        always_true_probe(),
    )
    .expect("arranque 1");
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    assert_eq!(sup.status().exit_code, Some(42));

    // Vía parada pedida: el código de terminación forzosa.
    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("arranque 2");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let pid2 = sup.status().pid.expect("pid 2");
    sup.stop();
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Stopped);
    assert_eq!(status.exit_code, Some(windows::TERMINATE_EXIT_CODE));
    assert_eq!(
        status.unexpected_terminations, 1,
        "solo la primera fue espontánea"
    );
    assert!(native::wait_pid_gone(pid2, PID_GONE_LIMIT));
    let _ = &guard;
}

/// Test 12: varias paradas y lecturas concurrentes: no hay estados
/// intermedios corruptos, no hay bloqueos y el resultado final es coherente.
#[test]
fn parada_concurrente_con_lecturas_es_coherente() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-concurrente");
    let sup = Arc::new(Supervisor::new(fast_config()));

    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("arranque");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let pid = sup.status().pid.expect("pid");

    // Cuatro lecturas intensas (la consulta jamás debe bloquearse) y tres
    // paradas concurrentes (solo la primera toma el proceso; las demás son
    // no-op rápidos).
    let mut handles = Vec::new();
    for _ in 0..4 {
        let sup = Arc::clone(&sup);
        handles.push(thread::spawn(move || -> usize {
            let mut consultadas = 0usize;
            let started = Instant::now();
            while consultadas < 200 && started.elapsed() < Duration::from_secs(5) {
                let _ = sup.status();
                consultadas += 1;
            }
            consultadas
        }));
    }
    for _ in 0..3 {
        let sup = Arc::clone(&sup);
        handles.push(thread::spawn(move || -> usize {
            let started = Instant::now();
            sup.stop();
            // Toda parada es acotada (terminate 5 s + recogida del código).
            assert!(
                started.elapsed() < Duration::from_secs(12),
                "parada sin plazo duro"
            );
            0
        }));
    }
    let resultados: Vec<usize> = handles
        .into_iter()
        .map(|h| h.join().unwrap_or(usize::MAX))
        .collect();
    let lectoras = &resultados[..4];
    assert!(
        lectoras.iter().all(|n| *n >= 1),
        "cada lectora debió consultar el estado"
    );

    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Stopped);
    assert_eq!(status.pid, None);
    assert!(
        (1..=3).contains(&status.stop_requests),
        "paradas contadas sin duplicar trabajo: {}",
        status.stop_requests
    );
    assert_eq!(
        status.ready_count, 1,
        "el servicio solo estuvo listo una vez"
    );
    assert_eq!(status.unexpected_terminations, 0);
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    wait_watchers(&sup.shared, 0, WAIT_LIMIT);
    let _ = &guard;
}

/// Test 13: una sonda lenta de una generación descartada no puede afectar a
/// la ejecución actual: el evento viejo se descarta.
#[test]
fn eventos_de_generacion_antigua_se_descartan() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-viejos");
    let sup = Supervisor::new(fast_config());

    // Generación 1: sonda que tarda 700 ms en decir «listo».
    let lenta = fn_probe(|_| {
        thread::sleep(Duration::from_millis(700));
        true
    });
    sup.start(&native::helper_options(MODE_SLEEP, &["20"]), lenta)
        .expect("arranque 1");
    let pid1 = sup.status().pid.expect("pid 1");

    // Parada inmediata y relanzamiento: la sonda vieja todavía está «en vuelo»
    // cuando la generación 3 ya está viva.
    sup.stop();
    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("arranque 2");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);

    // Dejanos pasar el retardo de la sonda vieja para que su `true` tardío
    // colisione con la generación nueva.
    thread::sleep(Duration::from_millis(900));
    let status = sup.status();
    assert_eq!(
        status.state,
        SupervisorState::Ready,
        "el true viejo no debe tocar nada"
    );
    assert_eq!(
        status.generation, 3,
        "generación 1 (arranque) + 2 (parada) + 3 (arranque)"
    );
    assert_eq!(status.ready_count, 1, "solo la generación 3 llegó a Ready");
    assert_eq!(
        status.exit_code, None,
        "el true viejo no debe registrar salidas"
    );
    assert_eq!(status.pid, Some(sup.status().pid.expect("pid 2")));
    assert_ne!(status.pid, Some(pid1));

    // El vigilante viejo ya habría terminado; solo queda vivo el de la
    // generación 3 (el vigilante de la parada no existe: `stop` es síncrono).
    wait_watchers(&sup.shared, 1, WAIT_LIMIT);

    assert!(native::wait_pid_gone(pid1, PID_GONE_LIMIT));
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    let _ = &guard;
}

/// Test 14: tras un `Error` el supervisor no reinicia solo; la recuperación
/// llega solo por petición explícita del usuario.
#[test]
fn tras_error_no_hay_reinicio_automatico() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-recuperacion");
    let sup = Supervisor::new(fast_config());
    let opts = native::helper_options(MODE_SLEEP, &["20"]);

    set_fail_point(FailPoint::JobCreate);
    let err = sup
        .start(&opts, always_true_probe())
        .expect_err("el fallo inyectado debe rechazarse");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);

    // Espaciamos: si existiera cualquier reintento automático, aparecería un
    // segundo arranque o un proceso vivo en este intervalo.
    thread::sleep(Duration::from_millis(600));
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Error);
    assert_eq!(status.pid, None);
    assert_eq!(status.start_requests, 1, "ningún arranque automático");
    assert_eq!(sup.shared.watchers_alive.load(Ordering::Relaxed), 0);

    // La recuperación es la petición explícita del usuario.
    sup.start(&opts, always_true_probe())
        .expect("arranque manual de recuperación");
    assert_eq!(sup.status().generation, 2);
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    assert_eq!(sup.status().ready_count, 1);
    let pid = sup.status().pid.expect("pid");

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    let _ = &guard;
}

// ---------------------------------------------------------------------------
// Arranques con repuesto: probar una versión nueva de un motor sin que se note
// ---------------------------------------------------------------------------

/// Arranca con repuesto un motor que se cae nada más nacer, y espera a que se sepa.
fn fails_with_spare(sup: &Supervisor) -> u64 {
    sup.start_in_turn(
        &native::helper_options(MODE_EXIT_AFTER, &["0", "23"]),
        fn_probe(|_| false),
        CaptureConfig::default(),
        Some(launch("modelo")),
        Turn::WithSpare,
    )
    .expect("el arranque se acepta");
    let generation = sup.last_run_generation();
    wait_started(sup, generation, Started::Failed);
    generation
}

fn launch(profile_id: &str) -> ManagedLaunch {
    ManagedLaunch {
        profile_id: profile_id.to_string(),
        port: 8097,
    }
}

fn wait_started(sup: &Supervisor, generation: u64, expected: Started) {
    let deadline = Instant::now() + WAIT_LIMIT;
    while sup.started(generation) != expected {
        assert!(Instant::now() < deadline, "no llega a {expected:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn start_instead(sup: &Supervisor, failed: u64) -> Result<(), SupervisorError> {
    sup.start_in_turn(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
        CaptureConfig::default(),
        Some(launch("modelo")),
        Turn::Instead(failed),
    )
}

/// Quien mira el estado (la interfaz deja de mirar en cuanto ve un fallo) solo ve que sigue
/// arrancando, hasta que se decide.
#[test]
fn con_repuesto_no_se_ve_un_fallo_que_no_es_el_final() {
    let _guard = native::tree_guard();
    let sup = Supervisor::new(fast_config());
    let generation = fails_with_spare(&sup);
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Starting);
    assert_eq!((status.last_error, status.exit_code), (None, None));
    assert_eq!(status.run_label.as_deref(), Some("modelo"));
    assert_eq!(status.pid, None);

    // Sin repuesto que valga, el fallo es ese.
    sup.no_spare(generation);
    let status = sup.status();
    assert_eq!(status.state, SupervisorState::Error);
    assert_eq!(status.exit_code, Some(23));
    assert!(status.last_error.is_some());
    assert_eq!(sup.started(generation), Started::Failed);
}

#[test]
fn el_repuesto_arranca_en_su_lugar() {
    let _guard = native::tree_guard();
    let sup = Supervisor::new(fast_config());
    let failed = fails_with_spare(&sup);
    start_instead(&sup, failed).expect("arranca");
    let generation = sup.last_run_generation();
    assert_eq!(generation, failed + 1);
    wait_started(&sup, generation, Started::Ready);
    assert_eq!(sup.started(failed), Started::Gone);
    assert_eq!(sup.status().state, SupervisorState::Ready);
    assert_eq!(sup.running_program(), Some(native::helper_exe()));

    // Es el último: si se cae, se ve. Y no vale para otra vez.
    assert!(matches!(
        start_instead(&sup, failed),
        Err(SupervisorError::StoppedDuringStart)
    ));
    assert_eq!(sup.last_run_generation(), generation);
    sup.stop();
    assert_eq!(sup.running_program(), None);
}

/// Lo que haga el usuario mientras tanto manda: parar, o cargar otro modelo.
#[test]
fn si_el_usuario_hace_otra_cosa_el_repuesto_no_arranca() {
    let _guard = native::tree_guard();
    let sup = Supervisor::new(fast_config());
    let failed = fails_with_spare(&sup);
    sup.stop();
    assert_eq!(sup.status().state, SupervisorState::Stopped);
    assert_eq!(sup.started(failed), Started::Gone);
    assert!(matches!(
        start_instead(&sup, failed),
        Err(SupervisorError::StoppedDuringStart)
    ));
    assert_eq!(sup.status().state, SupervisorState::Stopped);

    let failed = fails_with_spare(&sup);
    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("otro modelo");
    let other = sup.last_run_generation();
    assert!(start_instead(&sup, failed).is_err());
    wait_started(&sup, other, Started::Ready);
    sup.stop();

    // El otro modelo puede ser también una prueba: soltar la de antes no toca a la de ahora.
    let (before, now) = (fails_with_spare(&sup), fails_with_spare(&sup));
    sup.no_spare(before);
    assert_eq!(sup.status().state, SupervisorState::Starting);
    sup.no_spare(now);
    assert_eq!(sup.status().state, SupervisorState::Error);
}

/// Con el motor ya listo, el repuesto no pinta nada: si se cae después, se dice.
#[test]
fn el_repuesto_es_solo_para_el_arranque() {
    let _guard = native::tree_guard();
    let sup = Supervisor::new(fast_config());
    sup.start_in_turn(
        &native::helper_options(MODE_EXIT_AFTER, &["1", "23"]),
        always_true_probe(),
        CaptureConfig::default(),
        Some(launch("modelo")),
        Turn::WithSpare,
    )
    .expect("arranca");
    let generation = sup.last_run_generation();
    assert_eq!(sup.started(generation + 1), Started::Gone);
    wait_started(&sup, generation, Started::Ready);
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    assert_eq!(sup.status().exit_code, Some(23));
    assert!(start_instead(&sup, generation).is_err());
}

/// Tampoco si no llega ni a crearse el proceso.
#[test]
fn con_repuesto_tampoco_se_ve_que_no_se_pudo_crear() {
    let _guard = native::tree_guard();
    let sup = Supervisor::new(fast_config());
    set_fail_point(FailPoint::JobCreate);
    let error = sup.start_in_turn(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
        CaptureConfig::default(),
        Some(launch("modelo")),
        Turn::WithSpare,
    );
    assert!(matches!(error, Err(SupervisorError::SpawnFailed(_))));
    let failed = sup.last_run_generation();
    assert_eq!(sup.started(failed), Started::Failed);
    assert_eq!(sup.status().state, SupervisorState::Starting);
    start_instead(&sup, failed).expect("arranca");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    sup.stop();
}

/// Test 15: al destruirse el supervisor se termina el proceso gestionado y
/// sus vigilantes se retiran solos (plazo acotado).
#[test]
fn destruccion_del_supervisor_termina_el_proceso() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-drop");
    let sup = Supervisor::new(fast_config());

    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("arranque");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let pid = sup.status().pid.expect("pid");
    let shared = Arc::clone(&sup.shared);

    // Sin parar manualmente: solo soltar el supervisor.
    drop(sup);

    assert!(
        native::wait_pid_gone(pid, PID_GONE_LIMIT),
        "el Drop debe terminar al proceso gestionado"
    );
    // El vigilante sale por sus propios medios (esperas en trozos de 25 ms)
    // y sin necesidad de ningún join: el contador vuelve a cero acotado.
    wait_watchers(&shared, 0, Duration::from_secs(5));
    assert!(!native::probe_alive(pid));
    let _ = &guard;
}

/// Test 16: el supervisor solo gestiona procesos propios; un proceso externo
/// (lanzado fuera de él) permanece vivo e intacto durante todo el ciclo.
#[test]
fn procesos_externos_no_se_ven_afectados() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-externo");

    // Proceso externo lanzado con `std::process::Command`, ajeno al job del
    // supervisor (misma técnica que usa la capa nativa en sus propias pruebas).
    let mut child = std::process::Command::new(native::helper_exe())
        .args(["--ignored", "--exact", native::HELPER, MODE_SLEEP, "12"])
        .spawn()
        .expect("lanzar el auxiliar externo");
    let pid_ext = child.id();
    assert!(native::probe_alive(pid_ext), "el externo debe estar vivo");

    let sup = Supervisor::new(fast_config());
    sup.start(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("arranque");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    assert!(
        native::probe_alive(pid_ext),
        "el arranque no toca al externo"
    );

    sup.restart(
        &native::helper_options(MODE_SLEEP, &["20"]),
        always_true_probe(),
    )
    .expect("reinicio");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    assert!(
        native::probe_alive(pid_ext),
        "el reinicio no toca al externo"
    );

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(native::probe_alive(pid_ext), "la parada no toca al externo");

    drop(sup);
    assert!(native::probe_alive(pid_ext), "el Drop no toca al externo");

    // Recogemos el externo nosotros: termina solo tras su siesta (≤ 30 s).
    let estado = child.wait().expect("esperar al externo");
    assert_eq!(
        estado.code(),
        Some(0),
        "el auxiliar externo termina por sí solo"
    );
    let _ = &guard;
}

// ------------------------------------------- tests 17-22: captura (Fase 2.1D.3D.2)

use crate::processes::{LogQuery, LogSource};

/// Mensajes de marca `OUT######` publicados para una generación concreta. El
/// auxiliar reutiliza el binario de pruebas, así que libtest también vierte
/// ruido en stdout del hijo: las marcas se filtran por prefijo (limitación
/// documentada en los tests nativos de captura).
fn marcas_stdout(sup: &Supervisor, generacion: u64) -> Vec<String> {
    let consulta = LogQuery {
        generation: Some(generacion),
        limit: 10_000,
        ..LogQuery::default()
    };
    sup.log_buffer()
        .lock()
        .expect("buffer sin envenenar")
        .query(&consulta)
        .iter()
        .filter(|r| r.message.starts_with("OUT"))
        .map(|r| r.message.clone())
        .collect()
}

/// Espera acotada a que el buffer del supervisor tenga algún registro.
fn espera_registros(sup: &Supervisor, limite: Duration) {
    let deadline = Instant::now() + limite;
    loop {
        if sup.log_buffer().lock().expect("buffer").len() > 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "el supervisor nunca publicó ningún registro"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Espera acotada a que la generación dada tenga al menos una marca de
/// stdout: el enlace proceso → lector → buffer debe verse sin intervención.
fn espera_marcas(sup: &Supervisor, generacion: u64) -> Vec<String> {
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        let marcas = marcas_stdout(sup, generacion);
        if !marcas.is_empty() {
            return marcas;
        }
        assert!(
            Instant::now() < deadline,
            "los lectores nunca publicaron registros de la ejecución {generacion}"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Test 17: ciclo nominal con captura — arranque, publicación de líneas
/// reales en el buffer, parada limpia (proceso muerto, drenajes cerrados y
/// vigilantes retirados).
#[test]
fn arranque_concaptura_publica_y_parada_deja_todo_limpio() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-cap-parada");
    let sup = Supervisor::new(fast_config());

    // zslow: una marca cada 10 ms, vivo durante toda la prueba.
    sup.start_captured(
        &native::helper_options(MODE_SLOW, &["1500"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let generacion = sup.status().generation;
    let pid = sup.status().pid.expect("pid");

    let marcas = espera_marcas(&sup, generacion);
    assert_eq!(
        marcas[0], "OUT000001",
        "la primera línea física debe publicarse íntegra"
    );

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(sup.status().exit_code, Some(windows::TERMINATE_EXIT_CODE));
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    // La parada es síncrona con el drenaje: al volver, ningún lector en vuelo.
    assert_eq!(
        sup.capture_drains_in_flight(),
        0,
        "stop() debe dejar los drenajes terminados"
    );
    wait_watchers(&sup.shared, 0, Duration::from_secs(5));
    // Nadie escribe tras la parada: el tamaño del buffer es estable.
    let tras = sup.log_buffer().lock().expect("buffer").len();
    thread::sleep(Duration::from_millis(150));
    assert_eq!(
        sup.log_buffer().lock().expect("buffer").len(),
        tras,
        "los lectores ya no existen: el buffer no puede crecer"
    );
    let _ = &guard;
}

/// Test 18: parada durante emisión intensiva sostenida (ambos canales muy por
/// encima del búfer del conducto). La parada no puede bloquearse ni dejar
/// hilos: los lectores se cancelan de forma cooperativa y su join es acotado.
#[test]
fn parada_concaptura_bajo_emision_intensiva_es_acotada() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-cap-bulk");
    let sup = Supervisor::new(fast_config());

    // zbulk: 30 000 líneas de 10 bytes por canal en dos hilos escritores.
    sup.start_captured(
        &native::helper_options(native::MODE_BULK, &["30000"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque con captura bajo carga");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let generacion = sup.status().generation;
    let pid = sup.status().pid.expect("pid");
    assert!(!espera_marcas(&sup, generacion).is_empty());

    let inicio = Instant::now();
    sup.stop();
    let duracion = inicio.elapsed();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(
        duracion < Duration::from_secs(15),
        "la parada bajo emisión intensiva se alargó: {duracion:?}"
    );
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    assert_eq!(sup.capture_drains_in_flight(), 0);
    wait_watchers(&sup.shared, 0, Duration::from_secs(5));
    let _ = &guard;
}

/// Test 19: muerte espontánea con captura en marcha — el vigilante publica
/// `Error` con el código real, drena los lectores sin dejar hilos, conserva
/// los registros y permite un reinicio explícito.
#[test]
fn muerte_espontanea_concaptura_drena_y_permite_reinicio() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-cap-muerte");
    let sup = Supervisor::new(fast_config());

    // zexitafter: vivo y emitiendo... no: duerme 2 s y sale con 9.
    sup.start_captured(
        &native::helper_options(MODE_EXIT_AFTER, &["2", "9"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let pid = sup.status().pid.expect("pid");
    // El ruido de libtest del auxiliar llega al buffer nada más lanzarlo: con
    // él verificamos que los registros sobreviven a la muerte (2.1D.3D.1 ya
    // cubre la integridad del contenido, aquí solo la persistencia).
    espera_registros(&sup, Duration::from_secs(5));

    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    let status = sup.status();
    assert_eq!(status.unexpected_terminations, 1);
    assert_eq!(status.exit_code, Some(9), "el código real del helper");
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    // Al detectar la muerte, el vigilante publica `Error` y drena después; el
    // fin del drenaje es observable y acotado.
    let deadline = Instant::now() + Duration::from_secs(5);
    while sup.capture_drains_in_flight() > 0 {
        assert!(
            Instant::now() < deadline,
            "drenajes de lectores pendientes tras la muerte espontánea"
        );
        thread::sleep(Duration::from_millis(20));
    }
    wait_watchers(&sup.shared, 0, Duration::from_secs(5));
    // Los registros publicados por la ejecución muerta siguen consultables.
    assert!(
        sup.log_buffer().lock().expect("buffer").len() > 0,
        "el buffer del supervisor sobrevive a la ejecución terminada"
    );

    // Recuperación explícita con captura: una nueva generación vive y publica.
    sup.restart_captured(
        &native::helper_options(MODE_SLOW, &["1500"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("reinicio con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let gen2 = sup.status().generation;
    assert!(!espera_marcas(&sup, gen2).is_empty());
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(sup.capture_drains_in_flight(), 0);
    let _ = &guard;
}

/// Test 20: dos ejecuciones con captura separadas por un reinicio — cada una
/// publica con su generación reservada y ambas conviven en el buffer sin
/// mezclarse.
#[test]
fn reinicio_concaptura_usa_generaciones_distintas() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-cap-gen");
    let sup = Supervisor::new(fast_config());

    sup.start_captured(
        &native::helper_options(MODE_SLOW, &["1500"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque 1 con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let gen1 = sup.status().generation;
    let pid1 = sup.status().pid.expect("pid 1");
    assert!(!espera_marcas(&sup, gen1).is_empty());

    sup.restart_captured(
        &native::helper_options(MODE_SLOW, &["1500"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("reinicio con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let gen2 = sup.status().generation;
    let pid2 = sup.status().pid.expect("pid 2");
    assert_ne!(gen1, gen2, "la segunda ejecución reserva otra generación");
    assert_ne!(pid1, pid2, "el reinicio lanza un proceso nuevo");
    assert!(native::wait_pid_gone(pid1, PID_GONE_LIMIT));
    assert!(!espera_marcas(&sup, gen2).is_empty());

    // Ninguna consulta devuelve marcas de la otra generación.
    let consulta_gen2 = LogQuery {
        generation: Some(gen2),
        limit: 10_000,
        ..LogQuery::default()
    };
    let solo_gen2 = sup
        .log_buffer()
        .lock()
        .expect("buffer")
        .query(&consulta_gen2);
    assert!(
        solo_gen2.iter().all(|r| r.generation == gen2),
        "la consulta por generación no puede mezclar ejecuciones"
    );

    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(native::wait_pid_gone(pid2, PID_GONE_LIMIT));
    assert_eq!(sup.capture_drains_in_flight(), 0);
    let _ = &guard;
}

/// Test 21: arranque con captura rechazado por la capa nativa (ejecutable
/// inexistente) — el fallo se publica, no hay lectores ni drenajes pendientes,
/// y el supervisor se recupera con un arranque válido.
#[test]
fn fallo_de_arranque_concaptura_no_deja_drenajes() {
    let _dir = native::TestDir::new("sup-cap-fallo");
    let mut opts = native::helper_options(MODE_SLEEP, &["1"]);
    opts.program = std::env::temp_dir().join("law-no-existe-21d2d.exe");

    let sup = Supervisor::new(fast_config());
    let err = sup
        .start_captured(&opts, always_true_probe(), CaptureConfig::default())
        .expect_err("el ejecutable no existe");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));

    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    assert_eq!(sup.status().pid, None);
    assert!(sup.status().last_error.is_some());
    // El proceso nunca existió: los lectores ni llegaron a crearse.
    assert_eq!(sup.capture_drains_in_flight(), 0);
    assert_eq!(sup.shared.watchers_alive.load(Ordering::Relaxed), 0);
    assert_eq!(sup.log_buffer().lock().expect("buffer").len(), 0);

    // Recuperación explícita con un auxiliar válido.
    let opts_ok = native::helper_options(MODE_SLOW, &["1500"]);
    sup.start_captured(&opts_ok, always_true_probe(), CaptureConfig::default())
        .expect("arranque de recuperación con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let generacion = sup.status().generation;
    assert!(!espera_marcas(&sup, generacion).is_empty());
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(sup.capture_drains_in_flight(), 0);
}

/// Test 22: inyección de fallos nativos tras crear el proceso (job no
/// creable / no asignable) con captura pedida — el arranque se rechaza, la
/// capa nativa termina al candidato y no queda ningún lector ni drenaje.
#[test]
fn fallo_de_job_concaptura_no_deja_procesos_ni_drenajes() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-cap-fallojob");
    let sup = Supervisor::new(fast_config());
    let opts = native::helper_options(MODE_SLEEP, &["20"]);

    // Caso A: el Job Object no puede crearse (el proceso candidato, si
    // existiera, lo termina la capa nativa antes de devolver el error).
    set_fail_point(FailPoint::JobCreate);
    let err = sup
        .start_captured(&opts, always_true_probe(), CaptureConfig::default())
        .expect_err("sin job no hay arranque seguro");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    assert_eq!(sup.capture_drains_in_flight(), 0);
    assert_eq!(sup.shared.watchers_alive.load(Ordering::Relaxed), 0);
    assert_eq!(sup.status().pid, None);

    // Caso B: proceso creado (suspendido) pero no asignable al job: se rechaza
    // y se termina al candidato antes de crear ningún lector.
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    set_fail_point(FailPoint::JobAssign);
    let err = sup
        .start_captured(&opts, always_true_probe(), CaptureConfig::default())
        .expect_err("sin asignación al job no hay arranque seguro");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    assert_eq!(
        sup.status().pid,
        None,
        "sin proceso asociado tras el rechazo"
    );
    assert_eq!(sup.capture_drains_in_flight(), 0);
    assert_eq!(sup.shared.watchers_alive.load(Ordering::Relaxed), 0);

    // Recuperación explícita sin punto de fallo: arranque con captura normal.
    sup.start_captured(&opts, always_true_probe(), CaptureConfig::default())
        .expect("arranque de recuperación");
    let pid = sup.status().pid.expect("pid de recuperación");
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(native::wait_pid_gone(pid, PID_GONE_LIMIT));
    assert_eq!(sup.capture_drains_in_flight(), 0);
    let _ = &guard;
}

/// Test 23: al perderse la última referencia del supervisor con captura en
/// marcha, `Drop` termina al proceso y drena a los lectores: no sobrevive
/// ningún proceso propio ni vigilante.
#[test]
fn drop_concaptura_termina_proceso_y_retira_hilos() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-cap-drop");
    let (pid, shared) = {
        let sup = Supervisor::new(fast_config());
        sup.start_captured(
            &native::helper_options(MODE_SLOW, &["3000"]),
            always_true_probe(),
            CaptureConfig::default(),
        )
        .expect("arranque con captura");
        wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
        let generacion = sup.status().generation;
        assert!(!espera_marcas(&sup, generacion).is_empty());
        let shared = Arc::clone(&sup.shared);
        (sup.status().pid.expect("pid"), shared)
    }; // sin stop explícito: el Drop para, termina y drena los lectores

    assert!(
        native::wait_pid_gone(pid, PID_GONE_LIMIT),
        "el Drop debe terminar al proceso gestionado con captura"
    );
    // El vigilante se retira solo (el `Arc<Shared>` que clonamos mantiene el
    // contador observable mientras viva); sin joins ni esperas perpetuas.
    wait_watchers(&shared, 0, Duration::from_secs(5));
    assert_eq!(shared.captures_in_join.load(Ordering::Relaxed), 0);
    let _ = &guard;
}

// ----------------------------------- tests de endurecimiento (2.1D.3D.4):
// la creación de los hilos vigilante y lectores es fallible; un fallo
// inyectado debe abortar el arranque limpiamente, sin pánico ni restos.

/// Test 23bis: fallo inyectado de creación del **hilo vigilante**: `start`
/// devuelve `SpawnFailed`, el estado queda en `Error` y nada sobrevive: ni
/// proceso gestionado (el hijo ya creado se termina), ni vigilantes, ni
/// drenajes. Recuperación explícita posterior por la vía normal.
#[test]
fn fallo_hilo_vigilante_aborta_arranque_sin_dejar_rastros() {
    let guard = native::tree_guard();
    let dir = native::TestDir::new("sup-fallo-vigilante");
    let pidfile = dir.path().join("hijo.pid");
    let opts = native::helper_options(
        native::MODE_PID_SLEEP,
        &[pidfile.to_str().expect("ruta del auxiliar"), "20"],
    );
    let sup = Supervisor::new(fast_config());
    set_fail_point(FailPoint::WatcherThread);
    let err = sup
        .start(&opts, always_true_probe())
        .expect_err("sin vigilante no hay arranque vigilado");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    let status = sup.status();
    assert_eq!(status.pid, None);
    assert!(
        status
            .last_error
            .expect("error registrado")
            .has("supervisor.last.watcher"),
        "el error debe nombrar el recurso fallido"
    );
    assert_eq!(sup.capture_drains_in_flight(), 0);
    assert_eq!(sup.shared.watchers_alive.load(Ordering::Relaxed), 0);
    // Sin procesos residuales: el hijo publica su PID al arrancar; tras un
    // margen amplio, el fichero no existe (terminado antes) o apunta a un
    // PID ya desaparecido. Un hilo vigilante lanzado «a medias» dejaría
    // aquí un proceso vivo de 20 s → `wait_pid_gone` fallaría.
    thread::sleep(Duration::from_millis(1_000));
    if let Ok(texto) = std::fs::read_to_string(&pidfile) {
        let pid: u32 = texto.trim().parse().expect("el auxiliar escribe su PID");
        assert!(
            native::wait_pid_gone(pid, PID_GONE_LIMIT),
            "un arranque abortado no debe dejar procesos"
        );
    }
    // Recuperación explícita por la vía normal.
    sup.start(
        &native::helper_options(MODE_SLEEP, &["1"]),
        always_true_probe(),
    )
    .expect("arranque de recuperación");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(sup.capture_drains_in_flight(), 0);
    let _ = &guard;
}

/// Test 23ter: fallo inyectado de creación del **primer hilo lector** con
/// captura pedida: `start_captured` devuelve `SpawnFailed`, se termina al
/// recién nacido (sus conductos ya los cerró `start_capture`), el buffer no
/// recibe registro alguno y no quedan vigilantes ni drenajes. Recuperación
/// con captura posterior normal.
#[test]
fn fallo_hilo_lector_concaptura_aborta_arranque_sin_dejar_rastros() {
    let guard = native::tree_guard();
    let dir = native::TestDir::new("sup-fallo-lector");
    let pidfile = dir.path().join("hijo.pid");
    let opts = native::helper_options(
        native::MODE_PID_SLEEP,
        &[pidfile.to_str().expect("ruta del auxiliar"), "20"],
    );
    let sup = Supervisor::new(fast_config());
    set_fail_point(FailPoint::ReaderThread);
    let err = sup
        .start_captured(&opts, always_true_probe(), CaptureConfig::default())
        .expect_err("sin lectores no hay captura posible");
    assert!(matches!(err, SupervisorError::SpawnFailed(_)));
    wait_state(&sup, &[SupervisorState::Error], WAIT_LIMIT);
    let status = sup.status();
    assert_eq!(status.pid, None);
    assert!(
        status
            .last_error
            .expect("error registrado")
            .has("supervisor.last.logReaders"),
        "el error debe nombrar el recurso fallido"
    );
    assert_eq!(sup.capture_drains_in_flight(), 0);
    assert_eq!(sup.shared.watchers_alive.load(Ordering::Relaxed), 0);
    assert_eq!(
        sup.log_buffer().lock().expect("buffer").len(),
        0,
        "una captura fallida no publica registros"
    );
    thread::sleep(Duration::from_millis(1_000));
    if let Ok(texto) = std::fs::read_to_string(&pidfile) {
        let pid: u32 = texto.trim().parse().expect("el auxiliar escribe su PID");
        assert!(
            native::wait_pid_gone(pid, PID_GONE_LIMIT),
            "un arranque abortado no debe dejar procesos"
        );
    }
    // Recuperación con captura: la nueva generación publica marcas.
    let opts_ok = native::helper_options(MODE_SLOW, &["1500"]);
    sup.start_captured(&opts_ok, always_true_probe(), CaptureConfig::default())
        .expect("arranque de recuperación con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let generacion = sup.status().generation;
    assert!(!espera_marcas(&sup, generacion).is_empty());
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(sup.capture_drains_in_flight(), 0);
    let _ = &guard;
}

// ----------------------------------- tests 24-32: diagnóstico a demanda
// sobre registros reales (Fase 2.1D.3D.3)

use super::{Diagnostic, SupervisorDiagnostics};
use crate::processes::{DEFAULT_MAX_RECORDS, DiagnosticCode, DiagnosticsLimits, REDACTION_MARKER};
use native::MODE_DIAG;

/// Secreto y valor redactable que emite `zdiag secret` en claro; ninguna
/// salida del diagnóstico ni del buffer puede contenerlos.
const SECRETO_SK: &str = "sk-abcdefghijklmnopqrstuvwxyz0123";
const SECRETO_CONTRASENA: &str = "MyVerySecretValue1234";

/// Espera a que el supervisor alcance un estado terminal (muerte o parada) y
/// a que los lectores hayan terminado de drenar: al volver, el contenido del
/// buffer es el definitivo y ya puede consultarse sin carreras.
fn espera_terminal_y_drenaje(sup: &Supervisor) {
    wait_state(
        sup,
        &[SupervisorState::Stopped, SupervisorState::Error],
        WAIT_LIMIT,
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while sup.capture_drains_in_flight() > 0 {
        assert!(
            Instant::now() < deadline,
            "los lectores no terminaron de drenar tras la terminación"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Códigos de los hallazgos de un informe, para aserciones legibles.
fn codigos(informe: &SupervisorDiagnostics) -> Vec<DiagnosticCode> {
    informe.findings.iter().map(|f| f.code).collect()
}

/// Hallazgo de un código concreto, si el informe lo contiene.
fn hallazgo<'a>(hallazgos: &'a [Diagnostic], code: DiagnosticCode) -> Option<&'a Diagnostic> {
    hallazgos.iter().find(|f| f.code == code)
}

/// Copia `(sequence, mensaje, truncado)` de los registros de una generación
/// aún presentes en el buffer. Sirve para cruzar las `sequence` que cita un
/// hallazgo con el texto real: el informe de por sí no conserva texto.
fn registros_generacion(sup: &Supervisor, generacion: u64) -> Vec<(u64, String, bool)> {
    let consulta = LogQuery {
        generation: Some(generacion),
        limit: 10_000,
        ..LogQuery::default()
    };
    sup.log_buffer()
        .lock()
        .expect("buffer sin envenenar")
        .query(&consulta)
        .into_iter()
        .map(|r| (r.sequence, r.message, r.truncated))
        .collect()
}

/// Test 24: el diagnóstico sale del proceso real — el auxiliar emite errores
/// tal y como los emite un motor, y el informe cita registros que existen en
/// el buffer y dicen exactamente eso. Nada del informe es inventado.
#[test]
fn diagnostico_desde_proceso_real_cita_evidencia_real() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-real");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(MODE_DIAG, &["basic"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zdiag basic");
    let generacion = sup.status().generation;
    espera_terminal_y_drenaje(&sup);

    let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    assert_eq!(d.generation, generacion);
    assert_eq!(d.records_analyzed, d.records_in_buffer);
    assert!(
        !d.snapshot_capped,
        "una ejecución pequeña no puede cortar la copia"
    );
    assert!(!d.buffer_discontinuity);
    assert_eq!(d.dropped_records, 0);
    // 2 líneas de puerto + 1 de CUDA (el ruido de libtest añade más).
    assert!(
        d.records_analyzed >= 3,
        "registros analizados: {}",
        d.records_analyzed
    );
    let cod = codigos(&d);
    assert!(cod.contains(&DiagnosticCode::PortInUse), "códigos: {cod:?}");
    assert!(
        cod.contains(&DiagnosticCode::CudaInitFailed),
        "códigos: {cod:?}"
    );

    // La evidencia citada vive en el buffer y dice lo que el hallazgo afirma.
    let puerto = hallazgo(&d.findings, DiagnosticCode::PortInUse).expect("hallazgo PORT_IN_USE");
    assert_eq!(puerto.generation, generacion);
    assert!(!puerto.evidence.is_empty());
    let registros = registros_generacion(&sup, generacion);
    for secuencia in &puerto.evidence {
        let (_, mensaje, _) = registros
            .iter()
            .find(|(s, _, _)| s == secuencia)
            .unwrap_or_else(|| panic!("la evidencia {secuencia} no está en el buffer"));
        assert!(
            mensaje.contains("Address already in use"),
            "la evidencia {secuencia} dice: {mensaje}"
        );
    }
    // Explicación legible en español en todo hallazgo.
    for f in &d.findings {
        assert!(
            f.observation.code == "diagnosis.observation.records",
            "observación: {}",
            f.observation
        );
    }
    let _ = &guard;
}

/// Test 25: sin evidencia no hay hallazgos — un registro inocuo no permite
/// inventar problemas; y una generación sin registros devuelve un informe
/// vacío honesto, no un error.
#[test]
fn registros_sin_patron_no_producen_hallazgos() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-limpio");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(native::MODE_ECHO, &["out", "40"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zecho out 40");
    let generacion = sup.status().generation;
    espera_terminal_y_drenaje(&sup);

    let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    assert!(
        d.records_analyzed >= 40,
        "debían analizarse las 40 marcas: {}",
        d.records_analyzed
    );
    assert!(
        d.findings.is_empty(),
        "un registro inocuo no puede producir hallazgos: {:?}",
        codigos(&d)
    );
    assert!(!d.buffer_discontinuity);
    assert_eq!(d.dropped_records, 0);

    // Generación sin registros: informe vacío, coherente con su número.
    let vacia = generacion + 100;
    let d = sup.diagnose_generation(vacia, &DiagnosticsLimits::default());
    assert_eq!(d.generation, vacia);
    assert_eq!(d.records_analyzed, 0);
    assert!(d.findings.is_empty());
    assert!(!sup.retained_generations().contains(&vacia));
    let _ = &guard;
}

/// Test 26: aislamiento entre generaciones — dos ejecuciones comparten supervisor
/// y buffer, pero el informe de cada una solo ve (y solo cita) sus registros.
#[test]
fn generaciones_no_se_mezclan_en_los_hallazgos() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-gen");
    let sup = Supervisor::new(fast_config());

    // Ejecución A: errores reales del auxiliar.
    sup.start_captured(
        &native::helper_options(MODE_DIAG, &["basic"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zdiag basic (generación A)");
    let gen_a = sup.status().generation;
    espera_terminal_y_drenaje(&sup);

    // Ejecución B: registro inocuo, en el mismo supervisor y buffer.
    sup.start_captured(
        &native::helper_options(native::MODE_ECHO, &["out", "40"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zecho out 40 (generación B)");
    let gen_b = sup.status().generation;
    assert_ne!(gen_a, gen_b, "la segunda ejecución reserva otra generación");
    espera_terminal_y_drenaje(&sup);

    // A conserva sus hallazgos; B no tiene ninguno pese al historial compartido.
    let da = sup.diagnose_generation(gen_a, &DiagnosticsLimits::default());
    assert!(
        codigos(&da).contains(&DiagnosticCode::PortInUse),
        "A: {:?}",
        codigos(&da)
    );
    let db = sup.diagnose_generation(gen_b, &DiagnosticsLimits::default());
    assert!(
        db.findings.is_empty(),
        "el informe de B no puede contener hallazgos de A: {:?}",
        codigos(&db)
    );
    assert!(
        db.records_analyzed >= 40,
        "B analizó los suyos: {}",
        db.records_analyzed
    );

    // Ningún hallazgo de A cita registros de B.
    let seq_b: Vec<u64> = registros_generacion(&sup, gen_b)
        .into_iter()
        .map(|(s, _, _)| s)
        .collect();
    for f in &da.findings {
        for secuencia in &f.evidence {
            assert!(
                !seq_b.contains(secuencia),
                "la evidencia {secuencia} del informe de A pertenece a B"
            );
        }
    }
    assert!(sup.retained_generations().contains(&gen_a));
    assert!(sup.retained_generations().contains(&gen_b));
    let _ = &guard;
}

/// Test 27: deduplicación — la misma línea repetida emite un único hallazgo
/// que cuenta ambas coincidencias, con una referencia por registro distinto.
#[test]
fn lineas_identicas_se_deduplican() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-dedup");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(MODE_DIAG, &["basic"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zdiag basic");
    let generacion = sup.status().generation;
    espera_terminal_y_drenaje(&sup);

    let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    let puerto: Vec<&Diagnostic> = d
        .findings
        .iter()
        .filter(|f| f.code == DiagnosticCode::PortInUse)
        .collect();
    assert_eq!(
        puerto.len(),
        1,
        "la misma línea dos veces: un solo hallazgo"
    );
    assert_eq!(
        puerto[0].evidence_total, 2,
        "deben contarse ambas coincidencias"
    );
    assert_eq!(
        puerto[0].evidence.len(),
        2,
        "dos registros distintos son dos secuencias distintas"
    );
    assert_ne!(puerto[0].evidence[0], puerto[0].evidence[1]);
    assert_eq!(
        d.findings
            .iter()
            .filter(|f| f.code == DiagnosticCode::CudaInitFailed)
            .count(),
        1
    );
    let _ = &guard;
}

/// Test 28: evidencia truncada — el patrón sobrevive al corte del registro,
/// pero el informe lo declara: la evidencia no se presenta como completa.
#[test]
fn evidencia_de_registro_truncado_queda_declarada() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-trunc");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(MODE_DIAG, &["trunc"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zdiag trunc");
    let generacion = sup.status().generation;
    espera_terminal_y_drenaje(&sup);

    let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    assert!(
        d.truncated_records > 0,
        "el buffer debe dar cuenta del truncamiento"
    );
    let puerto = hallazgo(&d.findings, DiagnosticCode::PortInUse)
        .expect("el patrón cabía en la cabecera y debe hallarse");
    assert!(
        puerto.evidence_incomplete,
        "evidencia truncada no puede presentarse como completa"
    );
    assert!(
        puerto.observation.has("diagnosis.note.truncated"),
        "la observación debe declararlo: {}",
        puerto.observation
    );
    // El registro que confirmó el patrón es precisamente el truncado.
    let registros = registros_generacion(&sup, generacion);
    let truncados: Vec<u64> = registros
        .iter()
        .filter(|(_, _, t)| *t)
        .map(|(s, _, _)| *s)
        .collect();
    assert_eq!(
        truncados.len(),
        1,
        "solo la línea de zdiag trunc excede el límite"
    );
    assert!(puerto.evidence.contains(&truncados[0]));
    let _ = &guard;
}

/// Test 29: evidencia descartada por saturación — la línea del error es la más
/// antigua y el buffer la expulsa; no se inventa el hallazgo y el informe lo
/// declara con la discontinuidad.
#[test]
fn evidencia_descartada_por_saturacion_no_inventa_hallazgos() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-flood");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(MODE_DIAG, &["flood"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zdiag flood");
    let generacion = sup.status().generation;
    espera_terminal_y_drenaje(&sup);

    let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    assert!(
        d.dropped_records > 0,
        "5 000 líneas deben saturar el buffer y descartar"
    );
    assert!(
        d.buffer_discontinuity,
        "el descarte debe ser visible en el informe"
    );
    assert_eq!(
        d.records_in_buffer, DEFAULT_MAX_RECORDS,
        "el buffer debe estar lleno tras la inundación"
    );
    assert_eq!(
        d.records_analyzed, d.records_in_buffer,
        "todo lo conservado debe analizarse"
    );
    assert!(
        !codigos(&d).contains(&DiagnosticCode::PortInUse),
        "la única evidencia era la línea más antigua: el buffer debió descartarla"
    );
    let registros = registros_generacion(&sup, generacion);
    assert!(
        registros
            .iter()
            .all(|(_, m, _)| !m.contains("Address already in use")),
        "la evidencia descartada no puede reaparecer por otra vía"
    );
    let _ = &guard;
}

/// Test 30: consultas concurrentes — hilos consultando diagnósticos mientras
/// los lectores publican registros; ni se bloquean mutuamente ni distorsionan
/// el informe (todos los hallazgos de cada informe son de su generación).
#[test]
fn consultas_concurrentes_coexisten_con_lectores() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-conc");
    let sup = Arc::new(Supervisor::new(fast_config()));
    sup.start_captured(
        &native::helper_options(MODE_SLOW, &["400"]), // vivo ~4 s
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zslow 400");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let generacion = sup.status().generation;
    assert!(!espera_marcas(&sup, generacion).is_empty());

    let mut hilos = Vec::new();
    for _ in 0..3 {
        let sup = Arc::clone(&sup);
        hilos.push(thread::spawn(move || {
            let inicio = Instant::now();
            let mut pasadas = 0_usize;
            while inicio.elapsed() < Duration::from_millis(400) {
                let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
                assert_eq!(d.generation, generacion);
                assert!(
                    !d.findings.iter().any(|f| f.generation != generacion),
                    "un informe no puede mezclar generaciones"
                );
                assert!(sup.retained_generations().contains(&generacion));
                pasadas += 1;
            }
            pasadas
        }));
    }
    let total: usize = hilos
        .into_iter()
        .map(|h| h.join().expect("un hilo de diagnóstico entró en pánico"))
        .sum();
    assert!(total >= 3, "cada hilo debió completar al menos una pasada");

    // El proceso sigue vivo: las consultas nunca lo tocaron.
    assert!(
        matches!(sup.status().state, SupervisorState::Ready),
        "el proceso debió seguir vivo durante las consultas"
    );
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(sup.capture_drains_in_flight(), 0);
    // Parado, el buffer es estable: los lectores ya no existen.
    let tras = registros_generacion(&sup, generacion).len();
    thread::sleep(Duration::from_millis(200));
    assert_eq!(
        registros_generacion(&sup, generacion).len(),
        tras,
        "el buffer crece tras la parada: alguien sigue escribiendo"
    );
    let _ = &guard;
}

/// Test 31: consultas tras parada — el proceso se detiene en marcha y el
/// diagnóstico de su generación sigue disponible tras la parada, con la
/// evidencia íntegra que el proceso llegó a emitir.
#[test]
fn diagnostico_disponible_tras_parar_proceso_en_marcha() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-parada");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(MODE_DIAG, &["live"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zdiag live");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let generacion = sup.status().generation;

    // READY solo llega al buffer cuando lo anterior ya llegó: la evidencia de
    // stdout está presente (CUDA viaja por stderr y puede no haber llegado aún).
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        if marcas_stdout(&sup, generacion)
            .iter()
            .any(|m| m == "OUTREADY")
        {
            break;
        }
        assert!(Instant::now() < deadline, "READY nunca llegó al buffer");
        thread::sleep(Duration::from_millis(20));
    }
    let en_marcha = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    assert!(
        codigos(&en_marcha).contains(&DiagnosticCode::PortInUse),
        "en marcha también debe poder diagnosticarse"
    );

    // Parada en marcha y diagnóstico después.
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_eq!(sup.capture_drains_in_flight(), 0);
    let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    let cod = codigos(&d);
    assert!(
        cod.contains(&DiagnosticCode::PortInUse),
        "tras parar: {cod:?}"
    );
    assert!(
        cod.contains(&DiagnosticCode::CudaInitFailed),
        "tras parar: {cod:?}"
    );
    assert!(
        d.records_analyzed >= 3,
        "registros tras parar: {}",
        d.records_analyzed
    );
    assert!(!d.snapshot_capped);
    let _ = &guard;
}

/// Test 32: sin secretos — el auxiliar emite secretos en claro; ni los
/// registros del buffer ni el informe de diagnóstico pueden contenerlos, y la
/// marca de redacción debe ser visible (prueba de que la redacción ocurrió).
#[test]
fn el_diagnostico_no_revela_secretos() {
    let guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-diag-secreto");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(MODE_DIAG, &["secret"]),
        always_true_probe(),
        CaptureConfig::default(),
    )
    .expect("arranque de zdiag secret");
    let generacion = sup.status().generation;
    espera_terminal_y_drenaje(&sup);

    let d = sup.diagnose_generation(generacion, &DiagnosticsLimits::default());
    // Algo debió redactarse, si no, la prueba no demostraría nada.
    let registros = registros_generacion(&sup, generacion);
    assert!(
        registros
            .iter()
            .any(|(_, m, _)| m.contains(REDACTION_MARKER)),
        "el auxiliar emitió secretos; el buffer debe mostrar la marca de redacción"
    );
    // Ni el informe ni el buffer contienen el texto en claro.
    let informe = format!("{d:?}");
    assert!(
        !informe.contains(SECRETO_SK),
        "el informe revela el secreto: {informe}"
    );
    assert!(
        !informe.contains(SECRETO_CONTRASENA),
        "el informe revela la contraseña"
    );
    for f in &d.findings {
        assert!(!f.observation.carries(SECRETO_SK));
        assert!(!f.observation.carries(SECRETO_CONTRASENA));
    }
    for (_, mensaje, _) in &registros {
        assert!(
            !mensaje.contains(SECRETO_SK),
            "registro sin redactar: {mensaje}"
        );
        assert!(
            !mensaje.contains(SECRETO_CONTRASENA),
            "registro sin redactar: {mensaje}"
        );
    }
    // El hallazgo cuya línea llevaba el secreto pegado se analizó ya redactado.
    assert!(hallazgo(&d.findings, DiagnosticCode::PortInUse).is_some());
    let _ = &guard;
}

// ── Sonda lenta y generación (Fase 2.1E.2B.1) ──────────────────────────────

/// Sonda que anuncia que ha entrado, espera a que la liberen y responde
/// `true`: modela una comprobación de red lenta cuyo resultado llega cuando
/// la generación que la originó ya no existe.
struct BlockingProbe {
    entered: std::sync::Arc<std::sync::atomic::AtomicBool>,
    release: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl ReadinessProbe for BlockingProbe {
    fn is_ready(&self, _pid: u32, _job: &crate::processes::JobHandle) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.entered.store(true, SeqCst);
        // Tope duro interno: si nadie libera, la sonda igualmente responde
        // (toda espera es acotada, por contrato).
        let deadline = Instant::now() + Duration::from_secs(20);
        while !self.release.load(SeqCst) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

/// Si la generación cambia mientras la sonda está bloqueada (un `stop` durante
/// el arranque), el `true` tardío de la sonda antigua NO puede llevar a la
/// ejecución actual a `Ready`: el compromiso de la transición revalida la
/// generación bajo el mutex y descarta el evento retardado.
#[test]
fn cambio_de_generacion_durante_sonda_lenta_nunca_es_ready() {
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering::SeqCst;

    let entered = std::sync::Arc::new(AtomicBool::new(false));
    let release = std::sync::Arc::new(AtomicBool::new(false));
    let probe: Arc<dyn ReadinessProbe> = Arc::new(BlockingProbe {
        entered: entered.clone(),
        release: release.clone(),
    });

    let sup = Supervisor::new(fast_config());
    sup.start(&native::helper_options(MODE_SLEEP, &["20"]), probe)
        .expect("el auxiliar gestionado arranca");

    // Esperamos (acotado) a que la sonda esté efectivamente bloqueada.
    let deadline = Instant::now() + WAIT_LIMIT;
    while !entered.load(SeqCst) {
        assert!(Instant::now() < deadline, "la sonda nunca llegó a entrar");
        thread::sleep(Duration::from_millis(20));
    }

    // Parada mientras la sonda está bloqueada: generación cambia. El vigilante
    // antiguo, al revalidar, verá que ya no es la suya.
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], PID_GONE_LIMIT);

    // Liberamos la sonda: responde `true` TARDÍAMENTE (evento de la
    // generación muerta).
    release.store(true, SeqCst);
    thread::sleep(Duration::from_millis(500));

    let status = sup.status();
    assert_eq!(
        status.state,
        SupervisorState::Stopped,
        "la generación vieja no puede reanimar"
    );
    assert_eq!(
        status.ready_count, 0,
        "ningún Ready fue ni debe ser aplicado"
    );
}

// ------------------------------------------- T6: registros sin conversaciones

/// Lo que el usuario escribiría en el chat y un motor podría repetir.
const FRASE: &str = "mi secreto es que me gustan los trenes";

fn publica(sup: &Supervisor, source: LogSource, mensaje: &str) {
    let generacion = sup.last_run_generation();
    sup.log_buffer()
        .lock()
        .expect("buffer")
        .push(generacion, source, mensaje);
}

fn mensajes_sin_chat(sup: &Supervisor) -> Vec<String> {
    sup.run_logs_without_chat()
        .records
        .into_iter()
        .map(|record| record.message)
        .collect()
}

/// Aceptación de T6: una frase escrita en el chat no llega a los registros
/// que usa el informe, ni con el motor en marcha ni después de pararlo.
#[test]
fn una_frase_del_chat_nunca_entra_en_los_registros_sin_chat() {
    let _guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-sin-chat");
    let sup = Supervisor::new(fast_config());
    let disponible = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let abre = Arc::clone(&disponible);
    sup.start_captured(
        &native::helper_options(MODE_SLEEP, &[]),
        fn_probe(move |_| abre.load(Ordering::SeqCst)),
        CaptureConfig::default(),
    )
    .expect("arranque con captura");
    publica(&sup, LogSource::Stderr, "cargando el modelo");
    disponible.store(true, Ordering::SeqCst);
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);

    publica(&sup, LogSource::Stdout, &format!("prompt: {FRASE}"));
    publica(&sup, LogSource::Supervisor, "evento propio");
    for parado in [false, true] {
        if parado {
            sup.stop();
            wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
        }
        let mensajes = mensajes_sin_chat(&sup);
        assert!(mensajes.iter().any(|m| m == "cargando el modelo"));
        assert!(mensajes.iter().any(|m| m == "evento propio"));
        assert!(!mensajes.iter().any(|m| m.contains(FRASE)), "{mensajes:?}");
        assert!(sup.run_logs_without_chat().withheld >= 1);
    }
    // Los registros completos (pestaña Registros) siguen estando tras parar.
    let consulta = LogQuery {
        generation: Some(sup.last_run_generation()),
        limit: 10_000,
        ..LogQuery::default()
    };
    let todos = sup.log_buffer().lock().expect("buffer").query(&consulta);
    assert!(todos.iter().any(|record| record.message.contains(FRASE)));
}

/// T6 (corrección de la fase 3): tras «Detener», la generación del estado
/// avanza y Registros y Diagnóstico consultaban esa generación nueva, vacía.
/// Lo que se enseña es siempre la última ejecución, también ya detenida.
#[test]
fn tras_detener_los_registros_siguen_siendo_los_de_la_ultima_ejecucion() {
    let _guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-registros-tras-parar");
    let sup = Supervisor::new(fast_config());
    sup.start_captured(
        &native::helper_options(MODE_SLEEP, &[]),
        fn_probe(|_| true),
        CaptureConfig::default(),
    )
    .expect("arranque con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let ejecucion = sup.last_run_generation();
    publica(&sup, LogSource::Stderr, "línea de la ejecución");
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert_ne!(
        sup.status().generation,
        ejecucion,
        "la parada avanza la generación del estado"
    );
    assert_eq!(sup.last_run_generation(), ejecucion);
    let dto = crate::processes::ipc::query_managed_run_logs(&sup, None);
    assert_eq!(dto.generation, ejecucion);
    assert!(
        dto.records
            .iter()
            .any(|record| record.message == "línea de la ejecución"),
        "{:?}",
        dto.records
    );
    let informe = sup.diagnose_generation(
        sup.last_run_generation(),
        &crate::processes::diagnostics::DiagnosticsLimits::default(),
    );
    assert_eq!(informe.generation, ejecucion);
    assert!(informe.records_analyzed > 0);
}

/// Dos atajos que no valen: lo que el motor escriba mientras la sonda lo da
/// por disponible, y un turno enviado antes de quedar disponible.
#[test]
fn el_corte_es_anterior_a_la_sonda_y_al_primer_turno() {
    let _guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-corte-sonda");
    let sup = Arc::new(Supervisor::new(fast_config()));
    let en_sonda = Arc::downgrade(&sup);
    sup.start_captured(
        &native::helper_options(MODE_SLEEP, &[]),
        fn_probe(move |_| {
            if let Some(sup) = en_sonda.upgrade() {
                publica(&sup, LogSource::Stdout, "escrito durante la sonda");
            }
            true
        }),
        CaptureConfig::default(),
    )
    .expect("arranque con captura");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    assert!(!mensajes_sin_chat(&sup).contains(&"escrito durante la sonda".to_string()));
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);

    sup.start_captured(
        &native::helper_options(MODE_SLEEP, &[]),
        fn_probe(|_| false),
        CaptureConfig::default(),
    )
    .expect("segundo arranque");
    let generacion = sup.last_run_generation();
    publica(&sup, LogSource::Stdout, "antes del turno");
    // Un turno de una ejecución anterior no corta esta.
    sup.mark_conversation(generacion - 1);
    publica(&sup, LogSource::Stdout, "todavía sin chat");
    sup.mark_conversation(generacion);
    publica(&sup, LogSource::Stdout, FRASE);
    // El segundo turno no mueve el corte.
    sup.mark_conversation(generacion);
    let mensajes = mensajes_sin_chat(&sup);
    assert!(mensajes.contains(&"antes del turno".to_string()));
    assert!(mensajes.contains(&"todavía sin chat".to_string()));
    assert!(!mensajes.contains(&FRASE.to_string()));
    sup.stop();
}

/// Los procesos del motor salen de su Job Object, y al parar no queda nada.
#[test]
fn los_procesos_gestionados_son_los_del_job() {
    let _guard = native::tree_guard();
    let _dir = native::TestDir::new("sup-procesos");
    let sup = Supervisor::new(fast_config());
    assert!(sup.managed_processes().is_none());
    sup.start(
        &native::helper_options(MODE_SLEEP, &[]),
        always_true_probe(),
    )
    .expect("arranque");
    wait_state(&sup, &[SupervisorState::Ready], WAIT_LIMIT);
    let pid = sup.status().pid.expect("pid");
    let pids = sup
        .managed_processes()
        .expect("hay proceso")
        .pids
        .expect("lista del job");
    assert!(pids.contains(&pid), "{pids:?}");
    assert!(!pids.contains(&std::process::id()));
    sup.stop();
    wait_state(&sup, &[SupervisorState::Stopped], WAIT_LIMIT);
    assert!(sup.managed_processes().is_none());
}
