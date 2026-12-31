//! Pruebas del componente aislado de política de documento único
//! (T0.I3.1-D).
//!
//! Convenciones de esta suite (idénticas a las del núcleo padre):
//!
//! - **Deterministas**: la concurrencia se coordina con `Barrier` y
//!   canales (`mpsc`), nunca con sleeps ni relojes. El orden de los pasos
//!   lo fija el propio test; `recv_timeout` es solo un límite de seguridad.
//! - **Fail-closed observable**: cada veto se comprueba por su variante,
//!   el estado de la política y los efectos terminales sobre la autoridad.
//! - Los helpers acceden a internos del módulo a propósito: el componente
//!   es aislado y sus invariantes solo pueden verificarse desde dentro.
//! - Las decisiones de la política se prueban con URLs fijas; la conducta
//!   de plataforma (recargas, carga inicial, URI no analizables) exige
//!   pruebas sobre un WebView real y **no** se da por verificada aquí.

use std::sync::mpsc;
use std::sync::{Arc, Barrier, Mutex, TryLockError};
use std::thread;
use std::time::Duration;

use tauri::Url;

use super::{DocumentPolicyState, NavigationDecision, SingleDocumentPolicy};
use crate::authority::{AuthorityError, AuthorityState, SessionAuthority};

/// Límite de seguridad para las esperas por canal en las pruebas
/// concurrentes: en el funcionamiento normal nunca se dispara (la
/// sincronización la hacen las señales, no el tiempo de espera); solo se
/// alcanza ante una regresión, con lo que la prueba falla de forma
/// llamativa en lugar de bloquearse indefinidamente.
const SAFETY_TIMEOUT: Duration = Duration::from_secs(5);

/// Etiqueta del webview esperado en las pruebas (la real es la de la
/// configuración: `main`, estable a través de recargas).
const LABEL: &str = "main";

/// URL legítima de las pruebas (la de desarrollo: `devUrl` de la
/// configuración).
const LEGITIMATE_URL: &str = "http://localhost:1420";

/// Analiza una URL de prueba (falla de forma llamativa si la cadena no es
/// una URL absoluta válida).
fn url_of(raw: &str) -> Url {
    Url::parse(raw).expect("URL de prueba bien formada")
}

/// La URL legítima normalizada.
fn legitimate_url() -> Url {
    url_of(LEGITIMATE_URL)
}

/// Una URL ajena al documento legítimo (otro origen y otra ruta).
fn foreign_url() -> Url {
    url_of("http://ajeno.example/pagina")
}

/// Estado de la autoridad leído directamente del interno (solo pruebas).
/// Un mutex envenenado se reporta como [`AuthorityState::Invalidated`]: a
/// partir de ahí la autoridad rechaza todo, que es lo que afirman las
/// pruebas de fallo interno.
fn authority_state(authority: &SessionAuthority) -> AuthorityState {
    authority
        .inner
        .lock()
        .map(|inner| inner.state)
        .unwrap_or(AuthorityState::Invalidated)
}

// ---------------------------------------------------------------------------
// Nacimiento e inercia: sin eventos, la política no toca a la autoridad
// ---------------------------------------------------------------------------

#[test]
fn la_politica_nace_pendiente_sin_efectos_sobre_la_autoridad() {
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    assert_eq!(policy.state(), DocumentPolicyState::Pending);
    // La construcción es inerte: sin navegación alguna, la autoridad no se
    // toca (analogía de StrictMode/HMR: sin eventos, sin efectos).
    assert_eq!(authority_state(&authority), AuthorityState::Unowned);
}

#[test]
fn la_primera_navegacion_legitima_se_autoriza_y_enlaza_el_documento() {
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    // La carga inicial legítima (webview esperado + URL legítima) se
    // autoriza y enlaza el documento.
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Allow
    );
    assert_eq!(policy.state(), DocumentPolicyState::Authorized);

    // Enlazar el documento no concede sesión alguna: la adquisición es
    // competencia del cableado IPC futuro, no de esta política.
    assert_eq!(authority_state(&authority), AuthorityState::Unowned);
}

