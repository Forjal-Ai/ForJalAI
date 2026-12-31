//! Capa de coordinación integrada entre autoridad de sesión, admisión de
//! inferencias, persistencia y recuperación de turnos interrumpidos
//! (T0.I3.2-C; ciclo terminal verificable y liberación de recursos en
//! T0.I3.2-D).
//!
//! # Objeto y aislamiento (ámbito declarado)
//!
//! [`SessionMutationGateway`] compone en un único punto las primitivas ya
//! verificadas por separado —[`crate::authority::SessionAuthority`]
//! (T0.I3.1), [`InferenceManager`] con su reserva de reconciliación
//! (T0.I3.2-B), [`GuardedMutations`] sobre [`StorageState`] (T0.I3.2-A)— y
//! coordina sus garantías en las cuatro operaciones que un consumidor de
//! conversaciones persistentes necesita:
//!
//! - [`SessionMutationGateway::begin_turn`]: persistir la intención del turno
//!   y admitir la inferencia como un solo circuito, con compensación honesta
//!   si la admisión rechaza.
//! - [`SessionMutationGateway::confirm_terminal_write`]: persistir el
//!   terminal del turno y, sólo con escritura verificada (par + estado del
//!   worker + registro terminal sellado), olvidar el registro de la ventana
//!   de finalizados (antes de que expiren sus 60 s).
//! - [`SessionMutationGateway::abandon_terminal_write`]: resolver una
//!   escritura terminal declarada fallida (re-lectura honesta contra la base:
//!   confirmada si el mensaje quedó terminal, liberada si no) sin escribir.
//! - [`SessionMutationGateway::reconcile_interrupted_turn`]: recuperar un
//!   turno interrumpido bajo reserva de reconciliación vigente.
//!
//! - **Capa interna, sin cablear**: no registra comandos IPC, no modifica el
//!   puente de inferencias existente ni el almacenamiento, no toca
//!   TypeScript, el esquema SQLite, las capacidades Tauri ni la configuración.
//!   La persistencia sigue desactivada en producción; su consumidor futuro
//!   (el cableado IPC de conversaciones persistentes) decidirá cómo se
//!   instancia y desde dónde se invoca.
//! - **Sin duplicar lógica**: cada escritura delega en [`GuardedMutations`] o
//!   en [`StorageState`]; cada decisión de exclusión, en [`InferenceManager`].
//!   El gateway sólo ordena y coordina.
//!
//! # Orden de bloqueos declarado
//!
//! Cuatro cerraduras participan; el gateway nunca las anida en el orden
//! inverso al declarado, de modo que no se forma ciclo (sin deadlock):
//!
//! 1. **Mutex de [`SessionAuthority`]**: sólo dentro de clausuras acotadas
//!    (`with_authority`); dentro de ellas sólo se adquiere la cerradura
//!    interna del store (precedente de `storage::guarded`). La autoridad no
//!    se vuelve a entrar desde una clausura.
//! 2. **`InferenceManager::state`**: secciones críticas cortas (reserva,
//!    liberación, olvido de la ventana y consultas de evidencia). Jamás se
//!    sostiene al adquirir la autoridad ni la cerradura del store, y una
//!    reserva **nunca se suelta sosteniendo otra cerradura** (su `Drop`
//!    adquiere `state`).
//! 3. **Cerradura del store (SQLite)**: sólo dentro de métodos de
//!    [`StorageState`], bajo la autoridad cuando la mutación es protegida.
//! 4. **Mutex `tracked` del gateway** (nuevo en I3.2-E como punto de
//!    linearización por par): HOJA — sus secciones críticas (reclamación y
//!    liberación del par) son cortas y NUNCA se sostienen durante la
//!    autoridad, el estado del manager ni el store. Ninguna otra cerradura se
//!    adquiere dentro de una suya, de modo que el orden `tracked` → el resto
//!    nunca se invierte ni se anida.
//!
//! El flujo de reconciliación respeta el orden: reservar (`state`, se libera)
//! → leer (SQLite) → escribir (autoridad → SQLite) → liberar (`state`). La
//! autoridad y `state` no llegan a sostenerse a la vez en ningún camino.
//!
//! # Puntos de linearización (I3.2-E)
//!
//! - **Admisión de inferencias**: la reserva (`reserve_admission`) es el
//!   punto único de entrada: check-and-reserve atómico sobre el estado real.
//! - **Escritura terminal de un par** (`confirm_terminal_write` /
//!   `abandon_terminal_write`): la **reclamación del par** (marcar `busy`
//!   bajo el mutex `tracked`) es el punto único de entrada de cada operación
//!   sobre el par: lectura, escritura, confirmación de persistencia y
//!   liberación del rastreo de un par nunca se entremezlan con las de otra
//!   operación sobre él (una concurrente se rechaza con
//!   `turnOperationPending`). El veredicto de un abandono y una escritura de
//!   confirmación del mismo par son excluyentes: el hueco «veredicto falso
//!   vs escritura tardía» queda cerrado.
//! - **Reconciliación**: la reserva de reconciliación (`reserve_reconciliation`)
//!   es su punto único de entrada, con exclusión GLOBAL contra escrituras sin
//!   confirmar, admisiones en preparación, workers activos y la ventana de
//!   finalizados.
//! - **Cierre legítimo de un worker**: el registro de la evidencia positiva
//!   del terminal ocurre en el momento de la emisión (campo atómico del
//!   emisor) y se consolida en la misma sección crítica en la que la
//!   petición sale del slot activo (`finish()` o reemplazo de generación).
//!
//! # Garantías por operación
//!
//! - `begin_turn`: **reservar la admisión antes de escribir, y admitir bajo
//!   autoridad viva** (defectos 1 y 2 de I3.2-C, resueltos). Un único
//!   circuito bajo una sola toma de bloqueo de la autoridad:
//!   1. reserva la admisión de forma atómica contra el estado real de
//!      inferencias ([`InferenceManager::reserve_admission`]); un rechazo
//!      aquí no escribe NADA (cero filas que compensar:
//!      [`SessionGatewayError::AdmissionRejected`]);
//!   2. persiste los dos mensajes del turno (la escritura inicial ocurre
//!      DESPUÉS de reservar la admisión); un fallo de la persistición aborta
//!      la reserva (cero efectos sobre la admisión);
//!   3. confirma la admisión ([`AdmissionTicket::commit`]) —el evento
//!      `started` se emite sólo con el turno ya persistido— bajo la MISMA
//!      autoridad: una invalidación concurrente no puede intercalarse entre
//!      persistir y admitir, así que **una autoridad invalidada no admite
//!      inferencias**.
//!   Si la confirmación rechaza (conflicto defensivo del slot), el turno
//!   persistido se cierra como `failed` con el código de admisión
//!   (`AdmissionClosed`); la compensación **tolera el conflicto terminal**:
//!   si otro escritor autorizado cerró el mensaje entre la persistición y la
//!   compensación, la re-lectura verifica el terminal y el resultado sigue
//!   siendo `AdmissionClosed`. Sólo si el mensaje queda NO terminal se
//!   declara `AdmissionUncompensated` y la recuperación debe tratarlo. Un
//!   rechazo de autoridad o del store no admite nada (cero efectos sobre la
//!   admisión).
//! - Granularidad declarada del par de mensajes: las dos inserciones comparten
//!   la toma de bloqueo de la autoridad (sin TOCTOU) pero son commits
//!   separados del store; un fallo del segundo deja el mensaje de usuario
//!   persistido. Ése no es un turno interrumpido (no hay asistente no
//!   terminal) y la recuperación no le fabrica nada.
//! - Identificación por el backend: sólo un par (`requestId`, `messageId`)
//!   que el propio gateway registró al admitir el turno puede confirmar su
//!   escritura terminal. Un par ajeno o no rastreado se rechaza
//!   (`untrackedTurn`) sin escribir y sin levantar exclusión alguna.
//! - `confirm_terminal_write`: la escritura terminal se protege con la
//!   autoridad y **sólo se levanta la exclusión con el par completo
//!   verificado**: el par rastreado por el backend, la atribución almacenada
//!   ANTES de escribir (`requestId` que el consumidor enlazó vía progreso, o
//!   ausente porque el cierre mismo lo enlazará) coherente con el
//!   `requestId` confirmado —un par que CONTRADIGA la atribución almacenada
//!   se rechaza (`attributionConflict`) SIN escribir (defecto 4: la
//!   correlación contradictoria no permite modificar el mensaje)— y el
//!   registro persistido DESPUÉS de escribir llevando el `requestId`
//!   confirmado (el gateway lo sella con el id rastreado). La lectura previa
//!   exige que la conversación declarada contenga el mensaje: confirmar con
//!   un `messageId` ajeno a la conversación se rechaza (`messageNotFound`)
//!   sin escribir. Un rechazo (autoridad o store) deja la ventana intacta
//!   (política conservadora).
//! - `reconcile_interrupted_turn`: reserva atómica → lectura del estado
//!   persistido → verificación (mensaje asistente; si ya es terminal, éxito
//!   idempotente sin escribir) → cierre terminal protegido bajo la reserva →
//!   liberación. **Preservación de los datos almacenados (defecto 5)**: el
//!   consumidor sólo aporta el desenlace declarado (estado terminal, motivo
//!   de fin y error); contenido, razonamiento, atribución, métricas y
//!   tiempos se toman DEL REGISTRO ALMACENADO. La reconciliación no puede
//!   destruir con su cierre un parcial ya persistido. Un `terminalConflict`
//!   del store (alguien confirmó el terminal entre la lectura y la
//!   escritura) se re-lee y se resuelve como idempotente (mismo
//!   tolerated-conflict que la compensación de `begin_turn`). Supuesto
//!   declarado: durante la reserva, el único escritor terminal de ese
//!   mensaje es el consumidor a través del gateway (la exclusión de admisión
//!   impide inferencias nuevas; los comandos de almacenamiento son actos del
//!   propio consumidor).
//!
//! # Decisión I3.2-C sobre `alreadyCompleted` y la expiración de 60 s
//!
//! Ni un cancel tardío que clasifica una petición como `alreadyCompleted`
//! (T0.I3.2-B) ni la expiración de la ventana de 60 s equivalen a escritura
//! terminal confirmada: sólo prueban que el evento terminal se emitió o
//! quedó registrado; que SQLite lo recibió es un acto aparte que el backend
//! no puede observar. Desde I3.2-C ninguno de los dos levanta la exclusión
//! de un turno persistido: la lista `unconfirmed` del manager sólo la olvida
//! [`InferenceManager::forget_terminal_write`], la confirmación verificada.
//! El gateway:
//!
//! - nunca trata la clasificación de un cancel ni el tiempo como
//!   confirmación;
//! - la recuperación escribe siempre el terminal honesto ella misma (o lo
//!   encuentra ya terminal), de modo que la reconciliación de un turno sin
//!   confirmar es segura sin confiar en la capa de eventos;
//! - la única confirmación temprana es `confirm_terminal_write`, respaldada
//!   por una escritura protegida real con el par rastreado por el backend.
//!   Consecuencia declarada: un cancel tardío posterior a una confirmación
//!   clasifica `requestUnknown` (la memoria de clasificación de la petición
//!   expiró de forma consciente), pero la exclusión de reconciliación ya se
//!   levantó con la confirmación, no con el cancel.
//!
//! # Ciclo terminal verificable y liberación de recursos (T0.I3.2-D)
//!
//! Tres huecos de I3.2-C, corregidos (H1-H3):
//!
//! - **H1 — el estado del worker permite el cierre**: una escritura terminal
//!   NO es legítima sólo porque el consumidor aporte un par rastreado.
//!   `confirm_terminal_write` comprueba el estado del worker de la petición:
//!   si sigue generando (terminal sin emitir) o su admisión sigue en
//!   preparación, el cierre se rechaza (`terminalWritePremature`) SIN
//!   escribir y sin levantar exclusión alguna. El consumidor reintenta
//!   cuando el terminal se haya emitido (el worker lo emite al acabar, al
//!   cancelarse o al ser reemplazado por un cambio de generación).
//!   (I3.2-E revisó esta comprobación: la consulta original —que concedía el
//!   cierre por AUSENCIA del slot activo— fue sustituida por la evidencia
//!   positiva de [`InferenceManager::recorded_terminal_outcome`]; ver E1.)
//! - **H2 — la escritura se verifica contra la base**: la exclusión sólo se
//!   levanta si el registro devuelto por el store lleva el `requestId`
//!   sellado Y quedó terminal. Una verificación fallida (camino defensivo)
//!   deja exclusión y rastreo intactos (fail-closed) y el registro devuelto
//!   dice la verdad de la base.
//! - **H3 — las escrituras fallidas siguen siendo recuperables**: un rechazo
//!   de `confirm_terminal_write` ya no deja la exclusión colgada para
//!   siempre. [`SessionMutationGateway::abandon_terminal_write`] resuelve la
//!   escritura declarada fallida re-leyendo la base (mensaje terminal →
//!   resuelta CONFIRMADA; mensaje NO terminal → liberada y recuperable por
//!   `reconcile_interrupted_turn`) con CERO escrituras. Y el `Drop` del
//!   gateway olvida las huellas de SUS pares rastreados: los turnos de una
//!   sesión muerta ya no pueden confirmar, así que su exclusión no puede
//!   bloquear la reconciliación global indefinidamente.
//!
//! # Consolidación y garantías de integridad (T0.I3.2-E)
//!
//! Tres defectos de I3.2-D, corregidos (E1-E3):
//!
//! - **E1 — la ausencia no es evidencia del ciclo de vida**: el
//!   `worker_allows_closure` original devolvía `true` cuando la petición NO
//!   estaba en el slot activo, lo que concedía el cierre a un worker
//!   retrasado, sustituido o MUERTO sin emitir terminal (pánico). Corregido:
//!   [`InferenceManager::recorded_terminal_outcome`] sólo concede cierre con
//!   la evidencia positiva del terminal REAL (registrada en el momento de la
//!   emisión y consolidada al salir del slot activo); sin evidencia,
//!   `terminalWritePremature` (fail-closed). La recuperación de un worker
//!   muerto sin terminal sigue existiendo: el abandono (paso 2 de
//!   `abandon_terminal_write`) y la reconciliación honesta.
//! - **E2 — la confirmación no estaba vinculada al resultado real de la
//!   inferencia**: coincidir `requestId`/`messageId`/`conversationId` no
//!   demuestra que el estado terminal aportado por el consumidor sea
//!   legítimo. Corregido: el desenlace REAL emitido por el worker se
//!   correlaciona UNO A UNO con el estado terminal declarado
//!   (`completed`/`cancelled`/`failed`/`disconnected`); un cierre terminal
//!   contradictorio se rechaza (`terminalOutcomeMismatch`) sin escribir y sin
//!   levantar exclusión.
//! - **E3 — ventanas de concurrencia entre lectura, escritura, confirmación
//!   y liberación del mismo par**: un abandono podía re-ler (no terminal →
//!   veredicto `false`) mientras una confirmación concurrente del mismo par
//!   escribía el terminal detrás (veredicto contradictorio con la base).
//!   Corregido con linearización por par: la reclamación del par (busy) es el
//!   punto único de entrada de `confirm_terminal_write` y
//!   `abandon_terminal_write`; una operación concurrente sobre el mismo par
//!   se rechaza (`turnOperationPending`) sin efectos. Además, el abandono se
//!   rechaza mientras el worker de la petición siga generando
//!   (`workerStillGenerating`): ninguna liberación indebida de la exclusión.
//!
//! # Modelo de errores
//!
//! [`SessionGatewayError`] preserva la variante de origen y su código estable
//! (camelCase): autoridad, mutación protegida, reserva de reconciliación o
//! admisión. Todo rechazo es fail-closed y observable: cero efectos sobre la
//! base donde el flujo lo declara, y la exclusión de reconciliación se
//! levanta por la red de seguridad del `Drop` de la reserva.
//!
//! Aviso acotado a este módulo: la API espera a su consumidor IPC de
//! producción (cableado de conversaciones persistentes), igual que el patrón
//! ya usado en `crate::authority`, `storage::guarded` y `reconciliation`.
//! Desde T0.I3.2-D tiene además un consumidor REAL de pruebas: el harness de
//! integración vertical (`crate::harness` + binario `turn_gateway_harness`),
//! que ejercita este contrato con SQLite real y motores HTTP efímeros (las
//! pruebas de TypeScript lo lanzan). No debe confundirse con código muerto,
//! pero tampoco usarse «porque sí».
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::authority::{AuthorityError, SessionAuthority, SessionId};
use crate::engines::chat::ChatRequest;
use crate::storage::guarded::{GuardedMutationError, GuardedMutations};
use crate::storage::ipc::{
    FollowsDto, MessageFinishInputDto, NewMessageInputDto, StorageCommandError,
};
use crate::storage::{MessageRecord, MessageRole, MessageStatus, StorageState, StoredError};

