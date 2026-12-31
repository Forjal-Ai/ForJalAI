//! Pruebas del núcleo aislado de autoridad de sesión (T0.I3.1-A,
//! T0.I3.1-B y T0.I3.1-C).
//!
//! Convenciones de esta suite:
//!
//! - **Deterministas**: la concurrencia se coordina con `Barrier` y
//!   canales (`mpsc`), nunca con sleeps ni relojes. El orden de los
//!   pasos lo fija el propio test.
//! - **Fail-closed observable**: cada rechazo se comprueba por su
//!   variante estable, su código camelCase y la ausencia de efectos
//!   (estado interno y contadores inalterados).
//! - Los helpers de esta suite acceden a internos del módulo a
//!   propósito: el módulo es aislado y sus invariantes solo pueden
//!   verificarse desde dentro.
//! - **Nada estadístico como prueba criptográfica**: las pruebas de la
//!   identidad comprueban la fuente real, el formato y la inyectividad
//!   de la composición; nunca «genera muchos y mira si se repiten».

use std::cell::Cell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Barrier, Mutex, TryLockError};
use std::thread;
use std::time::Duration;

use super::{AuthorityError, AuthorityState, SessionAuthority, SessionId};

/// Límite de seguridad para las esperas por canal en las pruebas
/// concurrentes: en el funcionamiento normal nunca se dispara (la
/// sincronización la hacen las señales, no el tiempo de espera); solo
/// se alcanza ante una regresión (un hilo que no llega), con lo que la
/// prueba falla de forma llamativa en lugar de bloquearse
/// indefinidamente.
const SAFETY_TIMEOUT: Duration = Duration::from_secs(5);

/// Identificador con formato válido que **no** fue emitido por una
/// adquisición (solo pruebas): emula una sesión que la autoridad no
/// concedió. Formato canónico: 80 hexadecimales en minúscula.
fn foreign_session_id() -> SessionId {
    SessionId("0123456789abcdef".repeat(5))
}

/// Lectura directa del estado interno (solo pruebas). Un mutex
/// envenenado se reporta como `None`: a partir de ahí la autoridad
/// rechaza todo, que es exactamente lo que afirman las pruebas de
/// fallo interno.
fn snapshot(authority: &SessionAuthority) -> Option<(AuthorityState, Option<String>)> {
    let inner = authority.inner.lock().ok()?;
    Some((
        inner.state,
        inner.session.as_ref().map(|id| id.as_str().to_string()),
    ))
}

// ---------------------------------------------------------------------------
// Máquina de estados: adquisiciones
// ---------------------------------------------------------------------------

#[test]
fn la_primera_adquisicion_es_valida_y_concede_un_propietario() {
    let authority = SessionAuthority::new();
    assert_eq!(snapshot(&authority), Some((AuthorityState::Unowned, None)));

    let id = authority
        .acquire()
        .expect("la primera adquisición debe conceder");

    // Identidad con formato seguro para IPC: 80 hexadecimales en
    // minúscula (64 de la porción aleatoria criptográfica + 16 del
    // ticket), sin separadores ni caracteres de control.
    assert_eq!(id.as_str().len(), 80);
    assert!(
        id.as_str()
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    // La identidad emitida es canónica: el conversor estricto la
    // acepta tal cual.
    assert_eq!(id.as_str().parse::<SessionId>(), Ok(id.clone()));

    // El estado pasa a Active con esa identidad como propietario.
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(id.as_str().to_string())))
    );
}

#[test]
fn la_segunda_adquisicion_se_rechaza_sin_alterar_al_propietario() {
    let authority = SessionAuthority::new();
    let first = authority.acquire().expect("primera adquisición");

    let second = authority.acquire();
    assert_eq!(second, Err(AuthorityError::AlreadyOwned));
    assert_eq!(second.unwrap_err().code(), "alreadyOwned");

    // El propietario vigente no se altera: sigue siendo la primera
    // identidad y la autoridad sigue operativa para ella.
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(first.as_str().to_string())))
    );
    assert_eq!(authority.with_authority(&first, || 1), Ok(1));

    // Ninguna identidad nueva ha sido emitida.
    assert_eq!(authority.inner.lock().unwrap().issued, 1);
}

#[test]
fn las_adquisiciones_simultaneas_conceden_un_solo_propietario() {
    const THREADS: usize = 16;
    let authority = Arc::new(SessionAuthority::new());
    let barrier = Arc::new(Barrier::new(THREADS));
    let results = Arc::new(Mutex::new(Vec::new()));

    let mut handles = Vec::with_capacity(THREADS);
    for _ in 0..THREADS {
        let authority_ref = Arc::clone(&authority);
        let barrier = Arc::clone(&barrier);
        let results = Arc::clone(&results);
        handles.push(thread::spawn(move || {
            // Todos los hilos esperan en la barrera: las adquisiciones
            // se lanzan a la vez, sin sleeps ni reloj. La adquisición
            // se ejecuta FUERA del mutex de resultados: ese mutex solo
            // protege la lista compartida, nunca la autoridad.
            barrier.wait();
            let outcome = authority_ref.acquire();
            results.lock().unwrap().push(outcome);
        }));
    }
    for handle in handles {
        handle
            .join()
            .expect("ningún hilo de adquisición debe paniquear");
    }

    let outcomes = results.lock().unwrap();
    let granted: Vec<&SessionId> = outcomes
        .iter()
        .filter_map(|outcome| outcome.as_ref().ok())
        .collect();
    let rejected = outcomes
        .iter()
        .filter(|outcome| matches!(outcome, Err(AuthorityError::AlreadyOwned)))
        .count();

    // Exactamente un propietario: el resto rechaza sin efecto.
    assert_eq!(granted.len(), 1, "exactamente un propietario");
    assert_eq!(rejected, THREADS - 1);

    // El único propietario concedido es el propietario vigente y su
    // identidad sigue siendo válida para operaciones protegidas.
    let owner = granted[0];
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(owner.as_str().to_string())))
    );
    assert_eq!(
        authority.with_authority(owner, || "sigue vigente"),
        Ok("sigue vigente")
    );
}

#[test]
fn una_adquisicion_antigua_retrasada_no_sustituye_al_propietario_vigente() {
    let authority = Arc::new(SessionAuthority::new());

    // Petición «antigua» (de una generación JS anterior) que queda en
    // cola antes de ejecutarse. El orden lo fijan canales, no sleeps:
    // el hilo antiguo solo adquiere cuando se lo permiten.
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<Result<SessionId, AuthorityError>>();
    let old_request = {
        let authority_ref = Arc::clone(&authority);
        thread::spawn(move || {
            gate_rx.recv().expect("la señal de ejecución debe llegar");
            let _ = done_tx.send(authority_ref.acquire());
        })
    };

    // Mientras la petición antigua espera, una generación nueva
    // adquiere y se vuelve propietario.
    let current = authority
        .acquire()
        .expect("adquisición de la generación vigente");

    // Se ejecuta la petición antigua con retraso.
    gate_tx.send(()).expect("señal de ejecución");
    let delayed = done_rx.recv().expect("resultado de la petición antigua");
    old_request.join().expect("hilo antiguo sin pánico");

    // No sustituye al propietario vigente: se rechaza y el estado no
    // cambia.
    assert_eq!(delayed, Err(AuthorityError::AlreadyOwned));
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(current.as_str().to_string())))
    );
    assert_eq!(authority.with_authority(&current, || 1), Ok(1));
}