#[test]
fn las_normalizaciones_equivalentes_de_la_url_legitima_se_autorizan() {
    // Normalización de `Url`: barra final en ruta vacía y host en
    // minúsculas. Cada caso nace de una política fresca (tras el enlace,
    // toda navegación posterior se veta).
    for raw in [
        "http://localhost:1420",
        "http://localhost:1420/",
        "http://LOCALHOST:1420",
    ] {
        let authority = Arc::new(SessionAuthority::new());
        let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);
        assert_eq!(
            policy.decide(LABEL, &url_of(raw)),
            NavigationDecision::Allow,
            "debía autorizar la normalización equivalente: {raw}"
        );
    }

    // Otra ruta del mismo origen **no** es el documento legítimo: la
    // igualdad es estricta (URL completa normalizada), no de origen.
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);
    assert_eq!(
        policy.decide(LABEL, &url_of("http://localhost:1420/otra")),
        NavigationDecision::Veto
    );
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
}

// ---------------------------------------------------------------------------
// Transiciones incompatibles: veto + invalidación terminal
// ---------------------------------------------------------------------------

#[test]
fn la_navegacion_a_un_documento_ajeno_se_veta_e_invalida_la_autoridad() {
    let authority = Arc::new(SessionAuthority::new());
    let owner = authority.acquire().expect("adquisición");
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    // Un documento ajeno antes del enlace legítimo es una transición
    // incompatible: se veta y la autoridad muere.
    assert_eq!(
        policy.decide(LABEL, &foreign_url()),
        NavigationDecision::Veto
    );
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);

    // Efecto terminal sobre la autoridad: adquisiciones, operaciones
    // protegidas (aun con la sesión vigente anterior) y revocaciones se
    // rechazan con el error estable.
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.with_authority(&owner, || "ejecutada"),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.revoke(&owner),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
}

#[test]
fn toda_navegacion_posterior_al_enlace_se_veta_aun_con_la_misma_url_legitima() {
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    // Enlace del documento legítimo.
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Allow
    );

    // Intento de recarga completa: la misma URL ya no es compatible, el
    // documento está congelado. (Si la plataforma dispara el evento en la
    // recarga —ítem de validación con WebView real—, el intento se veta.)
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Veto
    );
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
}

#[test]
fn la_navegacion_a_otro_documento_tras_el_enlace_se_veta_e_invalida() {
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Allow
    );
    // Tras el enlace, cualquier otra URL sustituiría el documento: se
    // veta e invalida (p. ej., una redirección legítima hacia una URL
    // distinta —limitación declarada: el `NavigationId` se pierde en el
    // wrapper de wry y no puede correlacionarse los saltos—).
    assert_eq!(
        policy.decide(LABEL, &foreign_url()),
        NavigationDecision::Veto
    );
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
}

#[test]
fn la_navegacion_de_otro_webview_en_pendiente_se_veta_e_invalida() {
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    // Un webview distinto del esperado no puede enlazar el documento, ni
    // siquiera hacia la URL legítima: violación de topología (la app
    // declara un único webview) → veto + invalidación.
    assert_eq!(
        policy.decide("otro-webview", &legitimate_url()),
        NavigationDecision::Veto
    );
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
}

#[test]
fn la_navegacion_de_otro_webview_tras_el_enlace_se_veta_e_invalida() {
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Allow
    );
    // Tras el enlace, la navegación de un segundo webview (p. ej., una
    // ventana nueva que llegara por otro canal) también es incompatible.
    assert_eq!(
        policy.decide("otro-webview", &legitimate_url()),
        NavigationDecision::Veto
    );
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
}