use super::reconciliation::ReconciliationError;
use super::{ChatEventSink, ChatIpcError, ChatSendAck, Extra, InferenceManager, TerminalOutcome};

/// Rechazo de una operación del gateway. Preserva la variante de origen para
/// que el futuro consumidor IPC traduzca el fallo sin depender del texto; el
/// `code` es siempre el de la **causa principal** en código estable camelCase.
#[derive(Debug)]
pub enum SessionGatewayError {
    /// La autoridad de sesión rechazó la operación (`with_authority`):
    /// credencial ajena o desconocida, autoridad revocada o invalidada, o
    /// fallo interno fail-closed. **Cero efectos** sobre el almacenamiento y
    /// sobre la admisión.
    Authority(AuthorityError),
    /// El store rechazó una mutación protegida (o una lectura del flujo de
    /// recuperación): el error original viaja intacto, con su `code` y
    /// `message` de `storage::ipc`.
    Mutation(GuardedMutationError),
    /// La reserva de reconciliación fue rechazada por el estado real de la
    /// inferencia (`inferenceActive`, `cancellationPending`,
    /// `terminalWritePending`, `reconciliationReserved`, `admissionPending`):
    /// cero efectos sobre la base.
    Reconciliation(ReconciliationError),
    /// La admisión rechazó el turno **antes de persistir nada**: la reserva
    /// de admisión rechaza por el estado real de inferencias
    /// (`inferenceActive`, `reconciliationPending`, `admissionPending`). No
    /// había escrituras que compensar: cero efectos sobre la base y sobre la
    /// admisión (defecto 2 de I3.2-C, resuelto: la reserva es previa).
    AdmissionRejected {
        /// El rechazo de admisión original (código estable propio).
        admission: ChatIpcError,
    },
    /// El par `(requestId, messageId)` que se presenta a la confirmación
    /// terminal **no es el que el gateway registró al admitir el turno**
    /// (defecto 4 de I3.2-C, resuelto): id ajeno, no rastreado, o que
    /// contradice la conversación/mensaje del turno rastreado. Se rechaza
    /// **sin escribir** y sin levantar exclusión alguna: la correlación
    /// contradictoria no permite modificar el mensaje.
    UntrackedTurn {
        /// El `requestId` presentado (no rastreado o de otro par).
        request_id: String,
        /// El `messageId` presentado (ajeno al par rastreado).
        message_id: String,
    },
    /// La atribución **almacenada** del mensaje contradice el `requestId`
    /// que el consumidor confirma: el mensaje pertenece a otra petición
    /// (defecto 4 de I3.2-C, resuelto). Se rechaza **sin escribir**: la
    /// confirmación no puede re-atribuir un mensaje ajeno.
    AttributionConflict {
        /// El `requestId` que el consumidor intenta confirmar.
        request_id: String,
        /// El `requestId` que el registro almacenado ya llevaba.
        stored_request_id: String,
    },
    /// El consumidor solicita una escritura terminal, pero el estado del
    /// worker NO permite el cierre solicitado (T0.I3.2-D): el worker de la
    /// petición sigue generando (no ha emitido su terminal) o su admisión
    /// sigue en preparación. Se rechaza **sin escribir** y sin levantar
    /// exclusión alguna: una escritura terminal no es legítima sólo porque el
    /// consumidor aporte un `requestId` rastreado (H1 de I3.2-D). El
    /// consumidor reintenta cuando el terminal se haya emitido.
    TerminalWritePremature {
        /// El `requestId` cuyo worker aún no permite el cierre.
        request_id: String,
    },
    /// El estado terminal declarado por el consumidor CONTRADICE el desenlace
    /// que el worker emitió de verdad (T0.I3.2-E): la confirmación se vincula
    /// al resultado real de la inferencia (evidencia positiva de
    /// [`InferenceManager::recorded_terminal_outcome`]) y un cierre que declare
    /// un estado distinto del emitido se rechaza (`terminalOutcomeMismatch`)
    /// **sin escribir** y sin levantar exclusión alguna. Sólo se aplican los
    /// cierres TERMINALES declarados: un estado no terminal es responsabilidad
    /// del almacén (`invalidInput`), no de este vínculo.
    TerminalOutcomeMismatch {
        /// El `requestId` cuyo worker emitió un terminal distinto.
        request_id: String,
        /// Desenlace REAL emitido por el worker (nombre estable).
        emitted: String,
        /// Estado terminal declarado por el consumidor.
        declared: String,
    },
    /// El abandono de la escritura terminal se solicitó mientras el worker de
    /// la petición SIGUE generando (T0.I3.2-E): liberar la exclusión en ese
    /// estado sería una liberación indebida (la inferencia aún produce y su
    /// terminal legítimo aún no se ha emitido). Se rechaza (`workerStillGenerating`)
    /// **sin tocar** la base, las huellas ni el rastreo. Un worker que salió del
    /// slot (terminal emitido o muerto sin emitirlo —error real—) ya no genera:
    /// el abandono se admite y la re-lectura decide el desenlace.
    WorkerStillGenerating {
        /// El `requestId` cuyo worker sigue generando.
        request_id: String,
    },
    /// Otra operación de confirmación/abandono sobre el MISMO par está en
    /// curso (T0.I3.2-E): la linearización por par convierte la reclamación
    /// del par en su punto único de entrada, de modo que lectura, escritura y
    /// liberación de un par nunca se entremezlan con las de otra operación
    /// sobre él. Se rechaza (`turnOperationPending`) sin efectos; el consumidor
    /// reintenta (el resultado será el de la operación ganadora: par consumido
    /// → `untrackedTurn`, o huellas liberadas).
    TurnOperationPending {
        /// El `requestId` cuya operación está en curso.
        request_id: String,
    },
    /// La admisión rechazó el turno **y la compensación tuvo éxito**: el turno
    /// persistido quedó cerrado como `failed` con el código de admisión en su
    /// `error`. `closed_message_id` identifica el mensaje asistente cerrado.
    AdmissionClosed {
        /// El rechazo de admisión original (código estable propio).
        admission: ChatIpcError,
        /// Id del mensaje asistente cerrado como `failed`.
        closed_message_id: String,
    },
    /// La admisión rechazó el turno **y la compensación también falló**: el
    /// mensaje asistente queda NO terminal en la base. La causa principal es
    /// la admisión; el fallo de compensación se declara como detalle y la
    /// recuperación debe tratar el turno.
    AdmissionUncompensated {
        /// El rechazo de admisión original (código estable propio).
        admission: ChatIpcError,
        /// El fallo de la compensación (autoridad o store).
        compensation: GuardedMutationError,
    },
}