// ---------------------------------------------------------------------------
// Operaciones protegidas: sesión incorrecta, sesión vigente y exclusividad
// ---------------------------------------------------------------------------

#[test]
fn una_sesion_incorrecta_no_produce_ningun_efecto() {
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");
    let foreign = foreign_session_id();

    let before = snapshot(&authority);
    let executed = Cell::new(0usize);

    // Identificador con formato correcto pero ajeno: la operación se
    // rechaza sin ejecutar la clausura.
    assert_eq!(
        authority.with_authority(&foreign, || executed.set(executed.get() + 1)),
        Err(AuthorityError::NotOwner)
    );

    // Identificador inventado (bien formado, nunca emitido).
    assert_eq!(
        authority.with_authority(&SessionId("f".repeat(80)), || {}),
        Err(AuthorityError::NotOwner)
    );
    // Revocar con una sesión ajena tampoco tiene efecto.
    assert_eq!(authority.revoke(&foreign), Err(AuthorityError::NotOwner));

    assert_eq!(executed.get(), 0, "la clausura no debe ejecutarse");
    assert_eq!(snapshot(&authority), before);
    assert_eq!(
        authority.with_authority(&owner, || "vigente"),
        Ok("vigente")
    );
}

#[test]
fn una_sesion_vigente_ejecuta_la_operacion_protegida() {
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");

    // Operaciones sucesivas con la sesión vigente: todas autorizadas y
    // con el valor de la mutación.
    assert_eq!(authority.with_authority(&owner, || 7), Ok(7));
    assert_eq!(
        authority.with_authority(&owner, || "ok".to_string()),
        Ok("ok".to_string())
    );

    // El resultado de la clausura se propaga tal cual.
    #[derive(Debug, PartialEq)]
    struct Mutation(&'static str);
    assert_eq!(
        authority.with_authority(&owner, || Mutation("aplicada")),
        Ok(Mutation("aplicada"))
    );

    // La exclusión no degrada la autoridad: sigue Activa con la misma
    // identidad y el contador de emisión no cambió.
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(owner.as_str().to_string())))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 1);
}

#[test]
fn la_exclusividad_se_mantiene_durante_toda_la_operacion_protegida() {
    let authority = Arc::new(SessionAuthority::new());
    let owner = authority.acquire().expect("adquisición");
    let owner_for_op = owner.clone();

    // La operación protegida avisa de que ya está dentro y espera una
    // señal para terminar: mientras dure, nadie más puede adquirir.
    let (inside_tx, inside_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let op = {
        let authority_ref = Arc::clone(&authority);
        thread::spawn(move || {
            authority_ref.with_authority(&owner_for_op, || {
                inside_tx.send(()).expect("aviso de entrada");
                release_rx
                    .recv_timeout(SAFETY_TIMEOUT)
                    .expect("señal de salida (límite de seguridad)");
                "operación terminada"
            })
        })
    };

    // `recv_timeout` es un límite de seguridad, no un mecanismo de
    // sincronización: en el funcionamiento normal la señal llega al
    // instante; el timeout solo se alcanza ante una regresión.
    inside_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la operación debe entrar (límite de seguridad)");

    // Un solicitante concurrente intenta adquirir mientras la
    // operación protegida sigue en vuelo.
    let (attempt_tx, attempt_rx) = mpsc::channel::<()>();
    let (result_tx, result_rx) = mpsc::channel::<Result<SessionId, AuthorityError>>();
    let attacker = {
        let authority_ref = Arc::clone(&authority);
        thread::spawn(move || {
            attempt_tx.send(()).expect("aviso de intento");
            let _ = result_tx.send(authority_ref.acquire());
        })
    };

    attempt_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("el solicitante debe intentar (límite de seguridad)");

    // Prueba determinista de la exclusividad real (sin sleeps ni
    // señales indirectas): mientras la clausura protegida está en
    // vuelo, el mutex interno está tomado y `try_lock` desde fuera
    // devuelve `WouldBlock` específicamente (no cualquier error). Esto
    // demuestra que el bloqueo se sostiene DURANTE toda la operación,
    // no solo que el solicitante «aún no ha completado».
    assert!(
        matches!(authority.inner.try_lock(), Err(TryLockError::WouldBlock)),
        "el mutex interno debe estar tomado durante la operación protegida"
    );

    // Determinista, sin sleeps: el solicitante no ha completado: está
    // bloqueado tras el mutex.
    assert!(
        matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "la adquisición concurrente debe quedar bloqueada mientras la operación protegida dura"
    );

    // Se libera la operación: termina y el solicitante obtiene el
    // rechazo correspondiente, sin haber alterado al propietario.
    release_tx.send(()).expect("señal de salida");
    // Se cierra el emisor sobrante: si algo fallara antes de este
    // punto, los hilos en espera se liberarían por desconexión en
    // lugar de bloquearse indefinidamente. Los mensajes ya enviados
    // permanecen en el canal.
    drop(release_tx);
    assert_eq!(
        op.join().expect("la operación protegida no debe paniquear"),
        Ok("operación terminada")
    );
    attacker.join().expect("el solicitante no debe paniquear");
    assert_eq!(
        result_rx.recv().expect("resultado del solicitante"),
        Err(AuthorityError::AlreadyOwned)
    );

    // El propietario vigente no ha cambiado durante toda la operación.
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(owner.as_str().to_string())))
    );
}

