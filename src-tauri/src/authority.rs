//! Núcleo aislado de autoridad de sesión (T0.I3.1-A, T0.I3.1-B y
//! T0.I3.1-C).
//!
//! # Objeto y decisión obligatoria
//!
//! Este módulo implementa la **máquina de estados mínima** que decide qué
//! sesión ostenta autoridad durante la vida de una instancia de
//! [`SessionAuthority`], y expone una operación que valida la autoridad y
//! **ejecuta** la mutación bajo la misma garantía de exclusión.
//!
//! El mecanismo «la última adquisición gana» queda **expresamente
//! rechazado** (decisión de la tarea): aquí rige una **política
//! conservadora de adquisición única durante la vida de la instancia de
//! autoridad**. Una vez concedida una sesión, ninguna adquisición
//! posterior puede sustituirla automáticamente, aunque proceda de una
//! generación JS diferente. La futura transferencia entre generaciones
//! queda fuera de esta tarea: no hay transferencia automática, no hay
//! reapertura, no hay reintentos ni mecanismos de recuperación implícitos.
//!
//! # Máquina de estados
//!
//! - [`AuthorityState::Unowned`]: ninguna sesión ha sido concedida. Solo
//!   aquí puede concederse una adquisición (de forma atómica, bajo el
//!   mutex).
//! - [`AuthorityState::Active`]: hay una sesión concedida y vigente. Las
//!   adquisiciones posteriores se rechazan (`AlreadyOwned`) **sin alterar
//!   al propietario existente**. Las operaciones protegidas exigen la
//!   sesión vigente.
//! - [`AuthorityState::Revoked`]: la sesión vigente fue revocada
//!   explícitamente por su propietario. Estado terminal: la política de
//!   adquisición única no admite reapertura, de modo que una adquisición
//!   posterior también se rechaza (`AuthorityRevoked`).
//! - [`AuthorityState::Invalidated`]: la autoridad fue invalidada desde la
//!   capa Rust ([`SessionAuthority::invalidate`], T0.I3.1-C). Estado
//!   terminal que **prevalece sobre** cualquier estado anterior: ya no se
//!   admite ninguna adquisición (`AuthorityInvalidated`), operación
//!   protegida ni revocación, aunque antes de invalidar no se hubiera
//!   concedido ninguna sesión. Idempotente: invalidar de nuevo no tiene
//!   efecto.
//!
//! # Invalidation iniciada por Rust (T0.I3.1-C)
//!
//! [`SessionAuthority::invalidate`] es una **capacidad interna**: no
//! recibe sesión, no depende de la cooperación del JS (esta tarea no
//! registra comandos IPC) y se coordina por el **mismo mutex** que protege
//! las operaciones autorizadas: no puede intercalarse en mitad de una
//! operación protegida y un mutex envenenado se reporta como
//! [`AuthorityError::Internal`] (fail-closed). Transición **todo estado →
//! [`AuthorityState::Invalidated`]**, descartando la sesión retenida si la
//! hubiera (fail-closed: la credencial muere con la autoridad). No cancela
//! inferencias ni toca la base de datos: solo altera el estado en memoria.
//!
//! ## Límite de cableado (declarado, §5 de la tarea)
//!
//! **No se cablean** callbacks reales de Tauri (carga de página,
//! navegación, destrucción de ventana). La evidencia de las APIs
//! instaladas (tauri 2.12.7, tauri-runtime-wry 2.12.5, wry 0.57.4) muestra
//! que los eventos IPC de WebView2 (`WebMessageReceived`), los eventos de
//! carga de página (`ContentLoading`/`NavigationCompleted`) y los eventos
//! de ventana de tao (`Destroyed`) son canales de despacho **distintos sin
//! un FIFO cruzado documentado**, y que los comandos asíncronos se
//! ejecutan de forma independiente (`async_runtime::spawn`). No puede
//! demostrarse que los callbacks de ciclo de vida se ejecuten antes o
//! después que los comandos IPC pendientes. **Garantía que falta para
//! autorizar el cableado**: una garantía (o mecanismo demostrado) de que la
//! invalidación surte efecto antes de que un contexto rancio pueda alcanzar
//! de nuevo a la autoridad tras un reload o una destrucción.
//!
//! # Garantías
//!
//! - **Sin TOCTOU**: [`SessionAuthority::with_authority`] valida la
//!   sesión y ejecuta la clausura protegida **con el mismo bloqueo
//!   tomado una sola vez**. No existe ventana entre «comprobar» y
//!   «ejecutar», y ninguna adquisición ni revocación puede intercalarse
//!   en mitad de una operación protegida.
//! - **Fail-closed**: un mutex envenenado (p. ej., un pánico dentro de la
//!   clausura protegida), un estado ambiguo o cualquier inconsistencia
//!   interna se reportan como [`AuthorityError::Internal`] y **la
//!   operación no se ejecuta**. No se repara nada, no se recupera nada y
//!   el propietario no se restaura.
//! - **Invalidación terminal**: [`SessionAuthority::invalidate`] bloquea
//!   de forma permanente adquisiciones y mutaciones desde la capa Rust,
//!   **aunque no se hubiera concedido aún ninguna sesión** y sin exigir
//!   cooperación del JS. Coordinada por el mismo mutex de las operaciones
//!   protegidas; idempotente.
//! - **Identidades criptográficas y no reutilizables**: la porción
//!   aleatoria de cada identidad son 32 bytes de
//!   [`random_session_bytes`] (`BCryptGenRandom` con
//!   `BCRYPT_USE_SYSTEM_PREFERRED_RNG`, el RNG preferido del
//!   sistema operativo). La identidad completa es una cadena de 80
//!   caracteres hexadecimales en minúscula (64 de la porción
//!   aleatoria + 16 del ticket de instancia, de ancho fijo), apta
//!   para transporte por IPC (sin separadores, sin caracteres de
//!   control y de longitud acotada). La no reutilización **dentro
//!   del proceso** la garantiza el ticket monótono (ticket de
//!   instancia a nivel de proceso y contador de emisión por
//!   instancia): la porción de ticket de dos identidades del mismo
//!   proceso no puede coincidir, con independencia del generador.
//! - **Sin fallback inseguro**: si el generador criptográfico
//!   falla, la adquisición se rechaza y **no se publica
//!   propietario ni se altera el estado de autoridad**. No existe
//!   fuente de entropía alternativa (ni reloj, ni hash, ni
//!   contador como entropía, ni generador casero).
//!
//! # Aislamiento (ámbito declarado)
//!
//! - El módulo **no importa nada** de `engines`, `processes` ni
//!   `storage`, y no consulta el gestor de inferencias: no cancela
//!   inferencias ni toca la base de datos. Su única interacción con el
//!   exterior es la llamada al RNG del sistema operativo
//!   (`BCryptGenRandom`, `bcrypt.dll`) al emitir una identidad; no hace
//!   E/S de archivos, red ni procesos.
//! - **No está conectado al IPC**: no registra comandos ni modifica
//!   contratos existentes. La persistencia continúa desactivada.
//! - La clausura de `with_authority` se ejecuta con el bloqueo tomado:
//!   **no debe volver a llamar a la autoridad** (el mutex de `std` no es
//!   reentrante; una llamada reentrante sería un deadlock). El bloqueo se
//!   sostiene durante toda la clausura, que debe ser **síncrona y
//!   acotada** (sin `await`, sin esperas ilimitadas). Desde T0.I3.2-A
//!   admite trabajo local acotado en el hilo de bloqueo —p. ej., la
//!   transacción SQLite de `storage::guarded`—: es lo que elimina la
//!   ventana entre validar la credencial y escribir. En la adquisición, el
//!   bloqueo también se sostiene durante la llamada acotada al RNG del
//!   sistema operativo.
//!
//! # Limitaciones declaradas
//!
//! - **No se demuestra la legitimidad del solicitante**: un token
//!   impredecible no prueba por sí solo que el contexto JS que
//!   solicita la primera adquisición sea el propietario legítimo. La
//!   primitiva de invalidación ([`SessionAuthority::invalidate`]) aporta
//!   el bloque terminal, pero su **cableado a los callbacks reales de
//!   ciclo de vida queda pendiente** (límite de cableado arriba): no se
//!   puede demostrar que se ejecuten antes o después que los comandos IPC
//!   pendientes. La vinculación al propietario legítimo y la revocación
//!   durante reload/HMR deben resolverse **antes** de registrar comandos
//!   IPC; hasta entonces este módulo no debe exponerse por IPC.
//! - La invalidación **no protege contra código malicioso dentro del
//!   contexto ya autorizado**: mientras la autoridad no esté invalidada,
//!   quien posea la credencial vigente puede operar (ese es precisamente
//!   el contrato de posesión). La invalidación cierra la autoridad cuando
//!   la capa Rust determina que el contexto dejó de ser legítimo
//!   (p. ej., reload completo o destrucción), no mientras viva.
//! - El desborde de los contadores se detecta y falla de forma
//!   cerrada ([`AuthorityError::Internal`], sin emitir identidad): el
//!   contador de emisión se incrementa con `checked_add` en su único
//!   punto de incremento ([`SessionAuthority::acquire`]) y el ticket
//!   de instancia se asigna en la misma adquisición con
//!   [`assign_ticket`] (`try_update` + `checked_add`: al agotarse,
//!   el contador no se envuelve y la autoridad queda inalterada). Los
//!   invariantes rechazan además cualquier contador inconsistente
//!   antes de cada operación.
//! - En builds de release (`panic = "abort"`) un pánico dentro de la
//!   clausura protegida aborta el proceso: fail-closed a nivel de
//!   proceso. En builds de debug/pruebas se desenrolla y el mutex queda
//!   envenenado; todas las operaciones posteriores lo reportan como
//!   [`AuthorityError::Internal`].

