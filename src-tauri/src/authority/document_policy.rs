//! Política conservadora de documento único legítimo (T0.I3.1-D).
//!
//! # Objeto y viabilidad (investigación sobre fuentes instaladas)
//!
//! Este submódulo implementa el **componente aislado** de la política que
//! vincula el documento local legítimo del proceso y, ante toda transición
//! incompatible, **invalida de forma permanente** la autoridad de sesión
//! ([`SessionAuthority::invalidate`]). No se cablea al builder, no registra
//! comandos IPC, no lee configuración y no modifica contratos existentes:
//! su consumidor futuro (el cableado de ciclo de vida) decidirá cuándo y
//! cómo invocar [`SingleDocumentPolicy::decide`].
//!
//! La viabilidad del mecanismo de veto se contrastó exclusivamente contra
//! las fuentes **instaladas** (tauri 2.12.7, tauri-runtime-wry 2.12.5,
//! wry 0.57.4) y la referencia oficial de eventos de navegación de
//! WebView2:
//!
//! - Tauri expone `WebviewBuilder::on_navigation(Fn(&Url) -> bool)`, que se
//!   encadena con los plugins y, vía tauri-runtime-wry, instala el
//!   `navigation_handler` de wry.
//! - wry solo cablea `NavigationStarting` cuando existe ese handler, y su
//!   callback ejecuta `SetCancel(!allow)`: devolver `false` cancela la
//!   navegación y **conserva intacta la página actual**. El canal cubre
//!   clics de enlace, navegación programática (`location.href`,
//!   `location.assign`, `location.replace`, envío de formularios) y
//!   redirecciones (cada salto vuelve a disparar el evento).
//! - Las navegaciones **dentro del mismo documento** (enrutado cliente de
//!   una SPA, `pushState`, fragmentos) **no generan** `NavigationStarting`:
//!   la navegación interna de React, StrictMode y el HMR de Vite
//!   (sustitución de módulos dentro del mismo documento) no producen
//!   eventos y la política permanece inerte.
//! - Las ventanas nuevas se atienden por un canal **distinto**
//!   (`NewWindowRequested` → `on_new_window`): wry siempre lo cablea y, sin
//!   handler, marca la solicitud como atendida sin crear ventana (veto por
//!   defecto). La política vetaba además toda navegación de un webview
//!   distinto del esperado.
//!
//! # Máquina de estados
//!
//! - [`DocumentPolicyState::Pending`]: ningún documento enlazado. Solo la
//!   primera navegación del webview esperado a la URL legítima se autoriza
//!   (enlace del documento). Cualquier otra navegación es una transición
//!   incompatible: se veta e invalida la autoridad.
//! - [`DocumentPolicyState::Authorized`]: documento legítimo enlazado.
//!   **Documento congelado**: toda navegación posterior (aun a la misma
//!   URL —intento de recarga completa— o desde otro webview) se veta e
//!   invalida la autoridad.
//! - [`DocumentPolicyState::Invalidated`]: estado terminal. La autoridad
//!   murió; recuperarla exige un reinicio completo de la aplicación. Toda
//!   navegación se veta sin cambios adicionales.
//!
//! # Punto de invalidación sincronizado
//!
//! La invalidación ([`SessionAuthority::invalidate`]) se coordina por el
//! **mismo mutex** que protege las operaciones autorizadas: las operaciones
//! protegidas ya en vuelo **terminan** y las posteriores a la invalidación
//! se rechazan ([`super::AuthorityError::AuthorityInvalidated`]). La política
//! sostiene su propio bloqueo durante la invalidación (orden de bloqueos:
//! política → autoridad; la autoridad nunca toma el bloqueo de la política,
//! así que no hay deadlock posible). La espera está acotada: la autoridad
//! no hace E/S y sus clausuras protegidas son mutaciones breves en memoria.
//! No hay FIFO cruzado demostrado entre los eventos de WebView2 y los
//! comandos IPC (límite del módulo padre), de modo que la política **no
//! depende** de un orden cruzado de canales: la garantía es el mutex de la
//! autoridad, no el orden de los eventos.
//!
//! # Garantías
//!
//! - **Documento único legítimo por proceso**: solo el webview esperado con
//!   la URL legítima (igualdad estricta de [`Url`], ya normalizada) puede
//!   enlazar el documento; cualquier otra combinación es una transición
//!   incompatible (veto + invalidación).
//! - **Documento congelado tras el enlace**: ninguna navegación posterior
//!   sustituye al documento enlazado.
//! - **Invalidación terminal y unidireccional**: la política invalida a la
//!   autoridad, pero **no lee** su estado; una autoridad invalidada por otra
//!   vía no reabre ni relaja a la política (y viceversa: la política no
//!   resucita una autoridad muerta).
//! - **Fail-closed**: una URL legítima inconfigurable hace nacer a la
//!   política invalidada y lleva consigo a la autoridad; un mutex de
//!   política envenenado veta todo e intenta invalidar la autoridad; el
//!   estado terminal no admite recuperación sin reinicio de la app.
//! - **Inerte sin eventos**: mientras no llegue ninguna navegación, la
//!   política no toca a la autoridad ni crea hilos, temporizadores ni E/S.
//!
//! # Aislamiento (ámbito declarado)
//!
//! - No importa nada de `engines`, `processes` ni `storage`; no consulta el
//!   gestor de inferencias ni la base de datos. Su única interacción con el
//!   exterior es la llamada a [`SessionAuthority::invalidate`] y la lectura
//!   de su estado **nunca** (flujo unidireccional).
//! - **No está conectado al IPC ni al builder**: no registra comandos, no
//!   modifica `tauri.conf.json`, no toca los permisos ni la CSP. La
//!   persistencia continúa desactivada.
//! - [`SingleDocumentPolicy::decide`] es síncrono, sin esperas de hilo de
//!   interfaz, sin HTTP ni tareas asíncronas: solo un mutex breve y una
//!   llamada acotada en memoria a la autoridad.
//!
//! # Limitaciones declaradas
//!
//! - **Veto fail-open aguas arriba**: tauri-runtime-wry envuelve el handler
//!   con `url.parse().map(...).unwrap_or(true)`: una URL que el crate `url`
//!   no pueda analizar se permite **sin consultar a la política**. La
//!   garantía «toda navegación pasa por la política» tiene ese hueco en la
//!   pila instalada; verificar sobre un WebView real si llega algún URI
//!   no analizable es un ítem de validación pendiente.
//! - **Pérdida de metadatos del evento**: el callback de wry solo recibe la
//!   URI (`NavigationId`, `IsRedirected` e `IsUserInitiated` se pierden en
//!   el wrapper). La política no puede correlacionar saltos de una misma
//!   redirección (aunque la plataforma conserve el `NavigationId` entre
//!   saltos), ni distinguir usuario/programática/recarga. Consecuencia: una
//!   cadena de redirecciones legítimas hacia una URL **distinta** se vetaría
//!   tras el primer salto; la URL legítima debe servir el documento sin
//!   redirigir.
//! - **Conducta de recarga y carga inicial sin verificar**: si `NavigationStarting`
//!   se dispara (o no) en la recarga (F5, `location.reload()`) y en la carga
//!   inicial, son hechos de plataforma que exigen pruebas sobre un WebView
//!   real. Si la carga inicial no disparara el evento, la primera navegación
//!   legítima posterior enlazaría el documento en su lugar (degradación
//!   documentada, no silenciosa).
//! - **La etiqueta identifica la instancia del webview, no una generación
//!   JS**: la etiqueta por defecto es estable a través de recargas; la
//!   política casa `(etiqueta, URL)` de eventos, nunca generaciones.
//! - **Igualdad estricta de URL** (normalizada por [`Url`]), no de origen ni
//!   de prefijo: cualquier cambio de ruta/esquema/puerto es otro documento.
//! - La recuperación de una autoridad invalidada exige **reinicio completo
//!   de la aplicación** (provisionalmente aceptable para esta tarea).