#[test]
fn las_operaciones_autorizadas_concurrentes_se_seriean() {
    const THREADS: usize = 4;
    let authority = Arc::new(SessionAuthority::new());
    let owner = authority.acquire().expect("adquisición");
    let owner_for_ops = owner.clone();

    // Serialización de operaciones protegidas concurrentes, con prueba
    // directa (sin sleeps). Cada clausura, al entrar:
    //
    // 1. incrementa un contador de solapamiento y exige que valga 1:
    //    si dos clausuras se solaparan, la segunda vería 2 y el test
    //    fallaría de forma llamativa (pánico dentro de la clausura);
    // 2. intenta `try_lock` del mutex interno: debe fallar, porque la
    //    clausura se ejecuta CON el bloqueo tomado.
    //
    // El hilo principal orquesta la salida: recibe la señal de entrada
    // de cada clausura (con su índice) y solo entonces le permite
    // terminar por su propio canal, de modo que el orden lo fija el
    // test, no el planificador.
    //
    // Las esperas usan `recv_timeout` como límite de seguridad (nunca
    // como mecanismo de sincronización) y los emisores sobrantes se
    // cierran al terminar: ante una regresión, ningún hilo queda
    // bloqueado indefinidamente.
    let active = Arc::new(AtomicUsize::new(0));
    let (inside_tx, inside_rx) = mpsc::channel::<usize>();
    let mut release_txs = Vec::with_capacity(THREADS);

    let mut handles = Vec::with_capacity(THREADS);
    for i in 0..THREADS {
        let authority_ref = Arc::clone(&authority);
        let owner = owner_for_ops.clone();
        let active = Arc::clone(&active);
        let inside_tx = inside_tx.clone();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        release_txs.push(release_tx);
        handles.push(thread::spawn(move || {
            authority_ref.with_authority(&owner, || {
                let solapadas = active.fetch_add(1, Ordering::SeqCst) + 1;
                assert_eq!(
                    solapadas, 1,
                    "dos operaciones protegidas se solaparon: el mutex no serializa"
                );
                assert!(
                    matches!(
                        authority_ref.inner.try_lock(),
                        Err(TryLockError::WouldBlock)
                    ),
                    "el mutex interno debe estar tomado durante la clausura"
                );
                inside_tx.send(i).expect("aviso de entrada");
                release_rx
                    .recv_timeout(SAFETY_TIMEOUT)
                    .expect("señal de salida (límite de seguridad)");
                active.fetch_sub(1, Ordering::SeqCst);
                "operación terminada"
            })
        }));
    }

    // Una señal de entrada y una de salida por clausura: la señal de
    // entrada lleva el índice de la clausura que entró.
    for _ in 0..THREADS {
        let idx = inside_rx
            .recv_timeout(SAFETY_TIMEOUT)
            .expect("cada clausura debe entrar (límite de seguridad)");
        release_txs[idx].send(()).expect("señal de salida");
    }
    // Se cierran los emisores sobrantes: si una regresión impidiera
    // que alguna clausura entre o salga, los hilos en espera se
    // liberan por desconexión en lugar de bloquearse
    // indefinidamente.
    drop(inside_tx);
    drop(release_txs);
    for handle in handles {
        assert_eq!(
            handle
                .join()
                .expect("ninguna clausura debe paniquear (ni por solapamiento)"),
            Ok("operación terminada")
        );
    }

    // Todas las operaciones terminaron y el contador de solapamiento
    // volvió a cero: la exclusión se mantuvo operación a operación.
    assert_eq!(active.load(Ordering::SeqCst), 0);
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(owner.as_str().to_string())))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 1);
}

#[test]
fn la_revocacion_concurrente_espera_a_la_operacion_protegida() {
    let authority = Arc::new(SessionAuthority::new());
    let owner = authority.acquire().expect("adquisición");

    // La operación protegida avisa de que está dentro y espera una
    // señal para terminar.
    let (inside_tx, inside_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let owner_for_op = owner.clone();
    let op = {
        let authority_ref = Arc::clone(&authority);
        thread::spawn(move || {
            authority_ref.with_authority(&owner_for_op, || {
                inside_tx.send(()).expect("aviso de entrada");
                release_rx
                    .recv_timeout(SAFETY_TIMEOUT)
                    .expect("señal de salida (límite de seguridad)");
                "operación terminada"
            })
        })
    };

    // La revocación queda detrás de una puerta: solo se ejecuta cuando
    // el test la abre y su resultado viaja por canal (sin sleeps).
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (attempt_tx, attempt_rx) = mpsc::channel::<()>();
    let (result_tx, result_rx) = mpsc::channel::<Result<(), AuthorityError>>();
    let revoker = {
        let authority_ref = Arc::clone(&authority);
        let owner = owner.clone();
        thread::spawn(move || {
            gate_rx
                .recv_timeout(SAFETY_TIMEOUT)
                .expect("la puerta debe abrirse (límite de seguridad)");
            attempt_tx.send(()).expect("aviso de intento");
            let _ = result_tx.send(authority_ref.revoke(&owner));
        })
    };

    // La operación entra y ocupa el mutex. Las esperas usan
    // `recv_timeout` como límite de seguridad (nunca como mecanismo de
    // sincronización): ante una regresión, la prueba falla de forma
    // llamativa en lugar de bloquearse indefinidamente.
    inside_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la operación debe entrar (límite de seguridad)");
    assert!(
        matches!(authority.inner.try_lock(), Err(TryLockError::WouldBlock)),
        "el mutex interno debe estar tomado durante la operación protegida"
    );

    // Se abre la puerta: la revocación intenta ejecutarse con la
    // operación aún en vuelo. Se cierra el emisor sobrante: si algo
    // fallara antes de este punto, los hilos en espera se liberarían
    // por desconexión.
    gate_tx.send(()).expect("puerta de revocación");
    drop(gate_tx);
    attempt_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la revocación debe intentar (límite de seguridad)");
    // Determinista: la revocación no puede completar mientras la
    // operación protegida dure (está bloqueada tras el mutex).
    assert!(
        matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "la revocación concurrente debe esperar a la operación protegida"
    );

    // Se libera la operación: termina completa y solo entonces la
    // revocación toma el mutex y surte efecto.
    release_tx.send(()).expect("señal de salida");
    drop(release_tx);
    assert_eq!(
        op.join().expect("la operación protegida no debe paniquear"),
        Ok("operación terminada")
    );
    revoker.join().expect("la revocación no debe paniquear");
    assert_eq!(
        result_rx.recv().expect("resultado de la revocación"),
        Ok(())
    );

    // Estado final: revocada, con exactamente una identidad emitida
    // durante la vida de la autoridad y ninguna vigente.
    assert_eq!(snapshot(&authority), Some((AuthorityState::Revoked, None)));
    assert_eq!(authority.inner.lock().unwrap().issued, 1);
    assert_eq!(
        authority.with_authority(&owner, || "caducada"),
        Err(AuthorityError::NotOwner)
    );
}

// ---------------------------------------------------------------------------
// Revocación: estado terminal sin reapertura
// ---------------------------------------------------------------------------

#[test]
fn la_revocacion_solo_la_ejecuta_el_propietario_y_es_terminal() {
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");
    let foreign = foreign_session_id();

    // Una sesión ajena no puede revocar: cero efectos.
    assert_eq!(authority.revoke(&foreign), Err(AuthorityError::NotOwner));
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(owner.as_str().to_string())))
    );

    // El propietario revoca su propia sesión.
    assert_eq!(authority.revoke(&owner), Ok(()));
    assert_eq!(snapshot(&authority), Some((AuthorityState::Revoked, None)));

    // La revocación es terminal: la identidad revocada ya no opera y
    // una nueva adquisición no reabre la autoridad (sin recuperación
    // implícita).
    assert_eq!(
        authority.with_authority(&owner, || "caducada"),
        Err(AuthorityError::NotOwner)
    );
    assert_eq!(authority.acquire(), Err(AuthorityError::AuthorityRevoked));
    assert_eq!(authority.acquire().unwrap_err().code(), "authorityRevoked");
    assert_eq!(
        authority.revoke(&owner),
        Err(AuthorityError::AuthorityRevoked)
    );
    assert_eq!(snapshot(&authority), Some((AuthorityState::Revoked, None)));
}