impl SessionGatewayError {
    /// Código estable (camelCase) de la causa principal.
    pub fn code(&self) -> String {
        match self {
            Self::Authority(err) => err.code().to_string(),
            Self::Mutation(err) => err.code(),
            Self::Reconciliation(err) => err.code().to_string(),
            Self::AdmissionRejected { admission }
            | Self::AdmissionClosed { admission, .. }
            | Self::AdmissionUncompensated { admission, .. } => admission.code.clone(),
            Self::UntrackedTurn { .. } => "untrackedTurn".to_string(),
            Self::AttributionConflict { .. } => "attributionConflict".to_string(),
            Self::TerminalWritePremature { .. } => "terminalWritePremature".to_string(),
            Self::TerminalOutcomeMismatch { .. } => "terminalOutcomeMismatch".to_string(),
            Self::WorkerStillGenerating { .. } => "workerStillGenerating".to_string(),
            Self::TurnOperationPending { .. } => "turnOperationPending".to_string(),
        }
    }

    /// Mensaje legible en español que describe el rechazo y, donde aplica, su
    /// consecuencia declarada (turno cerrado, turno sin compensar).
    pub fn message(&self) -> String {
        match self {
            Self::Authority(err) => {
                format!("La autoridad de sesión rechazó la operación: {err}")
            }
            Self::Mutation(err) => err.to_string(),
            Self::Reconciliation(err) => err.message().to_string(),
            Self::AdmissionRejected { admission } => format!(
                "La admisión rechazó el turno ({}: {}) antes de persistir nada; la base no se tocó",
                admission.code, admission.message
            ),
            Self::AdmissionClosed {
                admission,
                closed_message_id,
            } => format!(
                "La admisión rechazó el turno ({}: {}); el turno quedó cerrado como `failed` en el mensaje «{closed_message_id}»",
                admission.code, admission.message
            ),
            Self::AdmissionUncompensated {
                admission,
                compensation,
            } => format!(
                "La admisión rechazó el turno ({}: {}) y la compensación también falló ({compensation}): el mensaje asistente queda NO terminal en la base; la recuperación debe tratarlo",
                admission.code, admission.message
            ),
            Self::UntrackedTurn {
                request_id,
                message_id,
            } => format!(
                "El par ({request_id}, {message_id}) no es el que el gateway registró al admitir el turno: no se escribió nada ni se levantó exclusión alguna"
            ),
            Self::AttributionConflict {
                request_id,
                stored_request_id,
            } => format!(
                "La atribución almacenada del mensaje ({stored_request_id}) contradice el requestId que se confirma ({request_id}): no se escribió nada"
            ),
            Self::TerminalWritePremature { request_id } => format!(
                "El worker de la petición «{request_id}» no ha emitido su terminal (evidencia positiva ausente): el cierre solicitado es prematuro; no se escribió nada ni se levantó exclusión alguna"
            ),
            Self::TerminalOutcomeMismatch {
                request_id,
                emitted,
                declared,
            } => format!(
                "El worker de la petición «{request_id}» emitió su terminal «{emitted}» y se declara el estado terminal «{declared}»: el cierre contradice el resultado real de la inferencia; no se escribió nada ni se levantó exclusión alguna"
            ),
            Self::WorkerStillGenerating { request_id } => format!(
                "El worker de la petición «{request_id}» sigue generando: abandonar la escritura terminal ahora liberaría la exclusión de forma indebida; la base, las huellas y el rastreo quedan intactos"
            ),
            Self::TurnOperationPending { request_id } => format!(
                "Ya hay una operación de confirmación/abandono en curso sobre el par «{request_id}»: la linearización por par la rechaza sin efectos; reintente tras su desenlace"
            ),
        }
    }
}