// Aviso acotado a este módulo: la API pública espera a su consumidor IPC
// futuro (T0.I3.1-B y posteriores), igual que el patrón ya usado en
// `processes/diagnostics.rs` y `processes/logs.rs`. No debe confundirse
// con código muerto, pero tampoco usarse «porque sí».
#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};

/// Cantidad de bytes aleatorios criptográficamente seguros de la
/// identidad de sesión. Se generan en una única llamada con
/// `BCryptGenRandom` y `BCRYPT_USE_SYSTEM_PREFERRED_RNG` (ver
/// [`random_session_bytes`]).
const RANDOM_BYTES_LEN: usize = 32;

/// Caracteres hexadecimales de la porción aleatoria de la identidad:
/// dos por byte.
const RANDOM_HEX_LEN: usize = RANDOM_BYTES_LEN * 2;

/// Caracteres hexadecimales de la porción de ticket de instancia: el
/// ancho fijo de un `u64`.
const TICKET_HEX_LEN: usize = 16;

/// Longitud, en caracteres, de un identificador de sesión: 80 dígitos
/// hexadecimales en minúscula (64 de la porción aleatoria criptográfica
/// + 16 del ticket de instancia, de ancho fijo). Fija y acotada: apta
/// para transporte por IPC.
const ID_HEX_LEN: usize = RANDOM_HEX_LEN + TICKET_HEX_LEN;