// ---------------------------------------------------------------------------
// Fallos internos: fail-closed
// ---------------------------------------------------------------------------

#[test]
fn un_fallo_interno_dentro_de_la_operacion_protegida_falla_de_forma_cerrada() {
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");

    // Un pánico dentro de la clausura protegida envenena el mutex. Se
    // captura únicamente con `catch_unwind`: no se modifica el hook de
    // pánico global, que sería un efecto lateral sobre las demás
    // pruebas del proceso (se ejecutan en paralelo). El aviso por
    // defecto del pánico se imprime en la salida de las pruebas, pero
    // no afecta el resultado: la prueba se decide por sus aserciones.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        authority.with_authority(&owner, || panic!("fallo interno simulado"))
    }));

    // El pánico se desenrolla a través de `catch_unwind` y el mutex
    // queda envenenado: es el mecanismo del fail-closed.
    assert!(outcome.is_err(), "el pánico debe desenrollarse");
    assert!(authority.inner.is_poisoned());

    // Todas las operaciones posteriores fallan de forma cerrada, sin
    // ejecutar nada y sin recuperar al propietario.
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal("mutex envenenado"))
    );
    let executed = Cell::new(false);
    assert_eq!(
        authority.with_authority(&owner, || executed.set(true)),
        Err(AuthorityError::Internal("mutex envenenado"))
    );
    assert_eq!(
        authority.revoke(&owner),
        Err(AuthorityError::Internal("mutex envenenado"))
    );
    assert!(
        !executed.get(),
        "la clausura no debe ejecutarse tras el fallo"
    );
    assert_eq!(authority.acquire().unwrap_err().code(), "internalError");
}

#[test]
fn un_estado_ambiguo_falla_de_forma_cerrada_sin_repararlo() {
    // Caso 1: Active sin identidad.
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Active; // session sigue siendo None
    }
    let foreign = foreign_session_id();
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal(
            "estado ambiguo: propietario vigente sin identidad"
        ))
    );
    assert_eq!(
        authority.with_authority(&foreign, || {}),
        Err(AuthorityError::Internal(
            "estado ambiguo: propietario vigente sin identidad"
        ))
    );
    assert_eq!(
        authority.revoke(&foreign),
        Err(AuthorityError::Internal(
            "estado ambiguo: propietario vigente sin identidad"
        ))
    );
    // No se repara ni se adivina: el estado sigue siendo el ambiguo.
    assert_eq!(snapshot(&authority), Some((AuthorityState::Active, None)));

    // Caso 2: identidad vigente con formato inválido.
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Active;
        inner.session = Some(SessionId("no-es-hex".to_string()));
    }
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal(
            "estado ambiguo: identidad de propietario inválida"
        ))
    );
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some("no-es-hex".to_string())))
    );

    // Caso 3: Unowned reteniendo sesión.
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.session = Some(foreign_session_id()); // state sigue Unowned
    }
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal(
            "estado ambiguo: sin propietario con sesión retenida"
        ))
    );

    // Caso 4: Revoked reteniendo sesión.
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Revoked;
        inner.session = Some(foreign_session_id());
    }
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal(
            "estado ambiguo: revocado con sesión retenida"
        ))
    );

    // Caso 5: Unowned con identidades emitidas (contador inconsistente:
    // sin propietario no puede haber emitido ninguna identidad).
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.issued = 1; // state sigue Unowned, session sigue None
    }
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal(
            "estado ambiguo: sin propietario con identidades emitidas"
        ))
    );
    // No se repara ni se adivina: el contador corrupto sigue ahí.
    assert_eq!(authority.inner.lock().unwrap().issued, 1);

    // Caso 6: Active con identidad válida pero contador en cero.
    let authority = SessionAuthority::new();
    let valid_id = SessionId("a".repeat(80));
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Active;
        inner.session = Some(valid_id.clone()); // issued sigue 0
    }
    assert_eq!(
        authority.with_authority(&valid_id, || {}),
        Err(AuthorityError::Internal(
            "estado ambiguo: propietario vigente con contador inconsistente"
        ))
    );

    // Caso 7: Active con dos identidades emitidas: imposible bajo la
    // política de adquisición única (máximo una emisión por vida).
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Active;
        inner.session = Some(SessionId("b".repeat(80)));
        inner.issued = 2;
    }
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal(
            "estado ambiguo: propietario vigente con contador inconsistente"
        ))
    );

    // Caso 8: Revoked sin identidades emitidas: toda revocación
    // requiere una emisión previa.
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Revoked; // issued sigue 0
    }
    assert_eq!(
        authority.revoke(&foreign),
        Err(AuthorityError::Internal(
            "estado ambiguo: revocado con contador inconsistente"
        ))
    );

    // Caso 9: contador corrupto cerca del desborde (Unowned con
    // `issued = u64::MAX`). Los invariantes lo detectan ANTES de
    // cualquier incremento: fail-closed sin envolver (wrap) ni emitir
    // identidad. El `checked_add` de `acquire` es la segunda línea de
    // defensa (inalcanzable con los invariantes vigentes).
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.issued = u64::MAX;
    }
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::Internal(
            "estado ambiguo: sin propietario con identidades emitidas"
        ))
    );
    assert_eq!(
        authority.inner.lock().unwrap().issued,
        u64::MAX,
        "el contador corrupto no se toca ni se envuelve"
    );
}

// ---------------------------------------------------------------------------
// Identidades: no reutilización durante la vida de la autoridad
// ---------------------------------------------------------------------------