impl std::fmt::Display for SessionGatewayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SessionGatewayError {}

/// Entrada de [`SessionMutationGateway::begin_turn`]. Los dos mensajes del
/// turno los aporta el consumidor (ids y contenidos); el gateway sólo los
/// persiste y coordina la admisión. El `requestId` real de la petición lo
/// genera el manager al admitir: el mensaje asistente se persiste **sin** `requestId`
/// (el consumidor lo enlaza después, vía progreso o cierre terminal).
pub struct BeginTurnInput<'a> {
    /// Conversación destino (debe existir; si no, el store lo declara).
    pub conversation_id: &'a str,
    /// Mensaje de usuario del turno (`status` ausente por contrato del store).
    pub user_message: NewMessageInputDto,
    /// Mensaje asistente placeholder: `status` presente y **no terminal**
    /// (el turno va en vuelo); el store lo exige.
    pub assistant_message: NewMessageInputDto,
    /// Puerto verificado del servicio gestionado (lo aporta el consumidor
    /// resuelto contra el supervisor, nunca el frontend).
    pub port: u16,
    /// Generación del servicio que atiende (reemplazo por cambio de
    /// generación, ver [`InferenceManager::reserve_admission`]).
    pub generation: u64,
    /// Perfil gestionado que atiende.
    pub profile_id: &'a str,
    /// Petición de chat ya construida y validada contra el motor.
    pub request: ChatRequest,
    /// `true`: eventos incrementales; `false`: respuesta única.
    pub stream: bool,
    /// Salida de eventos del worker (mismo sink que usa el puente existente).
    pub sink: Arc<dyn ChatEventSink>,
}

/// Entrada de [`SessionMutationGateway::reconcile_interrupted_turn`].
pub struct ReconcileInput<'a> {
    /// Conversación que contiene el mensaje interrumpido.
    pub conversation_id: &'a str,
    /// Mensaje asistente interrumpido (no terminal) a cerrar.
    pub message_id: &'a str,
    /// Identificador de la petición interrumpida que el consumidor quiere
    /// reconciliar, si lo conoce. **Sólo pista**: nunca autoriza ni relaja la
    /// exclusión (ver [`InferenceManager::reserve_reconciliation`]).
    pub interrupted_request_id: Option<&'a str>,
    /// Desenlace terminal honesto del turno interrumpido. El consumidor sólo
    /// aporta el desenlace (defecto 5 de I3.2-C, resuelto): contenido,
    /// razonamiento, atribución, métricas y tiempos se preservan DEL
    /// REGISTRO ALMACENADO —la reconciliación no puede destruir con su cierre
    /// un parcial ya persistido—.
    pub finish: RecoveredFinish,
}

/// Desenlace terminal que la recuperación aporta a la reconciliación
/// (espejo del patrón `recoveredFinish` del frontend,
/// `src/lib/storageReconciliation.ts`: contenido y razonamiento íntegros,
/// métricas y tiempos nunca inventados). El tipo sólo transporta el
/// desenlace: la preservación de los datos almacenados es estructural, no
/// una convención. `Deserialize` + `camelCase` para el protocolo del harness
/// de pruebas (T0.I3.2-D); los tipos transportados ya lo derivan.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveredFinish {
    /// Estado terminal del cierre (el store lo exige terminal; típicamente
    /// `disconnected` o `failed` con el error local de recuperación).
    pub status: MessageStatus,
    /// Motivo de fin declarado por la recuperación (`None` conserva el
    /// almacenado por COALESCE del store).
    pub finish_reason: Option<String>,
    /// Error local de recuperación (`None` conserva el almacenado).
    pub error: Option<StoredError>,
}

/// Resultado de una reconciliación exitosa.
#[derive(Debug)]
pub struct ReconciledTurn {
    /// Registro del mensaje tal como quedó en la base.
    pub record: MessageRecord,
    /// `true`: el gateway escribió el terminal en esta operación; `false`: el
    /// mensaje ya era terminal (éxito idempotente, sin escritura).
    pub written: bool,
}

/// Desenlace de [`SessionMutationGateway::abandon_terminal_write`] (H3 de
/// I3.2-D). El registro y el veredicto provienen de la MISMA re-lectura de la
/// base (coherencia entre veredicto y datos devueltos); la base sigue siendo
/// la verdad final frente a cualquier escritura que se haya intercalado.
#[derive(Debug)]
pub struct AbandonedTurn {
    /// Registro del mensaje tal como está en la base en la re-lectura.
    pub record: MessageRecord,
    /// `true`: la re-lectura encontró el mensaje terminal —la escritura
    /// efectió (o un cierre equivalente ya está en la base)—: el par se
    /// resuelve como CONFIRMADA (las huellas de exclusión se olvidan).
    /// `false`: el mensaje sigue NO terminal —la escritura falló de verdad—:
    /// se libera la exclusión y [`SessionMutationGateway::reconcile_interrupted_turn`]
    /// puede cerrar el turno con el desenlace honesto.
    pub confirmed: bool,
}

/// Resultado del circuito único de [`SessionMutationGateway::begin_turn`]
/// (reserva → persistir → confirmar bajo una sola toma de bloqueo de la
/// autoridad). El desenlace compensatorio se resuelve **fuera** del
/// circuito: el mutex de autoridad no es reentrante y [`GuardedMutations`]
/// lo toma él mismo.
enum TurnCircuit {
    /// La reserva de admisión rechazó (estado real de inferencias):
    /// cero escrituras, cero efectos sobre la admisión (defecto 2).
    Rejected(ChatIpcError),
    /// La persistición rechazó (autoridad viva, store no): la reserva se
    /// aborta por la red de seguridad del `Drop` del ticket y la base
    /// queda como estaba.
    PersistFailed(GuardedMutationError),
    /// Todo el circuito confirmó: turno persistido y admisión lanzada
    /// bajo la MISMA autoridad vigente (defecto 1).
    Admitted {
        ack: ChatSendAck,
        /// Id del mensaje asistente del turno, para el rastreo del par
        /// `(requestId, messageId)` que sólo el backend puede confirmar.
        assistant_message_id: String,
    },
    /// La persistición ocurrió pero la confirmación de admisión
    /// rechazó (camino defensivo del slot activo): el turno persistido
    /// debe compensarse fuera del circuito.
    CommitFailed {
        assistant: MessageRecord,
        admission: ChatIpcError,
    },
}

/// Un turno admitido y **rastreado** por el gateway (defecto 4 de I3.2-C):
/// el par `(request_id, assistant_message_id)` que el propio gateway registró
/// al admitir el turno. Sólo ese par puede confirmar su escritura terminal:
/// la identificación la aporta el backend, no el consumidor. La entrada se
/// crea al confirmar la admisión y se consume con la confirmación verificada
/// de la escritura (o con el abandono declarado).
#[derive(Clone)]
struct TrackedTurn {
    /// Conversación donde el gateway persistió el par de mensajes del turno.
    conversation_id: String,
    /// Id del mensaje asistente del turno (el que se cierra con el terminal).
    assistant_message_id: String,
    /// `true`: otra operación de confirmación/abandono sobre ESTE par está en
    /// curso (T0.I3.2-E). Linearización por par: la reclamación (marcar `busy`)
    /// es el punto único de entrada de cada operación sobre el par, de modo
    /// que lectura, escritura y liberación de un par nunca se entremezlan con
    /// las de otra operación sobre él (una operación concurrente del mismo par
    /// se rechaza con `turnOperationPending`). El mutex `tracked` sigue siendo
    /// hoja: la reclamación y su liberación son secciones críticas cortas que
    /// NUNCA se sostienen durante la autoridad, el almacén ni el estado del
    /// manager.
    busy: bool,
}

/// Gateway de coordinación integrada: autoridad de sesión, admisión de
/// inferencias, persistencia protegida y recuperación bajo reserva.
pub struct SessionMutationGateway {
    /// Autoridad compartida por todas las operaciones del gateway.
    authority: Arc<SessionAuthority>,
    /// Manager de inferencias (admisión, cancelación y reserva).
    manager: Arc<InferenceManager>,
    /// El mismo estado del almacenamiento que usa el puente IPC (lecturas del
    /// flujo de recuperación y delegación de mutaciones).
    storage: Arc<StorageState>,
    /// Mutaciones protegidas por la autoridad (T0.I3.2-A).
    mutations: GuardedMutations,
    /// Turnos admitidos pendientes de confirmación terminal, indexados por
    /// `request_id` (defecto 4 de I3.2-C). Mutex propio con secciones
    /// críticas cortas: NUNCA se adquiere dentro de otra cerradura (orden de
    /// bloqueo del módulo: autoridad → estado del manager → store; este
    /// mutex es hoja y siempre se toma y suelta suelto).
    tracked: Mutex<HashMap<String, TrackedTurn>>,
}