/// Dígitos hexadecimales en minúscula para codificar con ancho fijo
/// sin formateo fallible.
const HEX_DIGITS: [u8; 16] = *b"0123456789abcdef";

/// Ticket global de instancia: cada **adquisición** concedida consume
/// uno (ver [`assign_ticket`]). Garantiza que dos autoridades vivas en
/// el mismo proceso reciban tickets distintos aunque sus contadores de
/// emisión coincidan. `Relaxed` basta: el ticket solo necesita ser
/// único, no ordenarse frente a otras operaciones de memoria.
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(0);

/// Estado de posesión de la autoridad (vista pública, solo lectura).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AuthorityState {
    /// Ninguna sesión ha sido concedida: solo aquí puede concederse una
    /// adquisición.
    Unowned,
    /// Hay una sesión concedida y vigente.
    Active,
    /// La sesión vigente fue revocada explícitamente por su propietario.
    /// Estado terminal: la política de adquisición única no admite
    /// reapertura.
    Revoked,
    /// La autoridad fue invalidada desde la capa Rust
    /// ([`SessionAuthority::invalidate`]). Estado terminal: bloquea de
    /// forma permanente adquisiciones, operaciones protegidas y
    /// revocaciones el resto de la vida de la instancia, aunque antes de
    /// invalidar no se hubiera concedido ninguna sesión.
    Invalidated,
}

/// Identidad de sesión (credencial) concedida por la autoridad.
///
/// Cadena de 80 caracteres hexadecimales en minúscula de longitud
/// fija: 64 caracteres de la porción aleatoria criptográfica (32 bytes
/// de [`random_session_bytes`]) + 16 caracteres del ticket de
/// instancia, de ancho fijo. Segura para IPC (sin separadores, sin
/// caracteres de control, de longitud acotada). La conversión
/// **estricta** desde cadenas externas es [`std::str::FromStr`], que
/// rechaza toda representación no canónica. La posesión del
/// identificador es la condición para ejecutar operaciones protegidas;
/// **ni el `Debug` ni ningún error ni registro exponen el token, ni
/// total ni parcialmente** (poseerlo es portar autoridad y no debe
/// fugarse).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SessionId(String);

impl SessionId {
    /// El identificador como cadena segura para IPC.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Si el identificador tiene el formato exacto esperado (80 dígitos
    /// hexadecimales en minúscula). Lo usan los invariantes del estado
    /// interno y las pruebas: delega en el conversor estricto, de modo
    /// que «formato canónico» tiene una única definición.
    fn is_valid_format(&self) -> bool {
        self.0.parse::<SessionId>().is_ok()
    }
}

impl std::str::FromStr for SessionId {
    type Err = AuthorityError;

    /// Conversión estricta desde una cadena externa (p. ej., la
    /// recibida por IPC) a [`SessionId`].
    ///
    /// Solo acepta la representación **canónica**: exactamente
    /// [`ID_HEX_LEN`] (80) caracteres hexadecimales en minúscula, sin
    /// separadores, espacios, prefijos, mayúsculas ni caracteres de
    /// control. Rechaza con [`AuthorityError::InvalidIdentity`]:
    /// longitud inesperada, caracteres inválidos o cualquier
    /// representación no canónica. El error lleva solo un motivo
    /// estático y **nunca el contenido de la cadena**: el token no
    /// puede fugarse por errores ni registros.
    ///
    /// Esta conversión valida **formato únicamente**; si la identidad
    /// es o no la propietaria vigente lo decide la autoridad
    /// ([`SessionAuthority::with_authority`], [`SessionAuthority::revoke`]).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.len() != ID_HEX_LEN {
            return Err(AuthorityError::InvalidIdentity("longitud inesperada"));
        }
        // `is_ascii_hexdigit` admite A-F; se exige minúscula. La
        // comprobación es por bytes: un carácter UTF-8 multibyte no
        // puede pasar (ninguno de sus bytes es ASCII).
        if !s
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(AuthorityError::InvalidIdentity("caracteres inválidos"));
        }
        Ok(Self(s.to_owned()))
    }
}