#[test]
fn las_identidades_emitidas_nunca_se_reutilizan() {
    // La no reutilización dentro del proceso es **estructural**, no
    // estadística: la composición es inyectiva en sus entradas. Con el
    // mismo ticket, porciones aleatorias distintas (aunque difieran en
    // un solo bit) producen identidades distintas; con la misma porción
    // aleatoria, tickets monótonos distintos producen identidades
    // distintas (la porción de ticket de dos identidades del mismo
    // proceso no puede coincidir).
    const TICKET: u64 = 0x0123_4567_89ab_cdef;
    let base = [0x5au8; super::RANDOM_BYTES_LEN];
    let mut visto = HashSet::new();

    // Frontera de la porción aleatoria: cambiar cada bit produce una
    // identidad distinta y bien formada.
    for bit in 0..super::RANDOM_BYTES_LEN * 8 {
        let mut bytes = base;
        bytes[bit / 8] ^= 1u8 << (bit % 8);
        let id = super::next_identity(&bytes, TICKET);
        assert!(id.is_valid_format(), "identidad bien formada (bit {bit})");
        assert!(
            visto.insert(id.as_str().to_string()),
            "identidad repetida al cambiar el bit {bit}"
        );
    }

    // Frontera del ticket: tickets monótonos consecutivos y los
    // extremos del contador producen identidades distintas y bien
    // formadas. La composición no hace aritmética que pueda
    // desbordar; el incremento se comprueba con `checked_add` en
    // `acquire_with` y los invariantes rechazan contadores
    // inconsistentes (ver las pruebas de fallo interno).
    for ticket in [0u64, 1, TICKET, u64::MAX - 1, u64::MAX] {
        let id = super::next_identity(&base, ticket);
        assert!(
            id.is_valid_format(),
            "identidad bien formada (ticket {ticket})"
        );
        assert!(
            visto.insert(id.as_str().to_string()),
            "identidad repetida con el ticket {ticket}"
        );
    }

    // Codificación de los extremos de nibble: la porción aleatoria de
    // 0x00…00 con ticket 0 y la de 0xff…ff con ticket u64::MAX se
    // codifican con el ancho fijo esperado (80 dígitos en minúscula).
    let ceros = [0u8; super::RANDOM_BYTES_LEN];
    let unos = [0xffu8; super::RANDOM_BYTES_LEN];
    assert_eq!(super::next_identity(&ceros, 0).as_str(), &"0".repeat(80));
    assert_eq!(
        super::next_identity(&unos, u64::MAX).as_str(),
        &"f".repeat(80)
    );

    // Durante la vida de la autoridad solo existe la identidad
    // emitida: una segunda adquisición no se concede y, tras revocar,
    // la autoridad no reabre ni reemite (no hay segunda identidad que
    // pudiera reutilizar la primera).
    let authority = SessionAuthority::new();
    let first = authority.acquire().expect("adquisición");
    assert_eq!(authority.acquire(), Err(AuthorityError::AlreadyOwned));
    assert_eq!(authority.revoke(&first), Ok(()));
    assert_eq!(authority.acquire(), Err(AuthorityError::AuthorityRevoked));
    assert_eq!(authority.inner.lock().unwrap().issued, 1);
}

#[test]
fn dos_autoridades_del_mismo_proceso_no_emiten_identidades_iguales() {
    // Cada adquisición consume un ticket monótono distinto a nivel de
    // proceso: autoridades concurrentes del mismo proceso no generan
    // la misma identidad ni siquiera si sus contadores de emisión
    // coincidieran.
    let a = SessionAuthority::new();
    let b = SessionAuthority::new();
    let id_a = a.acquire().expect("adquisición de A");
    let id_b = b.acquire().expect("adquisición de B");
    assert_ne!(id_a, id_b);

    // Cada una mantiene su exclusión propia: una no sustituye a la otra.
    assert_eq!(a.acquire(), Err(AuthorityError::AlreadyOwned));
    assert_eq!(b.acquire(), Err(AuthorityError::AlreadyOwned));
    assert_eq!(a.with_authority(&id_a, || "A"), Ok("A"));
    assert_eq!(b.with_authority(&id_b, || "B"), Ok("B"));
}

#[test]
fn el_agotamiento_del_contador_de_tickets_falla_de_forma_cerrada() {
    // Determinista, con un contador local de prueba: no se altera el
    // contador global del proceso (`NEXT_INSTANCE`), que permanece
    // disponible para el resto de la suite.
    let agotado = AtomicU64::new(u64::MAX);
    let err = super::assign_ticket(&agotado).expect_err("un contador agotado debe fallar");
    assert_eq!(err.code(), "internalError");
    assert_eq!(
        agotado.load(Ordering::Relaxed),
        u64::MAX,
        "el contador agotado no se modifica"
    );

    // Frontera: el último ticket asignable se concede sin envolver y,
    // una vez alcanzado, la siguiente asignación falla de forma
    // cerrada sin tocar el contador. El ticket concedido es el valor
    // del contador tras el incremento.
    let limite = AtomicU64::new(u64::MAX - 1);
    assert_eq!(super::assign_ticket(&limite), Ok(u64::MAX));
    assert_eq!(limite.load(Ordering::Relaxed), u64::MAX);
    assert!(super::assign_ticket(&limite).is_err());
    assert_eq!(
        limite.load(Ordering::Relaxed),
        u64::MAX,
        "el contador agotado no se modifica"
    );

    // Contadores ordinarios: asignación monótona simple (el ticket es
    // el valor del contador tras el incremento).
    let normal = AtomicU64::new(41);
    assert_eq!(super::assign_ticket(&normal), Ok(42));
    assert_eq!(normal.load(Ordering::Relaxed), 42);
}

// ---------------------------------------------------------------------------
// Identidad criptográfica de sesión (T0.I3.1-B)
// ---------------------------------------------------------------------------

#[test]
fn la_credencial_proviene_de_la_fuente_criptografica_del_sistema() {
    // La fuente real de Windows (BCryptGenRandom con
    // BCRYPT_USE_SYSTEM_PREFERRED_RNG, el RNG preferido del sistema
    // operativo) está cableada y responde: la llamada directa devuelve
    // los 32 bytes solicitados y la adquisición pública los compone en
    // una identidad canónica. Esta prueba verifica el cableado y el
    // formato; **no** afirma propiedades estadísticas sobre el RNG
    // (la seguridad criptográfica no se demuestra con pruebas).
    let bytes = super::random_session_bytes().expect("el RNG del sistema operativo debe responder");
    assert_eq!(bytes.len(), 32);

    let authority = SessionAuthority::new();
    let id = authority
        .acquire()
        .expect("la adquisición con la fuente real debe conceder");
    assert_eq!(id.as_str().len(), 80);
    assert_eq!(id.as_str().parse::<SessionId>(), Ok(id.clone()));
}