impl SessionMutationGateway {
    /// Construye el gateway con los tres componentes compartidos. No abre la
    /// base ni adquiere autoridad: ambas decisiones corresponden al llamador
    /// (en producción, al cableado futuro).
    pub fn new(
        authority: Arc<SessionAuthority>,
        manager: Arc<InferenceManager>,
        storage: Arc<StorageState>,
    ) -> Self {
        let mutations = GuardedMutations::new(Arc::clone(&authority), Arc::clone(&storage));
        Self {
            authority,
            manager,
            storage,
            mutations,
            tracked: Mutex::new(HashMap::new()),
        }
    }

    /// Persiste la intención del turno y admite la inferencia como un único
    /// circuito bajo una sola toma de bloqueo de la autoridad (garantías
    /// declaradas en la cabecera del módulo; defectos 1 y 2 de I3.2-C,
    /// resueltos):
    ///
    /// 1. **Reservar** (previo a toda escritura): [`InferenceManager::reserve_admission`]
    ///    hace check-and-reserve atómico contra el estado real de
    ///    inferencias. Un rechazo aquí no escribe NADA
    ///    ([`SessionGatewayError::AdmissionRejected`]): cero filas que
    ///    compensar.
    /// 2. **Persistir**: los dos mensajes del turno (los inserts son commits
    ///    separados del store —granularidad declarada en la cabecera—). Un
    ///    fallo aborta la reserva (ticket) y la base queda como estaba.
    /// 3. **Confirmar**: [`AdmissionTicket::commit`] —el evento `started` se
    ///    emite sólo con el turno ya persistido— bajo la MISMA autoridad:
    ///    una invalidación concurrente no puede intercalarse entre persistir
    ///    y admitir, así que **una autoridad invalidada no admite
    ///    inferencias** (la clausura ni siquiera se ejecuta sin autoridad
    ///    vigente).
    /// 4. **Compensar** (sólo si la confirmación rechaza —camino
    ///    defensivo—): cerrar el mensaje asistente como `failed` con el
    ///    código de admisión, tolerando el conflicto terminal de otro
    ///    escritor autorizado (ver [`Self::compensate_rejected_turn`]). La
    ///    compensación ocurre FUERA del circuito (el mutex de autoridad no es
    ///    reentrante). Sólo si el mensaje queda NO terminal se declara
    ///    ([`SessionGatewayError::AdmissionUncompensated`]).
    ///
    /// Con la admisión confirmada, el par `(requestId, messageId)` queda
    /// **rastreado** por el backend: sólo ese par puede confirmar la
    /// escritura terminal ([`Self::confirm_terminal_write`]).
    pub fn begin_turn(
        &self,
        session: &SessionId,
        input: BeginTurnInput<'_>,
    ) -> Result<ChatSendAck, SessionGatewayError> {
        self.begin_turn_with(session, input, Extra::default())
    }

    /// Quien habla con el motor (T10, fase 2: resumir no es un turno).
    pub(crate) fn manager(&self) -> &Arc<InferenceManager> {
        &self.manager
    }

    /// [`Self::begin_turn`], con las herramientas que el modelo puede usar (T8,
    /// fase 2b) y lo que haya que resumir antes (T10, fase 2).
    pub(crate) fn begin_turn_with(
        &self,
        session: &SessionId,
        input: BeginTurnInput<'_>,
        extra: Extra,
    ) -> Result<ChatSendAck, SessionGatewayError> {
        let BeginTurnInput {
            conversation_id,
            user_message,
            assistant_message,
            port,
            generation,
            profile_id,
            request,
            stream,
            sink,
        } = input;

        // Circuito único bajo una sola toma de bloqueo de la autoridad:
        // reserva → persistir → confirmar (sin huecos intercalables). La
        // clausura es síncrona y acotada (contrato de `with_authority`); la
        // compensación —que re-toma la autoridad vía `GuardedMutations`— se
        // resuelve fuera.
        let circuit = self
            .authority
            .with_authority(session, || {
                // 1) Reservar la admisión ANTES de escribir (defecto 2): el
                //    rechazo no deja ni una fila que compensar.
                let ticket = match self.manager.reserve_admission(generation, true) {
                    Ok(ticket) => ticket,
                    Err(admission) => return TurnCircuit::Rejected(admission),
                };
                // 2) Persistir la intención del turno. Si la persistición
                //    falla, el ticket se dropea sin desenlace: su `Drop`
                //    aborta la reserva (cero efectos sobre la admisión).
                let user = match self.storage.message_append(conversation_id, user_message) {
                    Ok(record) => record,
                    Err(err) => {
                        return TurnCircuit::PersistFailed(GuardedMutationError::Storage(err));
                    }
                };
                // La respuesta sigue a SU pregunta, no a lo que se vea entonces.
                let assistant_message = NewMessageInputDto {
                    follows: Some(FollowsDto {
                        after: Some(user.id),
                    }),
                    ..assistant_message
                };
                let assistant = match self
                    .storage
                    .message_append(conversation_id, assistant_message)
                {
                    Ok(record) => record,
                    Err(err) => {
                        // Granularidad declarada: el mensaje de usuario
                        // queda persistido (commits separados). No es un
                        // turno interrumpido (no hay asistente no
                        // terminal) y la recuperación no le fabrica nada.
                        return TurnCircuit::PersistFailed(GuardedMutationError::Storage(err));
                    }
                };
                // 3) Confirmar la admisión bajo la MISMA autoridad (defecto
                //    1): el `started` se emite sólo con el turno persistido.
                let assistant_id = assistant.id.clone();
                match ticket.commit_with(profile_id, port, request, stream, sink, extra) {
                    Ok(ack) => TurnCircuit::Admitted {
                        ack,
                        assistant_message_id: assistant_id,
                    },
                    Err(admission) => TurnCircuit::CommitFailed {
                        assistant,
                        admission,
                    },
                }
            })
            .map_err(SessionGatewayError::Authority)?;

        match circuit {
            TurnCircuit::Rejected(admission) => {
                Err(SessionGatewayError::AdmissionRejected { admission })
            }
            TurnCircuit::PersistFailed(err) => Err(SessionGatewayError::Mutation(err)),
            TurnCircuit::Admitted {
                ack,
                assistant_message_id,
            } => {
                // Rastreo del par (defecto 4): el registro ocurre antes de
                // devolver el `ack` —el consumidor sólo conoce el
                // `requestId` a partir del ack, así que ninguna confirmación
                // puede llegar antes que el rastreo—.
                self.tracked
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .insert(
                        ack.request_id.clone(),
                        TrackedTurn {
                            conversation_id: conversation_id.to_string(),
                            assistant_message_id,
                            busy: false,
                        },
                    );
                Ok(ack)
            }
            TurnCircuit::CommitFailed {
                assistant,
                admission,
            } => {
                // Camino defensivo (inalcanzable por diseño): compensar el
                // turno persistido FUERA del circuito.
                Err(self.compensate_rejected_turn(session, conversation_id, assistant, admission))
            }
        }
    }

    /// Paso 4 de [`Self::begin_turn`] (camino defensivo: la confirmación de
    /// admisión rechazó DESPUÉS de persistir), extraído como paso declarado y
    /// verificable de forma determinista (la carrera que tolera ocurre entre
    /// la persistición y la compensación, dentro de un circuito síncrono sin
    /// puntos de injerto para el consumidor). Cierra el mensaje asistente
    /// persistido como `failed` con el código de admisión —nunca se deja un
    /// placeholder no terminal que la recuperación «repare» como si hubiera
    /// sido una inferencia viva—.
    ///
    /// Se invoca FUERA del circuito de autoridad (el mutex no es reentrante:
    /// [`GuardedMutations`] lo toma él mismo).
    ///
    /// Tolerancia de conflicto terminal (garantía de la cabecera): si otro
    /// escritor autorizado (p. ej. una reconciliación bajo reserva) cerró el
    /// mensaje entre la persistición y la compensación, el store declara
    /// `terminalConflict` y la re-lectura verifica el terminal: el objetivo
    /// —ningún placeholder colgando— se cumplió y el resultado sigue siendo
    /// `AdmissionClosed`. Sólo si el mensaje queda NO terminal (o no puede
    /// verificarse) se declara `AdmissionUncompensated`.
    fn compensate_rejected_turn(
        &self,
        session: &SessionId,
        conversation_id: &str,
        asistente: MessageRecord,
        admission: ChatIpcError,
    ) -> SessionGatewayError {
        let closed_message_id = asistente.id.clone();
        let compensation = self.mutations.message_finish(
            session,
            &closed_message_id,
            MessageFinishInputDto {
                status: MessageStatus::Failed,
                content: asistente.content,
                reasoning_content: asistente.reasoning_content,
                request_id: asistente.request_id,
                profile_id: asistente.profile_id,
                model_id: asistente.model_id,
                finish_reason: None,
                error: Some(StoredError {
                    code: admission.code.clone(),
                    message: admission.message.clone(),
                }),
                usage: None,
                timings: None,
            },
        );
        match compensation {
            Ok(_) => SessionGatewayError::AdmissionClosed {
                admission,
                closed_message_id,
            },
            Err(GuardedMutationError::Storage(err)) if err.code == "terminalConflict" => {
                // Otro escritor autorizado cerró el mensaje en la carrera:
                // re-lectura para verificar el terminal. Si no puede
                // verificarse (mensaje desaparecido o base ilegible), se
                // declara sin compensar de forma conservadora: la
                // recuperación re-lee la verdad por su cuenta.
                match self.read_message(conversation_id, &closed_message_id) {
                    Ok(reread) if reread.status.is_some_and(|s| s.is_terminal()) => {
                        SessionGatewayError::AdmissionClosed {
                            admission,
                            closed_message_id,
                        }
                    }
                    _ => SessionGatewayError::AdmissionUncompensated {
                        admission,
                        compensation: GuardedMutationError::Storage(err),
                    },
                }
            }
            Err(compensation) => SessionGatewayError::AdmissionUncompensated {
                admission,
                compensation,
            },
        }
    }