impl std::fmt::Debug for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // El `Debug` **no expone el token, ni total ni parcialmente**:
        // poseerlo es portar autoridad y ningún registro ni diagnóstico
        // debe filtrar porción alguna del identificador (ni siquiera un
        // prefijo).
        f.write_str("SessionId(<oculto>)")
    }
}

/// Errores del núcleo de autoridad. Todos llevan un **código estable**
/// (camelCase) para que la capa IPC futura traduzca el fallo sin depender
/// del texto (misma política que `StorageError::code`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AuthorityError {
    /// Ya existe una sesión de autoridad vigente: la adquisición se
    /// rechaza **sin alterar al propietario existente**.
    AlreadyOwned,
    /// La autoridad fue revocada. La política de adquisición única no
    /// admite reapertura: es un estado terminal, no recuperable.
    AuthorityRevoked,
    /// La autoridad fue invalidada desde la capa Rust
    /// ([`SessionAuthority::invalidate`]): condición terminal que bloquea
    /// de forma permanente adquisiciones, operaciones protegidas y
    /// revocaciones. No recuperable, aunque antes de invalidar no se
    /// hubiera concedido ninguna sesión.
    AuthorityInvalidated,
    /// La sesión presentada no es la propietaria vigente (identificador
    /// incorrecto, desconocido o ya revocado). Cero efectos: la
    /// operación protegida no llega a ejecutarse.
    NotOwner,
    /// La identidad presentada desde una cadena externa no tiene el
    /// formato canónico esperado (conversión vía [`std::str::FromStr`]):
    /// longitud inesperada, caracteres inválidos o representación no
    /// canónica. El motivo es una **carga estática** que nunca contiene
    /// el contenido de la cadena: el token no puede fugarse por el
    /// error.
    InvalidIdentity(&'static str),
    /// Fallo interno: mutex envenenado (p. ej., un pánico dentro de la
    /// clausura protegida), estado ambiguo, inconsistencia interna o
    /// fallo del generador criptográfico de la identidad.
    /// **Fail-closed**: la operación no se ejecuta y no se recupera
    /// nada. La carga es un motivo estático que no filtra detalles
    /// dinámicos.
    Internal(&'static str),
}

impl AuthorityError {
    /// Identificador estable (camelCase) para que la capa IPC futura
    /// traduzca el fallo sin depender del texto.
    pub fn code(&self) -> &'static str {
        match self {
            Self::AlreadyOwned => "alreadyOwned",
            Self::AuthorityRevoked => "authorityRevoked",
            Self::AuthorityInvalidated => "authorityInvalidated",
            Self::NotOwner => "notOwner",
            Self::InvalidIdentity(_) => "invalidIdentity",
            Self::Internal(_) => "internalError",
        }
    }
}

impl std::fmt::Display for AuthorityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyOwned => write!(
                f,
                "Ya existe una sesión de autoridad vigente: la adquisición se rechaza sin alterar al propietario."
            ),
            Self::AuthorityRevoked => write!(
                f,
                "La autoridad fue revocada: la política de adquisición única no admite reapertura."
            ),
            Self::AuthorityInvalidated => write!(
                f,
                "La autoridad fue invalidada desde la capa Rust: no admite adquisiciones, operaciones ni revocaciones."
            ),
            Self::NotOwner => write!(
                f,
                "La sesión presentada no es la propietaria vigente de la autoridad."
            ),
            Self::InvalidIdentity(reason) => write!(
                f,
                "La identidad de sesión presentada no tiene el formato canónico esperado ({reason}): se rechaza sin efecto."
            ),
            Self::Internal(reason) => write!(
                f,
                "Fallo interno de autoridad ({reason}): la operación se cancela sin efecto."
            ),
        }
    }
}

impl std::error::Error for AuthorityError {}

/// Estado interno protegido por mutex. La terna `(state, session,
/// issued)` tiene invariantes que se **validan antes de cada
/// operación**; una combinación que los viole es un estado ambiguo y
/// se trata como [`AuthorityError::Internal`] (fail-closed, sin
/// intentar repararlo).
struct Inner {
    state: AuthorityState,
    /// La sesión vigente. `Some` solo en `Active`; `None` en `Unowned` y
    /// en `Revoked` (la revocación descarta la identidad: no se
    /// conserva para reutilizarla ni para reabrirla).
    session: Option<SessionId>,
    /// Contador monótono de identidades emitidas: nunca decrece ni se
    /// repite durante la vida de la instancia. Solo se incrementa cuando
    /// se emite una identidad de verdad. Los invariantes lo anclan a
    /// `0` en `Unowned`, a `1` en `Active` y `Revoked`, y en
    /// `Invalidated` admiten `0` o `1` según la invalidación haya
    /// ocurrido antes o después de la primera adquisición (política de
    /// adquisición única: como máximo una emisión por vida).
    issued: u64,
}