#[test]
fn el_formato_de_la_credencial_es_fijo_y_canonico() {
    // Composición verificable con una fuente inyectada (costura de
    // pruebas, privada del módulo): con bytes conocidos, la porción
    // aleatoria de la identidad es exactamente su codificación
    // hexadecimal en minúscula de ancho fijo, y la identidad completa
    // tiene la longitud fija esperada.
    let authority = SessionAuthority::new();
    let id = authority
        .acquire_with(|| Ok([0xabu8; super::RANDOM_BYTES_LEN]))
        .expect("adquisición con fuente inyectada");

    assert_eq!(id.as_str().len(), 80);
    assert_eq!(&id.as_str()[..64], &"ab".repeat(super::RANDOM_BYTES_LEN));
    assert!(
        id.as_str()
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    // Sin separadores ni caracteres de control: toda la identidad es
    // hexadecimal continuo (la codificación de la porción de ticket se
    // fija en la prueba de inyectividad, con tickets conocidos).
    assert!(id.as_str().bytes().all(|b| b.is_ascii_hexdigit()));

    // La identidad canónica emitida se rechaza como «ajena» solo si la
    // autoridad no la concedió: la propia autoridad la reconoce.
    assert_eq!(authority.with_authority(&id, || "mia"), Ok("mia"));
}

#[test]
fn se_rechazan_las_representaciones_no_canonicas() {
    // Caso positivo de control: la representación canónica (80
    // hexadecimales en minúscula) se acepta tal cual.
    assert_eq!(
        "a".repeat(80)
            .parse::<SessionId>()
            .map(|id| id.as_str().to_owned()),
        Ok("a".repeat(80))
    );

    // Cada caso rechaza con la variante estable y su código. El error
    // lleva solo un motivo estático: ni el Display ni el Debug
    // contienen el contenido de la cadena (el token no puede fugarse
    // por errores ni registros).
    let rechazos: Vec<(String, &'static str)> = vec![
        (String::new(), "longitud inesperada"),
        ("a".to_string(), "longitud inesperada"),
        ("a".repeat(79), "longitud inesperada"),
        ("a".repeat(81), "longitud inesperada"),
        ("A".repeat(80), "caracteres inválidos"),
        (format!("{}A", "a".repeat(79)), "caracteres inválidos"),
        ("g".repeat(80), "caracteres inválidos"),
        (format!("0x{}", "0".repeat(78)), "caracteres inválidos"),
        (
            format!("{} {}", "0".repeat(39), "0".repeat(40)),
            "caracteres inválidos",
        ),
        (
            format!("{}-{}", "0".repeat(8), "0".repeat(71)),
            "caracteres inválidos",
        ),
        (format!("{}\n", "a".repeat(79)), "caracteres inválidos"),
        (format!("{}é", "a".repeat(78)), "caracteres inválidos"),
        (format!("\u{1}{}", "0".repeat(79)), "caracteres inválidos"),
    ];
    for (entrada, motivo) in rechazos {
        let err = entrada
            .parse::<SessionId>()
            .expect_err("toda representación no canónica debe rechazar");
        assert_eq!(err, AuthorityError::InvalidIdentity(motivo));
        assert_eq!(err.code(), "invalidIdentity");
        // La comprobación de no filtrado se hace a partir de 8
        // caracteres: por debajo de eso la coincidencia casual no es
        // informativa.
        if entrada.len() >= 8 {
            let visible = format!("{err} {err:?}");
            assert!(
                !visible.contains(&entrada),
                "el error filtra el contenido rechazado"
            );
        }
    }
}

#[test]
fn se_rechaza_una_credencial_ajena_bien_formada() {
    // Flujo futuro de IPC: la capa de comandos convertirá la cadena
    // externa con el conversor estricto y validará la posesión contra
    // la autoridad. Una cadena canónica pero ajena se rechaza con
    // `NotOwner` y cero efectos: la clausura protegida no se ejecuta y
    // el propietario vigente sigue operativo.
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");
    let ajena = foreign_session_id();
    let presentada = ajena
        .as_str()
        .parse::<SessionId>()
        .expect("la cadena ajena es canónica en formato");

    let executed = Cell::new(false);
    assert_eq!(
        authority.with_authority(&presentada, || executed.set(true)),
        Err(AuthorityError::NotOwner)
    );
    assert_eq!(authority.revoke(&presentada), Err(AuthorityError::NotOwner));
    assert!(!executed.get(), "la clausura no debe ejecutarse");
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(owner.as_str().to_string())))
    );
    assert_eq!(
        authority.with_authority(&owner, || "vigente"),
        Ok("vigente")
    );
}

#[test]
fn un_fallo_del_generador_criptografico_no_altera_la_autoridad() {
    // Inyección de fallo limitada a pruebas: la costura es el método
    // privado `acquire_with` (la producción solo pasa la fuente real
    // desde `acquire`; no hay setters globales ni rutas alternativas
    // accesibles desde producción).
    let authority = SessionAuthority::new();
    assert_eq!(snapshot(&authority), Some((AuthorityState::Unowned, None)));

    let err = authority
        .acquire_with(|| {
            Err(AuthorityError::Internal(
                "fallo simulado del generador criptográfico",
            ))
        })
        .expect_err("un fallo del generador debe rechazar la adquisición");

    // Rechazo estable y fail-closed: sin fallback, sin publicar
    // propietario y sin alterar el estado de autoridad ni sus
    // contadores.
    assert_eq!(
        err,
        AuthorityError::Internal("fallo simulado del generador criptográfico")
    );
    assert_eq!(err.code(), "internalError");
    assert_eq!(snapshot(&authority), Some((AuthorityState::Unowned, None)));
    assert_eq!(authority.inner.lock().unwrap().issued, 0);

    // La autoridad no queda envenenada ni bloqueada: una adquisición
    // posterior con la fuente real funciona con normalidad.
    let id = authority
        .acquire()
        .expect("la autoridad sigue operativa tras el fallo");
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Active, Some(id.as_str().to_string())))
    );

    // Con propietario vigente el generador ni siquiera interviene: la
    // adquisición se rechaza por posesión y el propietario no se
    // altera.
    let otro = SessionAuthority::new();
    let propietario = otro.acquire().expect("adquisición");
    let err = otro
        .acquire_with(|| Err(AuthorityError::Internal("fallo simulado")))
        .expect_err("la adquisición concurrente debe rechazar");
    assert_eq!(err, AuthorityError::AlreadyOwned);
    assert_eq!(
        snapshot(&otro),
        Some((
            AuthorityState::Active,
            Some(propietario.as_str().to_string())
        ))
    );
}

#[test]
fn el_debug_de_la_credencial_no_expone_el_token() {
    let authority = SessionAuthority::new();
    let id = authority.acquire().expect("adquisición");
    let token = id.as_str().to_string();
    let debug = format!("{id:?}");

    // Ni el token completo ni ninguna porción contigua de dos o más
    // caracteres aparece en el `Debug` del identificador.
    assert!(!debug.contains(&token), "el Debug filtra el token completo");
    for ventana in token.as_bytes().windows(2) {
        let porcion = std::str::from_utf8(ventana).expect("hex áscii válido");
        assert!(
            !debug.contains(porcion),
            "el Debug filtra una porción del token"
        );
    }

    // Los contenedores que derivan en el `Debug` del identificador
    // tampoco filtran nada.
    assert!(!format!("{:?}", Some(id.clone())).contains(&token));
    assert!(!format!("{:?}", vec![id.clone()]).contains(&token));
}