    /// Persiste el terminal del turno con la autoridad de por medio y **sólo
    /// levanta la exclusión con el par completo verificado** (defecto 4 de
    /// I3.2-C, resuelto; H1/H2 de I3.2-D; evidencia positiva, vínculo al
    /// resultado real y linearización por par de I3.2-E). Secuencia
    /// fail-closed:
    ///
    /// 0. **Autoridad viva**: con la autoridad invalidada la operación se
    ///    rechaza (`authorityInvalidated`) antes que cualquier otra decisión:
    ///    cero efectos y código estable, sea cual sea el resto del estado.
    /// 1. **Linearización por par (I3.2-E)**: el par `(requestId, messageId)`
    ///    debe ser el que el gateway registró al admitir el turno
    ///    ([`SessionMutationGateway::begin_turn`]) y estar libre: la
    ///    reclamación (`busy`) es el punto único de entrada de la operación.
    ///    Un par ajeno, no rastreado, o que contradiga la
    ///    conversación/mensaje rastreados se rechaza (`untrackedTurn`)
    ///    **sin escribir** y sin levantar exclusión alguna; una operación
    ///    concurrente sobre el MISMO par se rechaza (`turnOperationPending`)
    ///    sin efectos.
    /// 2. **Evidencia positiva del worker (H1 de I3.2-D, revisado en
    ///    I3.2-E)**: el cierre se apoya en el terminal REAL que el worker
    ///    emitió ([`InferenceManager::recorded_terminal_outcome`]), no en la
    ///    ausencia de la petición del slot activo: si el worker sigue
    ///    generando, murió sin emitir terminal o la admisión sigue en
    ///    preparación, el cierre se rechaza (`terminalWritePremature`)
    ///    **sin escribir** y sin levantar exclusión alguna.
    /// 3. **Vínculo al resultado real de la inferencia (I3.2-E)**: el estado
    ///    terminal declarado debe coincidir con el desenlace que el worker
    ///    emitió de verdad (correlación uno a uno
    ///    `completed`/`cancelled`/`failed`/`disconnected`). Un cierre
    ///    terminal que lo contradiga se rechaza (`terminalOutcomeMismatch`)
    ///    **sin escribir** y sin levantar exclusión alguna: la
    ///    identificación del par no demuestra por sí sola la legitimidad del
    ///    desenlace declarado. Los estados NO terminales declarados los
    ///    diagnostica el almacén (`invalidInput`), no este vínculo.
    /// 4. **Atribución almacenada**: la lectura previa exige que la
    ///    conversación rastreada contenga el mensaje y que la atribución ya
    ///    persistida (el consumidor pudo enlazarla vía progreso) no
    ///    contradiga el `requestId` confirmado: una atribución ajena se
    ///    rechaza (`attributionConflict`) **sin escribir** (no se
    ///    re-atribuye un mensaje de otra petición).
    /// 5. **Sellado**: el gateway sella la atribución con el id rastreado
    ///    (el campo `requestId` del DTO se ignora): el registro persistido
    ///    tras escribir lleva el `requestId` confirmado.
    /// 6. **Escritura protegida** bajo autoridad. Un `terminalConflict` del
    ///    store se propaga intacto (política conservadora: ni la exclusión ni
    ///    el rastreo se tocan; la recuperación lo trata).
    /// 7. **Exclusión levantada sólo con la escritura verificada (H2 de
    ///    I3.2-D)**: la escritura terminal ocurrió con el par que el backend
    ///    rastrea, el registro lleva el id confirmado **y el registro quedó
    ///    terminal** → se olvida la ventana de finalizados, la lista de
    ///    escrituras sin confirmar Y la evidencia del terminal
    ///    ([`InferenceManager::forget_terminal_write`]) y el rastreo (con su
    ///    reclamación) se consume. La reserva de reconciliación puede
    ///    concederse de inmediato, sin esperar los 60 s conservadores. La
    ///    verificación es defensiva: un registro que no cumpla las condiciones
    ///    no confirma nada (fail-closed: la exclusión y el rastreo quedan
    ///    intactos, la reclamación se libera —reintentable— y el registro
    ///    devuelto dice la verdad de la base).
    ///
    /// Consecuencias declaradas: un `cancel` tardío posterior clasifica
    /// `requestUnknown` (la memoria de clasificación expiró de forma
    /// consciente) y una re-confirmación del mismo par es `untrackedTurn`
    /// (el rastreo se consume con la confirmación verificada). Un rechazo
    /// (autoridad, identificación, concurrencia del par, evidencia del
    /// worker, vínculo al desenlace, atribución o store) deja la ventana y el
    /// rastreo intactos y libera la reclamación: sin escritura confirmada no
    /// se levanta exclusión alguna y el par sigue siendo operable.
    pub fn confirm_terminal_write(
        &self,
        session: &SessionId,
        conversation_id: &str,
        request_id: &str,
        message_id: &str,
        input: MessageFinishInputDto,
    ) -> Result<MessageRecord, SessionGatewayError> {
        // 0) Autoridad viva (sondeo): una autoridad invalidada rechaza la
        // operación antes que cualquier otra decisión (cero efectos, código
        // estable). La escritura del paso 6 la vuelve a exigir bajo su misma
        // toma de bloqueo: una invalidación intercalada entre el sondeo y la
        // escritura la rechaza igualmente.
        self.authority
            .with_authority(session, || ())
            .map_err(SessionGatewayError::Authority)?;

        // 1) Linearización por par (I3.2-E): identificación por el backend
        // (defecto 4) + reclamación de la operación. Sección crítica corta
        // del mutex `tracked` (hoja: nunca se anida en otra cerradura).
        self.claim_turn(request_id, conversation_id, message_id)?;

        // 2) Evidencia positiva del worker (H1 revisado en I3.2-E): el
        // terminal REAL emitido. La ausencia de la petición del slot activo
        // NO es evidencia (worker retrasado, sustituido o muerto sin terminal:
        // fail-closed). Sección crítica corta del manager.
        let outcome = match self.manager.recorded_terminal_outcome(request_id) {
            Some(outcome) => outcome,
            None => {
                self.release_busy(request_id);
                return Err(SessionGatewayError::TerminalWritePremature {
                    request_id: request_id.to_string(),
                });
            }
        };

        // 3) Vínculo al resultado real de la inferencia (I3.2-E): el estado
        // terminal declarado no puede contradecir el desenlace emitido. Los
        // estados no terminales los diagnostica el almacén (paso 6).
        if input.status.is_terminal() && input.status != outcome_status(outcome) {
            self.release_busy(request_id);
            return Err(SessionGatewayError::TerminalOutcomeMismatch {
                request_id: request_id.to_string(),
                emitted: outcome.name().to_string(),
                declared: input.status.as_str().to_string(),
            });
        }

        // 4) Lectura previa: la conversación rastreada contiene el mensaje y
        // la atribución almacenada no contradice el requestId confirmado.
        // (Las lecturas no requieren autoridad.)
        let previous = match self.read_message(conversation_id, message_id) {
            Ok(record) => record,
            Err(err) => {
                self.release_busy(request_id);
                return Err(err);
            }
        };
        if let Some(stored) = previous.request_id.as_deref() {
            if stored != request_id {
                self.release_busy(request_id);
                return Err(SessionGatewayError::AttributionConflict {
                    request_id: request_id.to_string(),
                    stored_request_id: stored.to_string(),
                });
            }
        }

        // 5) Sellado de la atribución con el id rastreado: el registro
        // persistido tras escribir llevará el requestId confirmado.
        let mut finish = input;
        finish.request_id = Some(request_id.to_string());

        // 6) Escritura protegida bajo autoridad. Un rechazo (autoridad o
        // store, incluido `terminalConflict`) se propaga: la exclusión y el
        // rastreo quedan intactos y la reclamación se libera (política
        // conservadora, par reintentable).
        let record = match self.mutations.message_finish(session, message_id, finish) {
            Ok(record) => record,
            Err(err) => {
                self.release_busy(request_id);
                return Err(SessionGatewayError::Mutation(err));
            }
        };

        // 7) Escritura verificada (H2 de I3.2-D): ocurrió con el par que el
        // backend rastrea, el registro lleva el id confirmado y quedó
        // terminal. Sólo entonces se levanta la exclusión (ventana de
        // finalizados + lista de escrituras sin confirmar + evidencia del
        // terminal) y se consume el rastreo JUNTO con su reclamación. Si la
        // verificación falla (camino defensivo: con el sellado del paso 5 el
        // store siempre cumple), la exclusión y el rastreo quedan intactos
        // (fail-closed), la reclamación se libera (reintentable) y el
        // registro devuelto dice la verdad de la base.
        let verified = record.request_id.as_deref() == Some(request_id)
            && record.status.is_some_and(|status| status.is_terminal());
        if verified {
            self.manager.forget_terminal_write(request_id);
            self.tracked
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(request_id);
        } else {
            self.release_busy(request_id);
        }
        Ok(record)
    }