#[test]
fn la_politica_invalidada_es_terminal_y_veta_todo_sin_cambios() {
    let authority = Arc::new(SessionAuthority::new());
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    // Invalidación por documento ajeno.
    assert_eq!(
        policy.decide(LABEL, &foreign_url()),
        NavigationDecision::Veto
    );

    // Estado terminal: toda navegación posterior se veta sin cambios
    // adicionales (la autoridad ya está muerta; no se re-invalida).
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Veto
    );
    assert_eq!(
        policy.decide("otro-webview", &foreign_url()),
        NavigationDecision::Veto
    );
    assert_eq!(
        policy.decide("otro-webview", &legitimate_url()),
        NavigationDecision::Veto
    );
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::AuthorityInvalidated)
    );
}

// ---------------------------------------------------------------------------
// Fallos internos y configuración inválida: fail-closed
// ---------------------------------------------------------------------------

#[test]
fn la_url_legitima_inconfigurable_nace_invalidada_y_mata_la_autoridad() {
    let authority = Arc::new(SessionAuthority::new());
    // Una URL legítima que no puede analizarse (sin esquema) hace nacer a
    // la política invalidada: sin documento enlazable no debe concederse
    // autoridad alguna.
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, "no-es-un-url");

    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    // Fail-closed en la construcción: la autoridad (que estaba `Unowned`)
    // murió al nacer la política.
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);

    // Toda navegación se veta, incluso la que parecía legítima.
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Veto
    );
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::AuthorityInvalidated)
    );
}

#[test]
fn el_mutex_de_politica_envenenado_falla_de_forma_cerrada() {
    let authority = Arc::new(SessionAuthority::new());
    let owner = authority.acquire().expect("adquisición");
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    // Un pánico con el bloqueo tomado envenena el mutex de la política. Se
    // captura únicamente con `catch_unwind` (mismo mecanismo que la suite
    // padre): no se modifica el hook de pánico global.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = policy.inner.lock().unwrap();
        panic!("fallo interno simulado");
    }));
    assert!(outcome.is_err(), "el pánico debe desenrollarse");
    assert!(policy.inner.is_poisoned());

    // Fail-closed: la decisión se veta e intenta invalidar la autoridad
    // (que estaba `Active` y pasa a `Invalidated`).
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Veto
    );
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);

    // La vista de estado también es terminal con el mutex envenenado.
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    // La operación protegida con la sesión anterior queda rechazada.
    assert_eq!(
        authority.with_authority(&owner, || "ejecutada"),
        Err(AuthorityError::AuthorityInvalidated)
    );
}

#[test]
fn la_politica_no_lee_el_estado_de_la_autoridad() {
    let authority = Arc::new(SessionAuthority::new());
    // Invalidación externa (otro componente de ciclo de vida futuro) antes
    // de que la política vea ningún evento.
    authority.invalidate().expect("invalidación externa");
    let policy = SingleDocumentPolicy::new(Arc::clone(&authority), LABEL, LEGITIMATE_URL);

    // Flujo unidireccional: la política no consulta a la autoridad. La
    // navegación legítima enlaza el documento con igual efecto, mientras la
    // autoridad permanece muerta (ninguna operación de sesión prosperará).
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Allow
    );
    assert_eq!(policy.state(), DocumentPolicyState::Authorized);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
}

// ---------------------------------------------------------------------------
// Concurrencia determinista: punto de invalidación sincronizado
// ---------------------------------------------------------------------------