// ---------------------------------------------------------------------------
// Superficie de errores: códigos estables
// ---------------------------------------------------------------------------

#[test]
fn los_errores_llevan_codigo_estable_camel_case() {
    let cases = [
        (AuthorityError::AlreadyOwned, "alreadyOwned"),
        (AuthorityError::AuthorityRevoked, "authorityRevoked"),
        (AuthorityError::AuthorityInvalidated, "authorityInvalidated"),
        (AuthorityError::NotOwner, "notOwner"),
        (
            AuthorityError::InvalidIdentity("cualquiera"),
            "invalidIdentity",
        ),
        (AuthorityError::Internal("cualquiera"), "internalError"),
    ];
    for (error, code) in cases {
        assert_eq!(error.code(), code);
        // El Display no debe quedar vacío (los mensajes van en español).
        assert!(!error.to_string().is_empty());
    }
}

// ---------------------------------------------------------------------------
// Aislamiento: el núcleo no toca el mundo exterior
// ---------------------------------------------------------------------------

#[test]
fn el_nucleo_no_hace_efectos_externos_durante_la_operacion() {
    // La operación protegida solo observa sus propios efectos: el
    // núcleo no lanza procesos, no abre archivos ni consulta nada
    // externo (verificado estructuralmente: el módulo no importa nada
    // de `engines`, `processes` ni `storage`). Aquí se fija el
    // comportamiento observable: la clausura se ejecuta exactamente
    // una vez y su entorno queda intacto.
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");
    let counter = Arc::new(AtomicUsize::new(0));
    let counter_ref = Arc::clone(&counter);

    for _ in 0..10 {
        assert_eq!(
            authority.with_authority(&owner, || {
                counter_ref.fetch_add(1, Ordering::SeqCst);
            }),
            Ok(())
        );
    }
    assert_eq!(counter.load(Ordering::SeqCst), 10);
}

// ---------------------------------------------------------------------------
// Invalidación iniciada por Rust (T0.I3.1-C): condición terminal
// ---------------------------------------------------------------------------

#[test]
fn la_invalidacion_antes_de_la_primera_adquisicion_bloquea_todo() {
    // Invalidación desde `Unowned`: la condición terminal se sostiene
    // aunque no se hubiera concedido ninguna sesión todavía. Bloquea
    // adquisiciones, operaciones protegidas y revocaciones, con **cero
    // efectos** en las peticiones rechazadas (la clausura no se ejecuta y
    // los contadores quedan inalterados).
    let authority = SessionAuthority::new();
    assert_eq!(snapshot(&authority), Some((AuthorityState::Unowned, None)));

    assert_eq!(authority.invalidate(), Ok(()));
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Invalidated, None))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 0);

    // La adquisición se rechaza con el error estable y su código.
    let err = authority
        .acquire()
        .expect_err("la autoridad invalidada no admite adquisiciones");
    assert_eq!(err, AuthorityError::AuthorityInvalidated);
    assert_eq!(err.code(), "authorityInvalidated");

    // La operación protegida se rechaza con cualquier sesión presentada
    // (también una ajena bien formada): la clausura no se ejecuta.
    let executed = Cell::new(false);
    assert_eq!(
        authority.with_authority(&foreign_session_id(), || executed.set(true)),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert!(!executed.get(), "la clausura no debe ejecutarse");

    // La revocación (mutación) también queda bloqueada.
    assert_eq!(
        authority.revoke(&foreign_session_id()),
        Err(AuthorityError::AuthorityInvalidated)
    );

    // Cero efectos sobre las peticiones rechazadas: ni el estado ni el
    // contador de emisión cambian.
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Invalidated, None))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 0);
}

#[test]
fn la_invalidacion_tras_la_adquisicion_mata_a_la_credencial_vigente() {
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");

    // Invalidación tras la adquisición: la sesión retenida muere con la
    // autoridad (fail-closed) y el estado pasa a terminal sin sesión.
    assert_eq!(authority.invalidate(), Ok(()));
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Invalidated, None))
    );
    // El contador de emisión conserva su valor: la política de
    // adquisición única no se relaja (a lo sumo una emisión por vida).
    assert_eq!(authority.inner.lock().unwrap().issued, 1);

    // La credencial vigente anterior se rechaza: la clausura no se
    // ejecuta (cero efectos).
    let executed = Cell::new(false);
    let err = authority
        .with_authority(&owner, || executed.set(true))
        .expect_err("la credencial vigente ya no lo es tras invalidar");
    assert_eq!(err, AuthorityError::AuthorityInvalidated);
    assert_eq!(err.code(), "authorityInvalidated");
    assert!(!executed.get(), "la clausura no debe ejecutarse");

    // Tampoco se admiten adquisiciones ni revocaciones.
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.revoke(&owner),
        Err(AuthorityError::AuthorityInvalidated)
    );

    assert_eq!(authority.inner.lock().unwrap().issued, 1);
}

#[test]
fn la_invalidacion_repetida_es_idempotente_y_mantiene_el_bloqueo() {
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");

    // Invalidaciones repetidas: la condición terminal ya se sostiene;
    // las llamadas posteriores son sin efecto y devuelven `Ok`.
    assert_eq!(authority.invalidate(), Ok(()));
    assert_eq!(authority.invalidate(), Ok(()));
    assert_eq!(authority.invalidate(), Ok(()));

    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Invalidated, None))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 1);

    // El bloqueo se mantiene íntegro tras la repetición.
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.with_authority(&owner, || "caducada"),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.revoke(&owner),
        Err(AuthorityError::AuthorityInvalidated)
    );
}

#[test]
fn la_invalidacion_posterior_a_la_revocacion_eleva_al_estado_invalidada() {
    // La terminalidad de la revocación no se debilita: una revocación
    // pura conserva su semántica exacta (`acquire` → `AuthorityRevoked`,
    // sin reapertura). Una invalidación posterior eleva la autoridad a
    // `Invalidated` sin reabrir nada: la condición terminal se mantiene
    // y el rechazo pasa al error más específico de la invalidación.
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");
    assert_eq!(authority.revoke(&owner), Ok(()));
    assert_eq!(snapshot(&authority), Some((AuthorityState::Revoked, None)));
    assert_eq!(authority.acquire(), Err(AuthorityError::AuthorityRevoked));

    assert_eq!(authority.invalidate(), Ok(()));
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Invalidated, None))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 1);
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.with_authority(&owner, || "caducada"),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.revoke(&owner),
        Err(AuthorityError::AuthorityInvalidated)
    );
}