    /// Reclama el par para una operación de confirmación/abandono en curso
    /// (T0.I3.2-E): el par debe ser el rastreado por el gateway y coincidir
    /// con la conversación/mensaje declarados, y no puede tener otra
    /// operación en curso. Sección crítica corta del mutex `tracked` (hoja).
    ///
    /// Desenlaces:
    /// - `Ok(())`: par reclamado (`busy = true`); la operación debe liberar
    ///   la reclamación (rechazo → [`Self::release_busy`]) o consumirla con
    ///   la entrada (éxito → `remove`).
    /// - [`SessionGatewayError::UntrackedTurn`]: par no rastreado o que
    ///   contradice el par rastreado (cero efectos).
    /// - [`SessionGatewayError::TurnOperationPending`]: otra operación sobre
    ///   el mismo par está en curso (cero efectos; linearización por par).
    fn claim_turn(
        &self,
        request_id: &str,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<(), SessionGatewayError> {
        let mut tracked = self
            .tracked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry =
            tracked
                .get_mut(request_id)
                .ok_or_else(|| SessionGatewayError::UntrackedTurn {
                    request_id: request_id.to_string(),
                    message_id: message_id.to_string(),
                })?;
        if entry.conversation_id != conversation_id || entry.assistant_message_id != message_id {
            return Err(SessionGatewayError::UntrackedTurn {
                request_id: request_id.to_string(),
                message_id: message_id.to_string(),
            });
        }
        if entry.busy {
            return Err(SessionGatewayError::TurnOperationPending {
                request_id: request_id.to_string(),
            });
        }
        entry.busy = true;
        Ok(())
    }

    /// Libera la reclamación de un par tras un rechazo (T0.I3.2-E): la
    /// entrada sigue rastreada (el par es reintentable). Sección crítica
    /// corta del mutex `tracked` (hoja). Idempotente: un par ausente no tiene
    /// efecto (su entrada se consumió con una operación ganadora).
    fn release_busy(&self, request_id: &str) {
        if let Some(entry) = self
            .tracked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_mut(request_id)
        {
            entry.busy = false;
        }
    }

    /// Recupera un turno interrumpido bajo reserva de reconciliación vigente
    /// (flujo y supuestos declarados en la cabecera del módulo).
    ///
    /// Secuencia: reserva atómica → lectura del estado persistido →
    /// verificación (asistente; si ya es terminal, éxito idempotente sin
    /// escribir) → cierre terminal protegido bajo la reserva → liberación.
    /// **Preservación de los datos almacenados (defecto 5 de I3.2-C)**: el
    /// consumidor sólo aporta el desenlace ([`RecoveredFinish`]); contenido,
    /// razonamiento, atribución, métricas y tiempos se derivan del registro
    /// almacenado. En todo camino de salida la exclusión se levanta
    /// (liberación explícita al éxito; red de seguridad del `Drop` al
    /// rechazar), y esa liberación nunca se sostiene sobre otra cerradura.
    pub fn reconcile_interrupted_turn(
        &self,
        session: &SessionId,
        input: ReconcileInput<'_>,
    ) -> Result<ReconciledTurn, SessionGatewayError> {
        // 1) Reserva: check-and-reserve atómico sobre el estado real de la
        // inferencia. Un rechazo aquí no toca la base (cero efectos).
        let reservation = self
            .manager
            .reserve_reconciliation(input.interrupted_request_id)
            .map_err(SessionGatewayError::Reconciliation)?;

        // 2) Lectura del estado persistido (todavía sin escrituras).
        let current = match self.read_message(input.conversation_id, input.message_id) {
            Ok(record) => record,
            Err(err) => {
                drop(reservation);
                return Err(err);
            }
        };
        if current.role != MessageRole::Assistant {
            drop(reservation);
            return Err(storage_error(
                "invalidInput",
                format!(
                    "El mensaje «{}» no es del asistente: la reconciliación sólo cierra turnos de inferencia",
                    input.message_id
                ),
            ));
        }
        let status = match current.status {
            Some(status) => status,
            None => {
                drop(reservation);
                return Err(storage_error(
                    "invalidInput",
                    format!(
                        "El mensaje asistente «{}» no tiene estado: no se puede reconciliar",
                        input.message_id
                    ),
                ));
            }
        };

        // 3) Ya terminal: éxito idempotente, sin escribir (la exclusión se
        // levanta de forma explícita).
        if status.is_terminal() {
            reservation
                .release()
                .map_err(SessionGatewayError::Reconciliation)?;
            return Ok(ReconciledTurn {
                record: current,
                written: false,
            });
        }

        // 4) Cierre terminal honesto bajo la reserva vigente, PRESERVANDO el
        // registro almacenado (defecto 5): el consumidor sólo aporta el
        // desenlace (`RecoveredFinish`); contenido, razonamiento y
        // atribución se toman del registro leído. `usage` y `timings` viajan
        // `None`: el store los conserva por COALESCE —un turno interrumpido
        // no tuvo métricas del motor y no se inventan—.
        let finish = MessageFinishInputDto {
            status: input.finish.status,
            content: current.content.clone(),
            reasoning_content: current.reasoning_content.clone(),
            request_id: current.request_id.clone(),
            profile_id: current.profile_id.clone(),
            model_id: current.model_id.clone(),
            finish_reason: input.finish.finish_reason,
            error: input.finish.error,
            usage: None,
            timings: None,
        };
        match self
            .mutations
            .message_finish(session, input.message_id, finish)
        {
            Ok(record) => {
                reservation
                    .release()
                    .map_err(SessionGatewayError::Reconciliation)?;
                Ok(ReconciledTurn {
                    record,
                    written: true,
                })
            }
            Err(GuardedMutationError::Storage(err)) if err.code == "terminalConflict" => {
                // Alguien confirmó el terminal entre la lectura y la
                // escritura (supuesto declarado: los comandos de
                // almacenamiento son actos del propio consumidor). Se re-lee:
                // si el registro quedó terminal, éxito idempotente.
                match self.read_message(input.conversation_id, input.message_id) {
                    Ok(reread) if reread.status.is_some_and(|s| s.is_terminal()) => {
                        reservation
                            .release()
                            .map_err(SessionGatewayError::Reconciliation)?;
                        Ok(ReconciledTurn {
                            record: reread,
                            written: false,
                        })
                    }
                    _ => {
                        drop(reservation);
                        Err(SessionGatewayError::Mutation(
                            GuardedMutationError::Storage(err),
                        ))
                    }
                }
            }
            Err(other) => {
                // Autoridad o store: se propaga intacto. La red de seguridad
                // del `Drop` levanta la exclusión (nunca se sostiene sobre
                // otra cerradura: la mutación ya terminó).
                drop(reservation);
                Err(SessionGatewayError::Mutation(other))
            }
        }
    }

    /// Resuelve una escritura terminal que el consumidor declara FALLIDA y
    /// que no va a reintentar (H3 de I3.2-D): «las escrituras fallidas
    /// permanecen identificables y recuperables». Sin esta operación, un
    /// rechazo de [`Self::confirm_terminal_write`] dejaría la exclusión
    /// colgada para siempre: la lista `unconfirmed` bloquea la reconciliación
    /// GLOBAL (todas las conversaciones) y ningún consumidor puede levantarla
    /// —ni el tiempo ni un cancel tardío—, así que el turno fallido quedaría
    /// sin recuperarse y bloquearía a los demás.
    ///
    /// Secuencia (cero escrituras en la base en todo camino):
    ///
    /// 0. **Autoridad viva**: con la autoridad invalidada la operación se
    ///    rechaza (`authorityInvalidated`) antes que cualquier otra decisión:
    ///    cero efectos y código estable.
    /// 1. **Linearización por par (I3.2-E)**: el mismo par verificado que
    ///    `confirm_terminal_write` (rastreado + conversación + mensaje) y
    ///    libre (reclamación `busy`). Un par ajeno se rechaza (`untrackedTurn`)
    ///    sin tocar nada; una operación concurrente sobre el MISMO par se
    ///    rechaza (`turnOperationPending`) sin efectos: el veredicto de un
    ///    abandono y una escritura de confirmación del mismo par nunca se
    ///    entremezlan (la ventana «veredicto falso vs escritura tardía» queda
    ///    cerrada).
    /// 2. **Sin liberación indebida mientras el worker genere (I3.2-E)**: un
    ///    worker que sigue generando (slot activo sin terminal emitido) se
    ///    rechaza (`workerStillGenerating`) sin tocar la base, las huellas ni
    ///    el rastreo: liberar la exclusión con la inferencia viva abriría la
    ///    reconciliación sobre un turno que aún produce. Un worker que salió
    ///    del slot (emitió su terminal o murió sin emitirlo —error real—) ya
    ///    no genera: el abandono se admite y la re-lectura decide (recuperación
    ///    sin bloqueos permanentes).
    /// 3. **Re-lectura bajo autoridad viva** (la memoria no vale): si el
    ///    mensaje quedó terminal, la escritura efectió o un cierre equivalente
    ///    ya está en la base → desenlace [`AbandonedTurn::confirmed`] =
    ///    `true`. Si sigue NO terminal, la escritura falló de verdad →
    ///    desenlace `false`. Un rechazo de la re-lectura (autoridad o
    ///    recursos inexistentes) se propaga intacto, libera la reclamación y
    ///    NO levanta exclusión alguna (política conservadora, igual que
    ///    `confirm_terminal_write`).
    /// 4. **Liberación**: se olvidan las huellas de exclusión de la petición
    ///    ([`InferenceManager::forget_terminal_write`]: ventana de
    ///    finalizados + lista de escrituras sin confirmar + evidencia del
    ///    terminal) y se consume el rastreo JUNTO con su reclamación (ambos
    ///    desenlaces). En el desenlace `false` el mensaje queda NO terminal:
    ///    la recuperación puede cerrarlo con el desenlace honesto. En el
    ///    desenlace `true` la reconciliación eventual sobre ese mensaje es un
    ///    éxito idempotente.
    ///
    /// El paso 4 ocurre FUERA de la autoridad (el mutex no es reentrante y
    /// `forget_terminal_write` adquiere el estado del manager). La
    /// linearización por par (paso 1) garantiza que ninguna otra operación
    /// del gateway sobre ESTE par se entremezle; los escritores ajenos a
    /// través del gateway (actos del propio consumidor, supuesto declarado de
    /// la cabecera) los arbitra la base: el veredicto y el registro devuelto
    /// provienen de la MISMA re-lectura (coherentes entre sí). Idempotente por
    /// posesión: un par ya consumido es `untrackedTurn`.
    pub fn abandon_terminal_write(
        &self,
        session: &SessionId,
        request_id: &str,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<AbandonedTurn, SessionGatewayError> {
        // 0) Autoridad viva (sondeo): misma política que la confirmación.
        self.authority
            .with_authority(session, || ())
            .map_err(SessionGatewayError::Authority)?;

        // 1) Linearización por par (I3.2-E): el mismo par que la confirmación
        // + reclamación de la operación. Sección crítica corta del mutex
        // `tracked` (hoja).
        self.claim_turn(request_id, conversation_id, message_id)?;

        // 2) Sin liberación indebida mientras el worker genere (I3.2-E): sólo
        // el slot activo con el terminal aún sin emitir genera. Sección
        // crítica corta del manager (hoja respecto a `tracked`: ya soltado).
        if self.manager.worker_still_generating(request_id) {
            self.release_busy(request_id);
            return Err(SessionGatewayError::WorkerStillGenerating {
                request_id: request_id.to_string(),
            });
        }

        // 3) Re-lectura bajo autoridad viva: el veredicto sale DE LA BASE.
        // La clausura es síncrona y acotada (contrato de `with_authority`);
        // su error interno ya es `SessionGatewayError` (lo produce
        // `read_message`) y se propaga tal cual (liberando la reclamación).
        let relectura = self
            .authority
            .with_authority(session, || {
                let record = self.read_message(conversation_id, message_id)?;
                let confirmed = record.status.is_some_and(|status| status.is_terminal());
                Ok::<_, SessionGatewayError>((record, confirmed))
            })
            .map_err(SessionGatewayError::Authority)?;
        let (record, confirmed) = match relectura {
            Ok(pair) => pair,
            Err(err) => {
                self.release_busy(request_id);
                return Err(err);
            }
        };

        // 4) Liberación (fuera de la autoridad): las huellas de exclusión se
        // olvidan y el rastreo se consume junto con su reclamación (ambos
        // desenlaces).
        self.manager.forget_terminal_write(request_id);
        self.tracked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(request_id);

        Ok(AbandonedTurn { record, confirmed })
    }

    /// Lectura sin guarda del mensaje indicado (las lecturas no mutan: no
    /// requieren autoridad; el flujo de reconciliación las usa para verificar
    /// el estado antes de escribir).
    fn read_message(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<MessageRecord, SessionGatewayError> {
        let known = self
            .storage
            .conversation_get(conversation_id)
            .map_err(|err| SessionGatewayError::Mutation(GuardedMutationError::Storage(err)))?;
        if known.is_none() {
            return Err(storage_error(
                "conversationNotFound",
                format!("No existe la conversación «{conversation_id}»."),
            ));
        }
        // Puede no estar a la vista: un turno interrumpido se cierra igual en
        // cualquier rama (T8, fase 1c).
        self.storage
            .message_get(message_id)
            .map_err(|err| SessionGatewayError::Mutation(GuardedMutationError::Storage(err)))?
            .filter(|message| message.conversation_id == conversation_id)
            .ok_or_else(|| {
                storage_error(
                    "messageNotFound",
                    format!("No existe el mensaje «{message_id}» en la conversación «{conversation_id}»."),
                )
            })
    }
}

/// Error de storage con código estable propio del gateway (recursos
/// inexistentes detectados en la lectura de recuperación).
fn storage_error(code: &str, message: impl Into<String>) -> SessionGatewayError {
    SessionGatewayError::Mutation(GuardedMutationError::Storage(StorageCommandError {
        code: code.to_string(),
        message: message.into(),
    }))
}

/// Correlación UNO A UNO entre el desenlace terminal REAL que el worker
/// emitió ([`TerminalOutcome`], T0.I3.2-E) y el estado terminal que el
/// almacenamiento le corresponde: la confirmación terminal se vincula al
/// resultado real de la inferencia y un cierre que declare un estado distinto
/// del emitido se rechaza (`terminalOutcomeMismatch`) sin escribir.
fn outcome_status(outcome: TerminalOutcome) -> MessageStatus {
    match outcome {
        TerminalOutcome::Completed => MessageStatus::Completed,
        TerminalOutcome::Cancelled => MessageStatus::Cancelled,
        TerminalOutcome::Failed => MessageStatus::Failed,
        TerminalOutcome::Disconnected => MessageStatus::Disconnected,
    }
}

impl Drop for SessionMutationGateway {
    fn drop(&mut self) {
        // Liberación de recursos (H3 de I3.2-D; seguridad revisada en
        // I3.2-E): los turnos rastreados ya no pueden confirmar su escritura
        // terminal (su rastreo muere con el gateway), así que sus huellas de
        // exclusión DEBEN olvidarse: si no, la lista `unconfirmed` del manager
        // bloquearía la reconciliación GLOBAL para siempre (un rechazo de
        // escritura terminal que nadie reintentará colgaría a todas las
        // conversaciones). Sólo se olvidan los pares PROPIOS: las huellas de
        // otros gateway/otras admittedades no se tocan.
        //
        // Por qué esto NO es una liberación indebida con trabajo pendiente
        // (I3.2-E): el `Drop` no puede solaparse con una operación en curso
        // (una llamada a un método exige un `Arc` vivo), así que ningún par
        // puede estar «ocupado» aquí. Olvidar las huellas de un par cuyo
        // worker SIGUE generando tampoco abre la reconciliación de forma
        // indebida: las comprobaciones conservadoras del propio manager
        // (`reserve_reconciliation`) siguen rechazando mientras exista un
        // worker activo (`inferenceActive`), una admisión en preparación
        // (`admissionPending`) o una escritura sin confirmar; y un turno cuyo
        // worker ya salió del slot queda protegido por la ventana de
        // finalizados hasta su cierre honesto. La exclusión que el `Drop`
        // libera sólo es la que sostiene turnos que NADIE confirmará: su
        // recuperación honesta es exactamente el desenlace correcto.
        //
        // Orden de bloqueo: el mutex `tracked` (hoja) se suelta antes de
        // adquirir el estado del manager (`forget_terminal_write`).
        let propios: Vec<String> = self
            .tracked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain()
            .map(|(request_id, _)| request_id)
            .collect();
        for request_id in propios {
            self.manager.forget_terminal_write(&request_id);
        }
    }
}

#[cfg(test)]
mod tests;