/// Núcleo de autoridad de sesión. Una instancia = una oportunidad de
/// adquisición durante su vida. Barato de crear: sin E/S, sin hilos y
/// sin temporizadores.
pub struct SessionAuthority {
    inner: Mutex<Inner>,
}

impl SessionAuthority {
    /// Crea una autoridad en [`AuthorityState::Unowned`].
    ///
    /// **Infalible** y sin efecto global: el ticket de instancia no se
    /// consume aquí, sino en [`SessionAuthority::acquire`] (ver
    /// [`assign_ticket`]), donde el agotamiento del contador puede
    /// fallar de forma cerrada.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                state: AuthorityState::Unowned,
                session: None,
                issued: 0,
            }),
        }
    }

    /// Bloquea el estado interno. Un mutex envenenado se reporta como
    /// [`AuthorityError::Internal`]: desde ese momento la autoridad ya
    /// no garantiza nada y **no se ejecuta ninguna operación**
    /// (fail-closed; no hay recuperación implícita).
    fn lock(&self) -> Result<MutexGuard<'_, Inner>, AuthorityError> {
        self.inner
            .lock()
            .map_err(|_| AuthorityError::Internal("mutex envenenado"))
    }

    /// Intenta adquirir la autoridad.
    ///
    /// - `Unowned`: concede la sesión **de forma atómica** (bajo el mismo
    ///   bloqueo que valida el estado y genera la identidad) y devuelve
    ///   el identificador nuevo. La porción aleatoria de la identidad
    ///   procede de [`random_session_bytes`] (el RNG criptográfico del
    ///   sistema operativo); si el generador falla, la adquisición se
    ///   rechaza **sin fallback** y sin publicar propietario ni alterar
    ///   el estado de autoridad.
    /// - `Active`: rechaza con [`AuthorityError::AlreadyOwned`] **sin
    ///   alterar al propietario existente**: ninguna adquisición
    ///   posterior sustituye automáticamente a una sesión vigente,
    ///   aunque proceda de una generación JS diferente.
    /// - `Revoked`: rechaza con [`AuthorityError::AuthorityRevoked`]: la
    ///   política de adquisición única no admite reapertura.
    /// - `Invalidated`: rechaza con
    ///   [`AuthorityError::AuthorityInvalidated`]: la autoridad fue
    ///   invalidada desde la capa Rust y no admite adquisiciones (estado
    ///   terminal, aunque antes de invalidar no se hubiera concedido
    ///   ninguna sesión).
    pub fn acquire(&self) -> Result<SessionId, AuthorityError> {
        self.acquire_with(random_session_bytes)
    }

    /// Núcleo de adquisición con la fuente de entropía inyectada como
    /// parámetro.
    ///
    /// **Costura exclusivamente de pruebas**: el método es privado del
    /// módulo; el código de producción solo lo alcanza a través de
    /// [`SessionAuthority::acquire`], que pasa siempre
    /// [`random_session_bytes`]. No existe ningún setter global ni ruta
    /// alternativa accesible desde producción: la única forma de
    /// inyectar otro generador es desde el interior del módulo (sus
    /// pruebas), nunca desde fuera de él.
    fn acquire_with(
        &self,
        generator: fn() -> Result<[u8; RANDOM_BYTES_LEN], AuthorityError>,
    ) -> Result<SessionId, AuthorityError> {
        let mut inner = self.lock()?;
        validate_invariants(&inner).map_err(AuthorityError::Internal)?;
        match inner.state {
            AuthorityState::Unowned => {
                // Detección de desborde (fail-closed): si el contador
                // de emisión no admite un incremento, no se emite
                // identidad y el estado queda inalterado. Con los
                // invariantes vigentes el contador solo puede valer 0
                // en esta rama, así que la comprobación es defensa
                // adicional ante estados corruptos.
                let issued = inner
                    .issued
                    .checked_add(1)
                    .ok_or(AuthorityError::Internal("contador de emisión desbordado"))?;
                // La entropía se pide antes de consumir el ticket: si
                // el generador falla, la adquisición se rechaza con
                // huella mínima (no se consume ticket) y sin tocar el
                // estado. No existe fallback inseguro: el error se
                // propaga tal cual (fail-closed).
                let bytes = generator()?;
                // El ticket de instancia se asigna aquí (y no en la
                // construcción): si el contador global está agotado,
                // la adquisición falla de forma cerrada sin alterar el
                // estado ni el contador de emisión.
                let ticket = assign_ticket(&NEXT_INSTANCE)?;
                let id = next_identity(&bytes, ticket);
                inner.issued = issued;
                inner.session = Some(id.clone());
                inner.state = AuthorityState::Active;
                Ok(id)
            }
            AuthorityState::Active => Err(AuthorityError::AlreadyOwned),
            AuthorityState::Revoked => Err(AuthorityError::AuthorityRevoked),
            AuthorityState::Invalidated => Err(AuthorityError::AuthorityInvalidated),
        }
    }

    /// Valida que `session` es la propietaria vigente y **ejecuta la
    /// clausura protegida bajo la misma garantía de exclusión**.
    ///
    /// La validación y la ejecución comparten una única toma de bloqueo:
    /// no existe ventana entre comprobar y ejecutar (sin TOCTOU), y
    /// ninguna otra adquisición, revocación o invalidación puede
    /// intercalarse en mitad de la operación. Si la sesión no es la
    /// propietaria vigente, la clausura **no se ejecuta**
    /// ([`AuthorityError::NotOwner`], cero efectos). Si la autoridad está
    /// invalidada, la clausura tampoco se ejecuta y el rechazo es
    /// [`AuthorityError::AuthorityInvalidated`] **con cualquier sesión
    /// presentada** (la credencial vigente anterior ya no es vigente: la
    /// autoridad murió).
    ///
    /// # Contrato de la clausura
    ///
    /// - Se ejecuta con el bloqueo interno tomado: **no debe volver a
    ///   llamar a la autoridad** (el mutex de `std` no es reentrante;
    ///   una llamada reentrante sería un deadlock).
    /// - Debe ser **síncrona y acotada**: el bloqueo se sostiene durante
    ///   toda la clausura, de modo que no debe esperar a otras tareas
    ///   (sin `await`, sin esperas ilimitadas). Desde T0.I3.2-A se
    ///   admite trabajo local acotado en el hilo de bloqueo —p. ej., la
    ///   transacción SQLite de `storage::guarded`—: es lo que elimina la
    ///   ventana entre validar y escribir (sin TOCTOU).
    /// - Si entra en pánico, el mutex queda envenenado: las operaciones
    ///   posteriores fallan de forma cerrada con
    ///   [`AuthorityError::Internal`] (en release, `panic = "abort"`
    ///   termina el proceso).
    pub fn with_authority<T>(
        &self,
        session: &SessionId,
        op: impl FnOnce() -> T,
    ) -> Result<T, AuthorityError> {
        let inner = self.lock()?;
        validate_invariants(&inner).map_err(AuthorityError::Internal)?;
        // Autoridad invalidada: la condición terminal precede a la
        // comprobación de propietario. La credencial presentada (aunque
        // fuera la vigente antes de invalidar) ya no es vigente: la
        // autoridad murió (fail-closed, cero efectos).
        if inner.state == AuthorityState::Invalidated {
            return Err(AuthorityError::AuthorityInvalidated);
        }
        let is_owner =
            inner.state == AuthorityState::Active && inner.session.as_ref() == Some(session);
        if !is_owner {
            return Err(AuthorityError::NotOwner);
        }
        // Validación y ejecución comparten el bloqueo de arriba: la
        // exclusividad se conserva durante toda la operación (sin
        // TOCTOU).
        Ok(op())
    }

    /// Revoca la sesión vigente. **Solo su propietario puede revocarla**:
    /// cualquier otra sesión recibe [`AuthorityError::NotOwner`] (cero
    /// efectos), revocar una autoridad ya revocada recibe
    /// [`AuthorityError::AuthorityRevoked`] y una autoridad invalidada
    /// recibe [`AuthorityError::AuthorityInvalidated`] (la invalidación
    /// bloquea también las mutaciones).
    ///
    /// La revocación es **terminal** bajo la política de adquisición
    /// única: la autoridad queda `Revoked` el resto de su vida; no se
    /// admite una nueva adquisición (sin reapertura ni recuperación
    /// implícita). Una invalidación posterior
    /// ([`SessionAuthority::invalidate`]) la eleva al estado terminal
    /// `Invalidated` sin reabrir nada.
    pub fn revoke(&self, session: &SessionId) -> Result<(), AuthorityError> {
        let mut inner = self.lock()?;
        validate_invariants(&inner).map_err(AuthorityError::Internal)?;
        match inner.state {
            AuthorityState::Active if inner.session.as_ref() == Some(session) => {
                inner.session = None;
                inner.state = AuthorityState::Revoked;
                Ok(())
            }
            AuthorityState::Active | AuthorityState::Unowned => Err(AuthorityError::NotOwner),
            AuthorityState::Revoked => Err(AuthorityError::AuthorityRevoked),
            AuthorityState::Invalidated => Err(AuthorityError::AuthorityInvalidated),
        }
    }

    /// Invalida la autoridad desde la capa Rust: **condición terminal**
    /// que bloquea de forma permanente adquisiciones, operaciones
    /// protegidas y revocaciones el resto de la vida de la instancia
    /// (T0.I3.1-C).
    ///
    /// - **Capacidad interna**: no recibe sesión y no depende de la
    ///   cooperación del JS (esta tarea no registra comandos IPC). La
    ///   llama código Rust de confianza (futuro cableado de ciclo de
    ///   vida), nunca una petición del webview.
    /// - **Vale en cualquier estado**: `Unowned` (aunque no se hubiera
    ///   concedido ninguna sesión todavía), `Active` y `Revoked`
    ///   transicionan a [`AuthorityState::Invalidated`], descartando la
    ///   sesión retenida si la hubiera (fail-closed: la credencial muere
    ///   con la autoridad; `issued` conserva su valor: la política de
    ///   adquisición única no se relaja).
    /// - **Idempotente**: invalidar una autoridad ya invalidada no
    ///   tiene efecto y devuelve `Ok`.
    /// - **Coordinada por el mismo mutex** que protege las operaciones
    ///   autorizadas: no puede intercalarse en mitad de una operación
    ///   protegida (el bloqueo se sostiene durante toda la clausura) ni
    ///   en mitad de una adquisición o revocación. Un mutex envenenado o
    ///   un estado ambiguo se reportan como [`AuthorityError::Internal`]
    ///   (fail-closed: no se repara ni se enmascara nada).
    /// - **Sin efectos externos**: no cancela inferencias, no toca la
    ///   base de datos, no lanza ni termina procesos.
    ///
    /// # Contrato
    ///
    /// Igual que el resto de operaciones: **no debe llamarse desde
    /// dentro de la clausura protegida** de `with_authority` (el mutex
    /// de `std` no es reentrante; una llamada reentrante sería un
    /// deadlock).
    pub fn invalidate(&self) -> Result<(), AuthorityError> {
        let mut inner = self.lock()?;
        validate_invariants(&inner).map_err(AuthorityError::Internal)?;
        // Idempotencia: la condición terminal ya se sostiene; no hay
        // nada que cambiar (segunda llamada sin efectos).
        if inner.state == AuthorityState::Invalidated {
            return Ok(());
        }
        // Fail-closed: la sesión retenida (si la hay) muere con la
        // autoridad. El contador de emisión conserva su valor: la
        // política de adquisición única no se relaja.
        inner.session = None;
        inner.state = AuthorityState::Invalidated;
        Ok(())
    }
}