use std::sync::{Arc, Mutex};

use tauri::Url;

use super::SessionAuthority;

/// Estado de la política de documento único (vista pública, solo lectura).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocumentPolicyState {
    /// Ningún documento enlazado: a la espera de la primera navegación
    /// legítima desde el webview esperado.
    Pending,
    /// Documento legítimo enlazado y **congelado**: toda navegación
    /// posterior es una transición incompatible (veto + invalidación).
    Authorized,
    /// Estado terminal: la autoridad fue invalidada desde la política. La
    /// recuperación exige un reinicio completo de la aplicación; toda
    /// navegación se veta sin cambios adicionales.
    Invalidated,
}

/// Decisión de navegación devuelta por [`SingleDocumentPolicy::decide`].
///
/// `Veto` se traduce, en el cableado futuro, en `false` para el handler de
/// navegación: la plataforma cancela la navegación y conserva intacta la
/// página actual (semántica de `Cancel` de `NavigationStarting`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NavigationDecision {
    /// La plataforma continúa la navegación.
    Allow,
    /// La plataforma cancela la navegación (la página actual se conserva).
    Veto,
}

/// Estado interno protegido por mutex.
struct PolicyInner {
    state: DocumentPolicyState,
    /// Etiqueta del webview esperado (la identifica como **instancia**, no
    /// como generación JS: la etiqueta por defecto es estable a través de
    /// recargas).
    expected_label: String,
    /// URL del documento legítimo, normalizada por [`Url`]. `None` solo en
    /// una política nacida invalidada por una URL legítima
    /// inconfigurable: en ese estado toda decisión se veta sin comparar.
    legitimate_url: Option<Url>,
}