#[test]
fn la_invalidacion_de_politica_se_sincroniza_con_la_operacion_protegida_en_curso() {
    let authority = Arc::new(SessionAuthority::new());
    let owner = authority.acquire().expect("adquisición");
    let policy = Arc::new(SingleDocumentPolicy::new(
        Arc::clone(&authority),
        LABEL,
        LEGITIMATE_URL,
    ));
    assert_eq!(
        policy.decide(LABEL, &legitimate_url()),
        NavigationDecision::Allow
    );

    // La operación protegida ocupa el mutex de la autoridad y espera una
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

    // La operación entra y ocupa el mutex (espera con límite de seguridad).
    inside_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la operación debe entrar (límite de seguridad)");
    assert!(
        matches!(authority.inner.try_lock(), Err(TryLockError::WouldBlock)),
        "el mutex interno debe estar tomado durante la operación protegida"
    );

    // La decisión incompatible se lanza en otro hilo SOLO DESPUÉS de
    // confirmar que la operación protegida sostiene el mutex: así el
    // punto de sincronización es determinista y la decisión compite por
    // un mutex ya tomado. Si se lanzara antes, el planificador podría
    // ejecutar la decisión primero: `decide` invalidaría la autoridad
    // antes de que la operación entrara y la clausura protegida ni se
    // ejecutaría (el aviso de entrada nunca llegaría).
    let (attempt_tx, attempt_rx) = mpsc::channel::<()>();
    let (result_tx, result_rx) = mpsc::channel::<NavigationDecision>();
    let decider = {
        let policy_ref = Arc::clone(&policy);
        thread::spawn(move || {
            attempt_tx.send(()).expect("aviso de intento");
            let decision = policy_ref.decide(LABEL, &foreign_url());
            let _ = result_tx.send(decision);
        })
    };

    // La decisión intenta ejecutarse con la operación aún en vuelo: no
    // puede completar (está bloqueada detrás del mutex de la autoridad).
    attempt_rx
        .recv_timeout(SAFETY_TIMEOUT)
        .expect("la decisión debe intentar (límite de seguridad)");
    assert!(
        matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "la decisión debe esperar a la operación protegida en vuelo"
    );

    // Se libera la operación: termina completa y solo entonces la
    // invalidación surte efecto (el mutex de la autoridad es el punto de
    // sincronización).
    release_tx.send(()).expect("señal de salida");
    drop(release_tx);
    assert_eq!(
        op.join().expect("la operación protegida no debe paniquear"),
        Ok("operación terminada")
    );
    decider.join().expect("la decisión no debe paniquear");
    assert_eq!(
        result_rx.recv().expect("resultado de la decisión"),
        NavigationDecision::Veto
    );

    // Estado final: política terminal, autoridad muerta y las operaciones
    // posteriores rechazadas con la sesión vigente anterior.
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
    assert_eq!(
        authority.with_authority(&owner, || "caducada"),
        Err(AuthorityError::AuthorityInvalidated)
    );
    assert_eq!(
        authority.acquire(),
        Err(AuthorityError::AuthorityInvalidated)
    );
}

#[test]
fn entre_navegaciones_concurrentes_solo_la_primera_legitima_se_autoriza() {
    const THREADS: usize = 8;
    let authority = Arc::new(SessionAuthority::new());
    authority.acquire().expect("adquisición");
    let policy = Arc::new(SingleDocumentPolicy::new(
        Arc::clone(&authority),
        LABEL,
        LEGITIMATE_URL,
    ));

    // Todas las decisiones se lanzan a la vez (barrera, sin sleeps). El
    // mutex de la política serializa: exactamente una navegación enlaza el
    // documento (`Allow`) y el resto encuentra el documento congelado
    // (`Veto` + invalidación).
    let barrier = Arc::new(Barrier::new(THREADS));
    let decisions = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::with_capacity(THREADS);
    for _ in 0..THREADS {
        let policy_ref = Arc::clone(&policy);
        let barrier = Arc::clone(&barrier);
        let decisions = Arc::clone(&decisions);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let decision = policy_ref.decide(LABEL, &legitimate_url());
            decisions.lock().unwrap().push(decision);
        }));
    }
    for handle in handles {
        handle.join().expect("la decisión no debe paniquear");
    }

    let decisions = decisions.lock().unwrap();
    assert_eq!(
        decisions
            .iter()
            .filter(|decision| **decision == NavigationDecision::Allow)
            .count(),
        1,
        "solo la primera navegación legítima concurrente puede enlazar"
    );
    assert_eq!(
        decisions
            .iter()
            .filter(|decision| **decision == NavigationDecision::Veto)
            .count(),
        THREADS - 1
    );
    drop(decisions);
    assert_eq!(policy.state(), DocumentPolicyState::Invalidated);
    assert_eq!(authority_state(&authority), AuthorityState::Invalidated);
}