impl Default for SessionAuthority {
    fn default() -> Self {
        Self::new()
    }
}

/// Invariantes del estado interno `(state, session, issued)`. Cualquier
/// combinación que los viole es un **estado ambiguo**: se informa como
/// [`AuthorityError::Internal`] y la operación no se ejecuta (no se
/// intenta adivinar ni reparar el estado).
///
/// Reglas por estado:
/// - `Unowned`: sin sesión retenida y **ninguna identidad emitida**
///   (`issued == 0`).
/// - `Active`: sesión vigente con formato válido y **exactamente una
///   identidad emitida** (`issued == 1`).
/// - `Revoked`: sin sesión retenida y **exactamente una identidad
///   emitida** (`issued == 1`): la emitida ya no es válida y no se
///   emite ninguna otra.
/// - `Invalidated`: sin sesión retenida (la invalidación la descarta) y
///   **a lo sumo una identidad emitida** (`issued` vale `0` si la
///   invalidación ocurrió antes de la primera adquisición, o `1` si
///   ocurrió después): la política de adquisición única se conserva,
///   pero el anclaje exacto del contador depende de la historia.
fn validate_invariants(inner: &Inner) -> Result<(), &'static str> {
    match inner.state {
        AuthorityState::Unowned => {
            if inner.session.is_some() {
                return Err("estado ambiguo: sin propietario con sesión retenida");
            }
            if inner.issued != 0 {
                return Err("estado ambiguo: sin propietario con identidades emitidas");
            }
        }
        AuthorityState::Active => {
            match inner.session.as_ref() {
                None => return Err("estado ambiguo: propietario vigente sin identidad"),
                Some(id) if !id.is_valid_format() => {
                    return Err("estado ambiguo: identidad de propietario inválida");
                }
                Some(_) => {}
            }
            if inner.issued != 1 {
                return Err("estado ambiguo: propietario vigente con contador inconsistente");
            }
        }
        AuthorityState::Revoked => {
            if inner.session.is_some() {
                return Err("estado ambiguo: revocado con sesión retenida");
            }
            if inner.issued != 1 {
                return Err("estado ambiguo: revocado con contador inconsistente");
            }
        }
        AuthorityState::Invalidated => {
            if inner.session.is_some() {
                return Err("estado ambiguo: invalidada con sesión retenida");
            }
            if inner.issued > 1 {
                return Err("estado ambiguo: invalidada con más de una identidad emitida");
            }
        }
    }
    Ok(())
}