/// Política conservadora de documento único legítimo **por proceso Rust**.
///
/// Una instancia casa `(etiqueta del webview, URL)` contra el webview
/// esperado y el documento legítimo configurados. Barata de crear: sin
/// hilos, sin temporizadores y sin E/S; solo un mutex breve por decisión y
/// la llamada acotada en memoria a [`SessionAuthority::invalidate`] en las
/// transiciones incompatibles.
pub struct SingleDocumentPolicy {
    inner: Mutex<PolicyInner>,
    authority: Arc<SessionAuthority>,
}

impl SingleDocumentPolicy {
    /// Crea la política para el webview `expected_label` y el documento
    /// legítimo dado por `legitimate_url` (cadena que se normaliza con
    /// [`Url::parse`]).
    ///
    /// **Fail-closed con configuración inválida**: si `legitimate_url` no
    /// puede analizarse, la política nace en [`DocumentPolicyState::Invalidated`]
    /// y **lleva consigo a la autoridad** ([`SessionAuthority::invalidate`],
    /// cuyo resultado se ignora: si fallara, la autoridad ya estaría rota y
    /// rechazaría todo con [`super::AuthorityError::Internal`]). Sin documento
    /// legítimo enlazable no debe concederse autoridad alguna.
    pub fn new(
        authority: Arc<SessionAuthority>,
        expected_label: impl Into<String>,
        legitimate_url: &str,
    ) -> Self {
        match Url::parse(legitimate_url) {
            Ok(url) => Self {
                inner: Mutex::new(PolicyInner {
                    state: DocumentPolicyState::Pending,
                    expected_label: expected_label.into(),
                    legitimate_url: Some(url),
                }),
                authority,
            },
            Err(_) => {
                let _ = authority.invalidate();
                Self {
                    inner: Mutex::new(PolicyInner {
                        state: DocumentPolicyState::Invalidated,
                        expected_label: expected_label.into(),
                        legitimate_url: None,
                    }),
                    authority,
                }
            }
        }
    }