#[test]
fn una_adquisicion_antigua_retrasada_tras_invalidar_se_rechaza() {
    let authority = Arc::new(SessionAuthority::new());

    // Petición «antigua» (de una generación JS anterior) encolada detrás
    // de una puerta: el orden lo fija el test, no el planificador (sin
    // sleeps ni relojes; el timeout es solo límite de seguridad).
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<Result<SessionId, AuthorityError>>();
    let old_request = {
        let authority_ref = Arc::clone(&authority);
        thread::spawn(move || {
            gate_rx
                .recv_timeout(SAFETY_TIMEOUT)
                .expect("la señal de ejecución debe llegar (límite de seguridad)");
            let _ = done_tx.send(authority_ref.acquire());
        })
    };

    // Mientras la petición antigua espera, la capa Rust invalida la
    // autoridad (aunque no se hubiera concedido ninguna sesión).
    assert_eq!(authority.invalidate(), Ok(()));

    // Se ejecuta la petición antigua con retraso: se rechaza con el
    // error terminal, sin efecto alguno (no emite identidad).
    gate_tx.send(()).expect("señal de ejecución");
    drop(gate_tx);
    let delayed = done_rx.recv().expect("resultado de la petición antigua");
    old_request
        .join()
        .expect("el hilo antiguo no debe paniquear");

    assert_eq!(delayed, Err(AuthorityError::AuthorityInvalidated));
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Invalidated, None))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 0);
}

#[test]
fn la_invalidacion_concurrente_espera_a_la_operacion_protegida() {
    let authority = Arc::new(SessionAuthority::new());
    let owner = authority.acquire().expect("adquisición");

    // La operación protegida avisa de que está dentro y espera una
    // señal para terminar.
    let (inside_tx, inside_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let owner_for_op = owner.clone();
    let op = {
        let authority_ref = Arc::clone(&authority);
        thread::spawn(move || {
            authority_ref.with_authority(&owner_for_op, || {
                inside_tx.send(()).expect("aviso de entrada");
                release_rx
                    .recv_timeout(SAFETY_TIMEOUT)
                    .expect("señal de salida (límite de seguridad)");
                "operación terminada"
            })
        })
    };

    // La invalidación queda detrás de una puerta: solo se ejecuta cuando
    // el test la abre y su resultado viaja por canal (sin sleeps).
    let (gate_tx, gate_rx) = mpsc::channel::<()>();
    let (attempt_tx, attempt_rx) = mpsc::channel::<()>();
    let (result_tx, result_rx) = mpsc::channel::<Result<(), AuthorityError>>();
    let invalidator = {
        let authority_ref = Arc::clone(&authority);
        thread::spawn(move || {
            gate_rx
                .recv_timeout(SAFETY_TIMEOUT)
                .expect("la puerta debe abrirse (límite de seguridad)");
            attempt_tx.send(()).expect("aviso de intento");
            let _ = result_tx.send(authority_ref.invalidate());
        })
    };

    // La operación entra y ocupa el mutex.
    inside_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la operación debe entrar (límite de seguridad)");
    assert!(
        matches!(authority.inner.try_lock(), Err(TryLockError::WouldBlock)),
        "el mutex interno debe estar tomado durante la operación protegida"
    );

    // Se abre la puerta: la invalidación intenta ejecutarse con la
    // operación aún en vuelo. Se cierra el emisor sobrante: si algo
    // fallara antes de este punto, los hilos en espera se liberarían por
    // desconexión.
    gate_tx.send(()).expect("puerta de invalidación");
    drop(gate_tx);
    attempt_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la invalidación debe intentar (límite de seguridad)");
    // Determinista: la invalidación no puede completar mientras la
    // operación protegida dure (está bloqueada tras el **mismo** mutex:
    // la invalidación no se intercala en mitad de la operación).
    assert!(
        matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "la invalidación concurrente debe esperar a la operación protegida"
    );

    // Se libera la operación: termina completa y solo entonces la
    // invalidación toma el mutex y surte efecto.
    release_tx.send(()).expect("señal de salida");
    drop(release_tx);
    assert_eq!(
        op.join().expect("la operación protegida no debe paniquear"),
        Ok("operación terminada")
    );
    invalidator
        .join()
        .expect("la invalidación no debe paniquear");
    assert_eq!(
        result_rx.recv().expect("resultado de la invalidación"),
        Ok(())
    );

    // Estado final: invalidada, con exactamente una identidad emitida y
    // ninguna sesión vigente. La operación ya terminada no se deshace:
    // la invalidación surte efecto en la siguiente toma de bloqueo.
    assert_eq!(
        snapshot(&authority),
        Some((AuthorityState::Invalidated, None))
    );
    assert_eq!(authority.inner.lock().unwrap().issued, 1);
    assert_eq!(
        authority.with_authority(&owner, || "caducada"),
        Err(AuthorityError::AuthorityInvalidated)
    );
}

#[test]
fn la_invalidacion_falla_de_forma_cerrada_con_internos_corruptos() {
    // Caso 1: mutex envenenado. Un pánico dentro de la clausura
    // protegida lo envenena; la invalidación reporta `Internal`
    // (fail-closed) sin reparar ni enmascarar nada.
    let authority = SessionAuthority::new();
    let owner = authority.acquire().expect("adquisición");
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        authority.with_authority(&owner, || panic!("fallo interno simulado"))
    }));
    assert!(outcome.is_err(), "el pánico debe desenrollarse");
    assert!(authority.inner.is_poisoned());
    assert_eq!(
        authority.invalidate(),
        Err(AuthorityError::Internal("mutex envenenado"))
    );
    assert_eq!(authority.invalidate().unwrap_err().code(), "internalError");

    // Caso 2: estado ambiguo (Active sin identidad). La invalidación
    // reporta `Internal` sin adivinar: el estado corrupto sigue ahí.
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Active; // session sigue siendo None
    }
    assert_eq!(
        authority.invalidate(),
        Err(AuthorityError::Internal(
            "estado ambiguo: propietario vigente sin identidad"
        ))
    );
    assert_eq!(snapshot(&authority), Some((AuthorityState::Active, None)));

    // Caso 3: Invalidated reteniendo sesión (corrupción del invariante
    // nuevo: la invalidación descarta la sesión retenida).
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Invalidated;
        inner.session = Some(foreign_session_id());
    }
    assert_eq!(
        authority.invalidate(),
        Err(AuthorityError::Internal(
            "estado ambiguo: invalidada con sesión retenida"
        ))
    );

    // Caso 4: Invalidated con más de una identidad emitida: la política
    // de adquisición única se conserva también en el estado nuevo.
    let authority = SessionAuthority::new();
    {
        let mut inner = authority.inner.lock().unwrap();
        inner.state = AuthorityState::Invalidated;
        inner.issued = 2;
    }
    assert_eq!(
        authority.invalidate(),
        Err(AuthorityError::Internal(
            "estado ambiguo: invalidada con más de una identidad emitida"
        ))
    );
    assert_eq!(
        authority.inner.lock().unwrap().issued,
        2,
        "el contador corrupto no se toca"
    );
}