/// Asigna un ticket de instancia desde `counter` con detección de
/// desborde **fail-closed**: `try_update` + `checked_add` garantiza
/// que el contador nunca se envuelve (wrap). Al agotarse (contador en
/// el máximo), devuelve [`AuthorityError::Internal`] **sin modificar
/// el contador** ni conceder ticket.
///
/// El ticket concedido es el valor del contador **tras** el
/// incremento: `try_update` devuelve el valor observado antes de
/// incrementarlo, y el sucesor existe con certeza porque la
/// actualización solo tiene lugar si `checked_add(1)` devolvió
/// `Some`. Cada adquisición observa un contador distinto, luego los
/// tickets son únicos en el proceso.
///
/// Recibe el contador por referencia para que las pruebas puedan
/// ejercitar el agotamiento con un contador local, sin alterar el
/// contador global del proceso ([`NEXT_INSTANCE`]).
fn assign_ticket(counter: &AtomicU64) -> Result<u64, AuthorityError> {
    let previous = counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .map_err(|_| AuthorityError::Internal("contador de tickets de instancia agotado"))?;
    // La actualización solo tuvo lugar si `checked_add(1)` devolvió
    // `Some`, así que `previous` no puede ser el máximo: la suma no
    // desborda (las builds de debug lo comprobarían de todos modos).
    Ok(previous + 1)
}