    /// Decide una navegación observada en el webview `webview_label` hacia
    /// `url`.
    ///
    /// Reglas (ver la máquina de estados de la cabecera del módulo):
    ///
    /// - [`DocumentPolicyState::Invalidated`]: [`NavigationDecision::Veto`]
    ///   sin cambios adicionales (la autoridad ya está muerta; no se
    ///   re-invalida: [`SessionAuthority::invalidate`] es idempotente y no
    ///   hay nada que hacer).
    /// - [`DocumentPolicyState::Pending`] + webview esperado + URL
    ///   legítima: el documento se enlaza, el estado pasa a
    ///   [`DocumentPolicyState::Authorized`] y la navegación se autoriza
    ///   ([`NavigationDecision::Allow`]). Es la carga inicial legítima.
    /// - Cualquier otra combinación (documento ajeno, webview no esperado,
    ///   o toda navegación posterior al enlace —incluida la misma URL, un
    ///   intento de recarga completa—): **transición incompatible**. Se
    ///   veta la navegación y se invalida la autoridad.
    ///
    /// # Sincronización y fallos internos
    ///
    /// La invalidación se ejecuta **sosteniendo el bloqueo de la política**
    /// (orden de bloqueos: política → autoridad; la autoridad nunca toma el
    /// bloqueo de la política, luego no hay deadlock). El mutex de la
    /// autoridad es el punto de invalidación sincronizado: una operación
    /// protegida en vuelo termina y las posteriores se rechazan. Si la
    /// política ya no puede garantizar nada (mutex propio envenenado), la
    /// decisión es [`NavigationDecision::Veto`] y se intenta invalidar la
    /// autoridad (fail-closed; el resultado se ignora porque una autoridad
    /// rota rechazaría todo con [`super::AuthorityError::Internal`]).
    pub fn decide(&self, webview_label: &str, url: &Url) -> NavigationDecision {
        let mut inner = match self.inner.lock() {
            Ok(guard) => guard,
            // Fail-closed: mutex de política envenenado. La política ya no
            // puede decidir: se veta e intenta invalidar la autoridad.
            Err(_) => {
                let _ = self.authority.invalidate();
                return NavigationDecision::Veto;
            }
        };

        // Estado terminal: veto sin cambios (idempotente, sin re-invalidar).
        if inner.state == DocumentPolicyState::Invalidated {
            return NavigationDecision::Veto;
        }

        // Solo en Pending, desde el webview esperado y hacia la URL
        // legítima, la navegación es compatible (enlace del documento).
        let compatible = inner.state == DocumentPolicyState::Pending
            && webview_label == inner.expected_label
            && inner
                .legitimate_url
                .as_ref()
                .is_some_and(|legitimate| legitimate == url);

        if compatible {
            // Primera navegación legítima: documento enlazado y autorisé.
            inner.state = DocumentPolicyState::Authorized;
            return NavigationDecision::Allow;
        }

        // Transición incompatible: veto + invalidación terminal. El
        // resultado de `invalidate` se ignora de forma deliberada (fail-
        // closed): si la autoridad estuviera rota, ya rechazaría todo con
        // `Internal`; la política pasa a terminal en cualquier caso.
        let _ = self.authority.invalidate();
        inner.state = DocumentPolicyState::Invalidated;
        NavigationDecision::Veto
    }

    /// Estado actual de la política (vista de solo lectura para
    /// diagnósticos y pruebas). Un mutex envenenado se reporta como
    /// [`DocumentPolicyState::Invalidated`]: fail-closed, la política ya no
    /// garantiza nada.
    pub fn state(&self) -> DocumentPolicyState {
        match self.inner.lock() {
            Ok(inner) => inner.state,
            Err(_) => DocumentPolicyState::Invalidated,
        }
    }
}

#[cfg(test)]
mod tests;