/// Compone una identidad de sesión a partir de la porción aleatoria
/// criptográfica y del ticket de instancia: 64 caracteres hexadecimales
/// de la porción aleatoria (dos por byte) + 16 caracteres hexadecimales
/// del ticket, de ancho fijo (80 en total). Codificación de ancho fijo
/// y en minúscula, sin formateo fallible: la función es **inyectiva**
/// en sus entradas, de modo que dos pares `(bytes, ticket)` distintos
/// producen identidades distintas.
///
/// La no reutilización **dentro del proceso** se apoya en el ticket
/// monótono: ningún contador se consume en esta función (el incremento
/// del contador de emisión se comprueba con `checked_add` y el ticket
/// se asigna con [`assign_ticket`], ambos en
/// [`SessionAuthority::acquire_with`]). Esta función no hace aritmética
/// que pueda desbordar.
fn next_identity(bytes: &[u8; RANDOM_BYTES_LEN], ticket: u64) -> SessionId {
    let mut hex = String::with_capacity(ID_HEX_LEN);
    // Porción aleatoria: dos dígitos hexadecimales en minúscula por
    // byte (índices 0..=15 garantizados por el desplazamiento y la
    // máscara).
    for &byte in bytes {
        hex.push(HEX_DIGITS[usize::from(byte >> 4)] as char);
        hex.push(HEX_DIGITS[usize::from(byte & 0x0f)] as char);
    }
    // Porción de ticket: ancho fijo de un `u64`, dígito más
    // significativo primero (16 dígitos hexadecimales).
    for shift in (0..u64::BITS).step_by(4).rev() {
        hex.push(HEX_DIGITS[((ticket >> shift) & 0x0f) as usize] as char);
    }
    SessionId(hex)
}

/// Genera [`RANDOM_BYTES_LEN`] bytes aleatorios criptográficamente
/// seguros con `BCryptGenRandom` y `BCRYPT_USE_SYSTEM_PREFERRED_RNG`
/// (el RNG preferido del sistema operativo).
///
/// **Fail-closed, sin fallback**: cualquier fallo del generador
/// (`NTSTATUS` distinto de `STATUS_SUCCESS`) se reporta como
/// [`AuthorityError::Internal`] y quien adquiere debe rechazar la
/// solicitud. Este módulo no tiene — y no debe llegar a tener — ninguna
/// fuente de entropía alternativa: nada de relojes, hashes convencionales,
/// contadores como entropía ni generadores caseros.
///
/// La firma del binding procede de `windows-sys` 0.61.2 instalada
/// (módulo `Win32::Security::Cryptography`, feature
/// `Win32_Security_Cryptography`, enlazado a `bcrypt.dll`):
/// `BCryptGenRandom(halgorithm: BCRYPT_ALG_HANDLE, pbbuffer: *mut u8,
/// cbbuffer: u32, dwflags: BCRYPTGENRANDOM_FLAGS) -> NTSTATUS`. Con
/// `BCRYPT_USE_SYSTEM_PREFERRED_RNG` se exige `halgorithm` a `NULL`: no
/// se abre ningún proveedor de algoritmos.
fn random_session_bytes() -> Result<[u8; RANDOM_BYTES_LEN], AuthorityError> {
    let mut buffer = [0u8; RANDOM_BYTES_LEN];
    // SAFETY: `buffer` es local, vivo y mutable durante toda la llamada;
    // su longitud (32) cabe en `u32` y en el contrato de `cbbuffer`.
    // `halgorithm` es `NULL` como exige `BCRYPT_USE_SYSTEM_PREFERRED_RNG`
    // (la función no lo desreferencia en ese modo). La función solo
    // escribe en `pbbuffer` y devuelve un `NTSTATUS`; no hay otros
    // recursos ni estados compartidos implicados.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    // `NTSTATUS` es `i32`; para esta función solo `STATUS_SUCCESS` (0)
    // indica éxito: cualquier otro valor es fallo. Fail-closed: no se
    // aceptan resultados parciales ni se reintenta con otra fuente.
    if status != 0 {
        return Err(AuthorityError::Internal(
            "fallo del generador criptográfico (BCryptGenRandom)",
        ));
    }
    Ok(buffer)
}

// Política conservadora de documento único legítimo (T0.I3.1-D): submódulo
// aislado que vincula el documento legítimo del proceso e invalida la
// autoridad ante transiciones incompatibles. Su API espera el futuro
// cableado de ciclo de vida (sin IPC, sin builder); hereda el
// `#![allow(dead_code)]` del módulo padre por la misma razón.
pub(crate) mod document_policy;

#[cfg(test)]
mod tests;
