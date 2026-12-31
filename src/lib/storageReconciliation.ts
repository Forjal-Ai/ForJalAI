/**
 * Reconciliación asíncrona de mensajes no terminales persistidos
 * (Fase 2.1E.3B.6.4-C, T4).
 *
 * Situación que cubre (T3, decisión 42): una conversación recuperada del
 * almacén puede contener asistentes con estado NO terminal (`submitting`,
 * `streaming`, `cancelling`): el proceso se interrumpió antes de que el motor
 * emitiera un evento terminal. T3 los conserva como CANDIDATOS y bloquea la
 * conversación para nuevos turnos (`historyNeedsReconciliation`); T4 ofrece
 * cerrarlos de forma segura y a demanda.
 *
 * Separación de responsabilidades (no se mezcla con ninguna capa existente):
 * - `ConversationStoragePort` escribe el cierre en el almacén;
 * - `ConversationHydrator` y `ConversationController` siguen siendo los dueños
 *   de la historia viva y de la admisión;
 * - este módulo NO recrea el turno NI reactiva la inferencia: solo escribe un
 *   cierre declarado localmente, verifica lo que hay en el almacén, y pide al
 *   hidratador que vuelva a leer.
 *
 * Reglas duras que definen el módulo:
 * - A demanda y de UNA conversación. Nada de escaneos al arrancar.
 * - Antes de escribir: se RELEE el registro (`getConversation`), se mapea con
 *   `mapStoredConversation` y se somete a la ADMISIÓN OBLIGATORIA; se comprueba
 *   identidad/propiedad de TODOS los mensajes, el ciclo de vida de la
 *   conversación (sin borrado pendiente, sin otra conversación en vivo con el
 *   mismo id) y que ningún turno vivo de esta instancia posea los mensajes
 *   objetivo.
 * - La ausencia de inferencia en memoria NO prueba la ausencia de otro
 *   escritor: no existe guarda de instancia única ni bloqueo entre conexiones
 *   (limitación declarada, pre-T0). Lo que sí hay es VERIFICACIÓN
 *   POST-ESCRITURA: la terminal afirmada se vuelve a leer en el almacén y solo
 *   se declara `confirmed` si coincide.
 * - Idempotencia por el arbiter del almacén (`finish_message`, decisión 43):
 *   reafirmar el MISMIMO cierre es un no-op benigno; afirmar una terminal
 *   DISTINTA es `terminalConflict` y deja el estado intacto. Nunca se reescribe
 *   una terminal existente y nunca se inventa `finishReason`, métricas ni
 *   tiempos.
 * - Un mensaje interrumpido NO pasa a `completed`: se afirma `failed` con el
 *   código de error de recuperación `storageRecoveredInterruption`, que es
 *   local y distingue el fallo de recuperación de un error real del motor.
 *
 * Ningún await es cancelable (no hay `AbortController` en el puerto): las
 * escrituras ya iniciadas se declaran in-cancelables y siempre se verifican
 * contra el almacén. `dispose()` no admite nuevas operaciones y no publica
 * resultados tras la liberación.
 */

import type {
  ConversationStoragePort,
  ConversationWithMessagesDto,
  MessageFinishInputDto,
  MessageRecordDto,
  StorageCommandErrorDto,
  StoredMessageStatusDto,
} from "./storage";
import { TERMINAL_STORED_STATUSES, asStorageError } from "./storage";
import type { HydratedConversationDto } from "./storageMapping";
import {
  admitHydratedConversation,
  isHydratedPhaseTerminal,
  mapStoredConversation,
} from "./storageMapping";
import type { TurnPhase } from "./inferenceController";
import type { HydrationControllerTarget } from "./storageHydration";

/* ─────────────── Cierre de recuperación ─────────────── */

/**
 * Estado terminal que se afirma para un turno interrumpido. `failed` es el
 * único honesto: el turno NO terminó por el motor. `cancelled` queda solo para
 * lo que fue una cancelación; aquí no hay prueba de ello.
 */
export const RECOVERED_FINISH_STATUS: StoredMessageStatusDto = "failed";

/**
 * `finishReason` que registra el backend (`interrupted`, decisión 30). Se fija
 * aquí porque el cierre es local: el motor nunca emitió ese evento.
 */
export const RECOVERED_FINISH_REASON = "interrupted" as const;

/**
 * Código de error LOCAL de recuperación. Distinto de cualquier error del motor
 * (los suyos son cadenas sin prefijo, como `process_disconnected` o los
 * preflight `preflight_*`): con este prefijo queda imposible confundirlos.
 */
export const RECOVERED_ERROR_CODE = "storageRecoveredInterruption";

/** Mensaje de recuperación: declara el cierre local, jamás un evento del motor. */
export const RECOVERED_ERROR_MESSAGE =
  "Este turno se recuperó del almacén con estado no terminal: la aplicación se " +
  "cerró o se reinició antes de que se confirmara su desenlace. El turno no se " +
  "reanudó ni se volvió a enviar; se cerró localmente como interrumpido. El " +
  "parcial conservado es el que quedó persistido.";

/* ─────────────── Tipos públicos ─────────────── */

/**
 * Códigos de fallo declarados por la reconciliación. Son de este módulo: los
 * de almacén (`StorageErrorCode`) viajan dentro de `ReconciliationError.code`
 * cuando el origen es el puerto, y se conservan íntegros.
 */
export type ReconciliationFailureCode =
  /** Lectura o escritura rechazada por el almacén sin código tipado (el
   *  rechazo cae al `asStorageError` genérico). */
  | "storageUnavailable"
  /** La conversación ya no existe en el almacén. */
  | "conversationNotFound"
  /** Hay un borrado esperando confirmación: la conversación está muerta. */
  | "deletePending"
  /** Admisión/identidad: el registro del almacén no es admisible. */
  | "recordRejected"
  /** Estado del almacén ilegible/incompatible (map o guardas internas). */
  | "recordInvalid"
  /** Esta instancia posee algún mensaje objetivo: no es histórico. */
  | "turnActive"
  /** El id pertenece a otra conversación en vivo de esta instancia. */
  | "identityConflict"
  /** El id está en la historia viva de esta instancia: es presente, no
   *  histórico. La reconciliación solo trabaja sobre histórico no leído. */
  | "liveConversation"
  /** La conversación cambió de vida (creada/adoptada/borrada) en el vuelo. */
  | "staleEpoch"
  /** Rechazo del almacén al afirmar la terminal (código original). */
  | "writeFailed"
  /** El almacén contenía una terminal DISTINTA: no se reescribe (otro escritor
   *  solo puede ser de otra instancia: ver la limitación pre-T0). */
  | "terminalConflict"
  /** Escritura supuesta pero el almacén no la confirma al releer. */
  | "verificationFailed"
  /** La fila del mensaje no existe en la lectura final: se declara la ausencia
   *  del registro, sin afirmar ni desdecir la escritura (C.1, C). */
  | "recordAbsent"
  /** La relectura de verificación falló: estado del almacén desconocido. */
  | "verificationReadFailed"
  /** La relectura del hidratador tras el cierre falló (el almacén sí está cerrado). */
  | "reloadFailed"
  /** El reconciliador o el controlador están liberados. */
  | "disposed";

export interface ReconciliationError {
  code: ReconciliationFailureCode | string;
  message: string;
}

export type ReconciliationOutcome =
  /** Todos los asistentes del registro ya eran terminales: nada que cerrar. */
  | "clean"
  /** Todos los candidatos quedaron terminales y confirmados en el almacén. */
  | "reconciled"
  /** Algunos confirmados, otros declarados por escrito: nunca silencioso. */
  | "reconciledPartial"
  /** Ningún candidato confirmado (o un fallo previo impidió escribir). */
  | "declaredFailure"
  /** El almacén ya no tiene la conversación (borrada durante el vuelo). */
  | "conversationDeleted"
  /** La conversación está muerta para el ciclo de vida local. */
  | "conversationGone"
  /** Admisión/identidad rechazada antes de escribir nada. */
  | "rejected"
  /** Hay un turno vivo de esta instancia sobre el id: no se toca nada. */
  | "turnActive"
  /** El registro no es histórico propio: no se toca nada. */
  | "notReconcilable"
  /** El ciclo de vida cambió durante el vuelo. */
  | "stale"
  /** El reconciliador o el controlador están liberados. */
  | "disposed"
  /** El almacén no confirma el estado escrito: se declara, no se afirma. */
  | "verificationFailed";

export type ReconciliationCandidateOutcome =
  /** Cierre afirmado y confirmado por la relectura del almacén. */
  | "confirmed"
  /** El almacén ya tenía exactamente este mismo cierre (reafirmación idempotente
   *  rechazada/no necesaria): terminal y confirmado por lectura. */
  | "confirmedIdentical"
  /** El almacén rechazó la escritura (código original en `error`). */
  | "writeRejected"
  /** El cierre no quedó confirmado por lectura: se declara, no se afirma. */
  | "notConfirmed"
  /** No se intentó la escritura (ciclo de vida roto o liberado). */
  | "skippedLifecycle";

export interface ReconciliationCandidateResult {
  messageId: string;
  outcome: ReconciliationCandidateOutcome;
  /** Estado terminal que contiene el almacén al verificar (`null` = el almacén
   *  declaró ausencia de estado, no que se perdió). */
  storedStatus?: StoredMessageStatusDto | null;
  /** Estado terminal que contiene el almacén al verificar (si hay lectura). */
  storedErrorCode?: string;
  error?: ReconciliationError;
}

export type ReconciliationMemoryState =
  /** La memoria viva tiene los candidatos y ya están terminal. */
  | "updated"
  /** La memoria viva conserva un candidato no terminal: la readopción fue
   *  rechazada (el almacén SÍ está cerrado; la memoria, pendiente). */
  | "stale"
  /** La conversación no está en la memoria viva (nada que readoptar). */
  | "absent"
  /** No se pudo comprobar (fallo de lectura o controlador liberado). */
  | "unknown";

export interface ConversationReconciliationResult {
  conversationId: string;
  outcome: ReconciliationOutcome;
  /** Candidatos detectados en la lectura verificada inicial. */
  candidates: number;
  /** Confirmados como terminales por una lectura del almacén. */
  confirmed: number;
  /** Cierres declarados sin confirmación de terminal en el almacén. */
  declared: number;
  /** Estado de la memoria viva tras la relectura del hidratador. */
  memoryState: ReconciliationMemoryState;
  results: readonly ReconciliationCandidateResult[];
  error?: ReconciliationError;
  /** Error del almacén en el releído de verificación final. */
  verificationError?: ReconciliationError;
  /** Error del hidratador al releer tras el cierre; el almacén sigue cerrado. */
  reloadError?: ReconciliationError;
}

/** Lo que sabe el reconciliador sin haber terminado aún (para la UI). */
export interface ReconciliationProgressSnapshot {
  conversationId: string;
  running: true;
  candidateIds: readonly string[];
  /** ids ya confirmados terminales en el almacén en este vuelo. */
  confirmedIds: readonly string[];
  /** ids cuyo cierre fue declarado sin confirmación en este vuelo. */
  declaredIds: readonly string[];
}

/** Vista del controlador que necesita el reconciliador (estructural). */
export interface ReconciliationControllerTarget
  extends HydrationControllerTarget,
    TurnReservation {
  /** ¿Qué conversación de esta instancia conoce esta identidad (propia o
   *  reservada desde el almacén)? `null` = ninguna. El reconciliador la usa
   *  para NO tocar mensajes cuyo id está reservado por OTRA conversación
   *  (2.1E.3B.6.4B.6.4B.6.4-C.1, B). */
  identityOwnerOf(id: string): string | null;
  /** ¿El id fue emitido por esta instancia o marcado por un conflicto de
   *  identidad? Un id propio (vivo, borrado o en conflicto) jamás es
   *  histórico ajeno y bloquea la escritura sin tocar nada (C.1, B). */
  isIdentityLocallyIssued(id: string): boolean;
}

export interface ConversationReconcilerOptions {
  port: ConversationStoragePort;
  controller: ReconciliationControllerTarget;
  /** Relectura del hidratador (`reloadConversation`): tras cerrar el almacén,
   *  la conversación vuelve a leerse y se re-somete a admisión por la vía de
   *  siempre. El reconciliador no escribe en la memoria directamente. */
  reload?: (conversationId: string) => Promise<void>;
  /** ¿Hay hidratación pendiente para esta conversación (`needsRehydration` del
   *  hidratador)? Manda en el camino SIN candidatos: releer allí solo tiene
   *  sentido para completar una hidratación que quedó pendiente; hacerlo sobre
   *  una conversación de la que nadie pidió leer traería histórico a la memory
   *  por casualidad (2.1E.3B.6.4B.6.4B.6.4-C.1, F). */
  hydrationPending?: (conversationId: string) => boolean;
}

/** Puerta de exclusividad de turnos que el controlador debe satisfacer. */
export interface TurnReservation {
  hasActiveTurnFor(conversationId: string): boolean;
  beginTurn(conversationId: string): void;
  endTurn(conversationId: string): void;
}

/* ─────────────── Ayudas ─────────────── */

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** ¿Es un rechazo tipado del almacén (`StorageCommandErrorDto`)? */
export function isStorageCommandError(value: unknown): value is StorageCommandErrorDto {
  if (!isRecord(value)) return false;
  return typeof value.code === "string" && typeof value.message === "string";
}

function failure(code: ReconciliationFailureCode, message: string): ReconciliationError {
  return { code, message };
}

function fromStorageError(error: StorageCommandErrorDto, fallbackCode: ReconciliationFailureCode): ReconciliationError {
  // El código original del almacén se conserva íntegro: la capa superior tiene
  // que poder distinguir `terminalConflict` de `conversationNotFound`.
  return { code: error.code || fallbackCode, message: error.message };
}

/** ¿El veredicto del candidato afirma, con prueba de lectura, que el cierre
 *  está en el almacén? Incluye la confirmación por relectura tras una respuesta
 *  perdida (`confirmedIdentical`): es el mismo hecho probado. */
function outcomeIsConfirmed(outcome: ReconciliationCandidateOutcome): boolean {
  return outcome === "confirmed" || outcome === "confirmedIdentical";
}

function statusIsTerminal(status: StoredMessageStatusDto | null): boolean {
  return status !== null && TERMINAL_STORED_STATUSES.includes(status);
}

/** ¿Es un error del controlador con ese código? (comprobación estructural: así
 *  el módulo no importa nada en tiempo de ejecución del controlador). */
function isControllerError(rejection: unknown, code: string): boolean {
  return isRecord(rejection) && rejection.code === code;
}

/** Registro del almacén mapeado y admitido, o el rechazo declarado. */
interface VerifiedRecord {
  mapped: HydratedConversationDto;
  error: null;
}

interface RejectedRecord {
  mapped: null;
  error: ReconciliationError;
}

/** El registro recuperado pasa la MISMA puerta que la hidratación: mapeo puro
 *  + admisión. No se improvisa una segunda validación ni se tolera nada que la
 *  hidratación rechazaría. */
function verifyStoredRecord(
  record: ConversationWithMessagesDto,
  conversationId: string,
): VerifiedRecord | RejectedRecord {
  if (!isRecord(record) || !Array.isArray(record.messages)) {
    return {
      mapped: null,
      error: failure("recordInvalid", "El registro del almacén no tiene la forma esperada."),
    };
  }
  if (record.messages.some((message) => !isRecord(message))) {
    return {
      mapped: null,
      error: failure("recordInvalid", "Un registro del almacén contiene un mensaje mal formado."),
    };
  }
  const mapped = mapStoredConversation(record);
  const admission = admitHydratedConversation(mapped, conversationId);
  if (!admission.admitted) {
    const codes = admission.defects.map((defect) => defect.code).join(", ");
    return {
      mapped: null,
      error: failure(
        "recordRejected",
        `El registro recuperado no supera la admisión (${codes}): ` +
          (admission.defects[0] !== undefined ? describeDefect(admission.defects[0]) : "sin detalle"),
      ),
    };
  }
  return { mapped: admission.conversation, error: null };
}

function describeDefect(defect: { code: string; messageId?: string; conversationId?: string }): string {
  const where = defect.messageId !== undefined ? ` mensaje ${defect.messageId}` : "";
  return `anomalía ${defect.code}${where}`;
}

/** Candidatos en el orden declarado por el mapeo (`needsReconciliation`), con
 *  su fila original del almacén (la fuente de los datos que se conservan). */
function candidateRows(
  record: ConversationWithMessagesDto,
  candidateIds: readonly string[],
): MessageRecordDto[] {
  const byId = new Map<string, MessageRecordDto>();
  for (const message of record.messages) byId.set(message.id, message);
  const rows: MessageRecordDto[] = [];
  for (const id of candidateIds) {
    const row = byId.get(id);
    if (row !== undefined) rows.push(row);
  }
  return rows;
}

/** Cierre que se afirma: contenido/razonamiento íntegros, nada inventado. */
function recoveredFinish(message: MessageRecordDto): MessageFinishInputDto {
  return {
    status: RECOVERED_FINISH_STATUS,
    content: message.content,
    reasoningContent: message.reasoningContent,
    requestId: message.requestId,
    profileId: message.profileId,
    modelId: message.modelId,
    finishReason: RECOVERED_FINISH_REASON,
    error: {
      code: RECOVERED_ERROR_CODE,
      message: RECOVERED_ERROR_MESSAGE,
    },
    // Métricas y tiempos: `null` absoluto. Un turno interrumpido no tuvo
    // desenlace del motor y no se inventan números.
    usage: null,
    timings: null,
  };
}

/** ¿El almacén contiene EXACTAMENTE este cierre de recuperación? La comparación
 *  es contra el REGISTRO COMPLETO (2.1E.3B.6.4B.6.4B.6.4-C.1, C): una terminal
 *  con el mismo código y el mismo `finishReason` pero contenido, solicitud,
 *  perfil, modelo, métricas o metadatos distintos no es «nuestro» cierre, es
 *  otro cierre que casualmente repite tres campos, y afirmar `confirmedIdentical`
 *  sobre ella sería afirmar sin prueba. La comparación se hace contra lo que el
 *  candidato leído ANTES de escribir debería ser tras aplicarle el cierre
 *  declarado con la semántica real de `finish_message` (decisión 43): se
 *  sobrescriben contenido y campos terminales, y TODO lo demás se conserva con
 *  `COALESCE` —incluidas métricas y tiempos previos, porque el cierre de
 *  recuperación envía `usage: null` y `timings: null`—, así que esos valores
 *  anteriores son parte de lo que debe seguir existiendo para confirmar. */
function matchesRecoveredFinish(
  candidate: MessageRecordDto,
  finish: MessageFinishInputDto,
  record: MessageRecordDto,
): boolean {
  return (
    record.id === candidate.id &&
    record.conversationId === candidate.conversationId &&
    record.seq === candidate.seq &&
    record.role === candidate.role &&
    record.requestId === candidate.requestId &&
    record.profileId === candidate.profileId &&
    record.modelId === candidate.modelId &&
    record.createdAtMs === candidate.createdAtMs &&
    record.content === finish.content &&
    sameJsonValue(record.reasoningContent, finish.reasoningContent) &&
    record.status === RECOVERED_FINISH_STATUS &&
    record.finishReason === RECOVERED_FINISH_REASON &&
    sameJsonValue(record.error, finish.error) &&
    // Métricas y tiempos: el cierre de recuperación envía `null`, que el
    // almacén COALESCE conserva. Lo que había antes de cerrar tiene que seguir
    // ahí; lo que no había tiene que seguir sin estar.
    sameJsonValue(record.usage, candidate.usage) &&
    sameJsonValue(record.timings, candidate.timings)
  );
}

/** Igualdad estructural de JSON (objetos/arrays/escalars): los DTOs del
 *  almacén viajan por JSON, así que la diferencia de orden de claves no es una
 *  diferencia de dato. `null` y ausente se distinguen porque el mapeo del
 *  almacén siempre publica las claves declaradas. */
function sameJsonValue(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
    return a.every((item, index) => sameJsonValue(item, b[index]));
  }
  if (isRecord(a) && isRecord(b)) {
    const keysA = Object.keys(a).filter((key) => a[key] !== undefined);
    const keysB = Object.keys(b).filter((key) => b[key] !== undefined);
    if (keysA.length !== keysB.length) return false;
    return keysA.every((key) => Object.prototype.hasOwnProperty.call(b, key) && sameJsonValue(a[key], b[key]));
  }
  return false;
}

/** Estado vivo de la conversación por su id, leído del snapshot (nunca del
 *  objeto mutable): `null` si la historia viva no la tiene. */
function findLiveConversation(
  controller: ReconciliationControllerTarget,
  conversationId: string,
): { persisted: boolean } | null {
  for (const conversation of controller.getSnapshot().conversations) {
    if (conversation.id === conversationId) {
      return { persisted: conversation.persisted === true };
    }
  }
  return null;
}

/** Fase de un mensaje en la memoria viva: `null` si la conversación o el
 *  mensaje no están (el reconciliador no escribe en la memoria: solo informa). */
function liveMessagePhase(
  controller: ReconciliationControllerTarget,
  conversationId: string,
  messageId: string,
): TurnPhase | null | undefined {
  for (const conversation of controller.getSnapshot().conversations) {
    if (conversation.id !== conversationId) continue;
    for (const message of conversation.messages) {
      if (message.id !== messageId) continue;
      // El usuario no tiene `phase`: una fila de usuario está siempre cerrada.
      return message.role === "assistant" ? message.phase ?? null : "completed";
    }
    return undefined;
  }
  return undefined;
}

/* ─────────────── Reconciliador ─────────────── */

interface Progress {
  candidateIds: readonly string[];
  confirmedIds: string[];
  declaredIds: string[];
}

/**
 * Reconciliación a demanda del histórico interrumpido de UNA conversación.
 *
 * Ciclo (todo él con el almacén como única fuente de verdad):
 * 1. guarda de ciclo de vida y de exclusividad LOCAL;
 * 2. reserva del turno (single-flight del controlador: ni un `sendMessage`
 *    ni un borrado pueden colarse mientras la reconciliación está en vuelo);
 * 3. RELECTURA del registro completo, mapeo puro y ADMISIÓN obligatoria;
 * 4. cierre declarado de cada candidato con `finishMessage`;
 * 5. releída del almacén para CONFIRMAR el estado, o declararlo no confirmado;
 * 6. relectura por el hidratador (la readopción es suya, no de aquí).
 */
export class ConversationReconciler {
  private readonly port: ConversationStoragePort;
  private readonly controller: ReconciliationControllerTarget;
  private readonly reload?: (conversationId: string) => Promise<void>;
  private readonly hydrationPending?: (conversationId: string) => boolean;
  private readonly listeners = new Set<() => void>();
  private readonly inFlight = new Map<string, Promise<ConversationReconciliationResult>>();
  private readonly progress = new Map<string, Progress>();
  private disposed = false;

  constructor(options: ConversationReconcilerOptions) {
    this.port = options.port;
    this.controller = options.controller;
    this.reload = options.reload;
    this.hydrationPending = options.hydrationPending;
  }

  /** Observable mínimo para la capa de interfaz (T5). */
  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /** Estado de una reconciliación en curso; `null` si no hay ninguna. */
  getProgress = (conversationId: string): ReconciliationProgressSnapshot | null => {
    const current = this.progress.get(conversationId);
    if (current === undefined) return null;
    return {
      conversationId,
      running: true,
      candidateIds: current.candidateIds,
      confirmedIds: [...current.confirmedIds],
      declaredIds: [...current.declaredIds],
    };
  };

  /** ¿Hay una reconciliación de esta conversación en vuelo? */
  isReconciling = (conversationId: string): boolean => this.inFlight.has(conversationId);

  /** Liberación: ni nuevas operaciones ni escrituras, ni publicación de resultados. */
  dispose = (): void => {
    this.disposed = true;
    this.progress.clear();
    this.listeners.clear();
  };

  /**
   * Reconcilia una conversación. Single-flight: dos llamadas consecutivas
   * devuelven la MISMA promesa (ningún cierre se duplica en el almacén).
   * Nunca rechaza: el desenlace es siempre tipado.
   */
  reconcile = (conversationId: string): Promise<ConversationReconciliationResult> => {
    const running = this.inFlight.get(conversationId);
    if (running !== undefined) return running;
    if (this.disposed) {
      return Promise.resolve(
        this.result(conversationId, "disposed", [], 0, {
          error: failure("disposed", "El reconciliador está liberado."),
        }),
      );
    }
    const promise = this.run(conversationId);
    this.inFlight.set(conversationId, promise);
    // La limpieza es en microtarea propia: `finally` sobre la promesa compartida.
    promise.then(
      () => this.forget(conversationId, promise),
      () => this.forget(conversationId, promise),
    );
    return promise;
  };

  private forget(conversationId: string, promise: Promise<ConversationReconciliationResult>): void {
    if (this.inFlight.get(conversationId) === promise) this.inFlight.delete(conversationId);
  }

  private async run(conversationId: string): Promise<ConversationReconciliationResult> {
    /* Guardas previas a la reserva: todo lo que se pueda saber sin esperar. */
    const early = this.precheck(conversationId);
    if (early !== null) return this.result(conversationId, early.outcome, [], 0, early.extra);

    // Exclusividad LOCAL. Es una guarda contra la actividad de ESTA instancia
    // (turno vivo, otro reconciliador); NO prueba que no haya otro escritor en
    // otro proceso: eso no existe en T0 (limitación declarada).
    let reserved = false;
    try {
      this.controller.beginTurn(conversationId);
      reserved = true;
    } catch (rejection) {
      const message = rejection instanceof Error ? rejection.message : "No se puede reservar la conversación.";
      const code = isControllerError(rejection, "disposed") ? "disposed" : "turnActive";
      return this.result(conversationId, code === "disposed" ? "disposed" : "turnActive", [], 0, {
        error: failure(code, message),
      });
    }
    try {
      return await this.reconcileReserved(conversationId);
    } finally {
      // La escritura ya iniciada no se cancela: si el puerto devolvió algo, se
      // informó de ello. Lo que se libera es la exclusividad local.
      if (reserved) this.controller.endTurn(conversationId);
    }
  }

  private precheck(
    conversationId: string,
  ): { outcome: ReconciliationOutcome; extra?: Partial<ConversationReconciliationResult> } | null {
    if (this.disposed) {
      return {
        outcome: "disposed",
        extra: { error: failure("disposed", "El reconciliador está liberado.") },
      };
    }
    if (this.controller.isConversationDeletePending(conversationId)) {
      return {
        outcome: "conversationGone",
        extra: {
          error: failure(
            "deletePending",
            "El borrado de esta conversación espera confirmación del almacén: no se escribe sobre ella.",
          ),
        },
      };
    }
    if (this.controller.hasActiveTurnFor(conversationId)) {
      return {
        outcome: "turnActive",
        extra: {
          error: failure(
            "turnActive",
            "Hay un turno en curso en esta conversación: su estado lo conoce el motor, no la reconciliación.",
          ),
        },
      };
    }
    const live = findLiveConversation(this.controller, conversationId);
    if (live !== null) {
      // La historia VIVA de esta instancia tiene una conversación con ese id
      // (persistida o no, recién creada o ya admitida del almacén). Su estado
      // lo conoce la memoria: reconciliarla sería escribir histórico sobre
      // presente, con el riesgo de afirmar un cierre de recuperación sobre
      // mensajes cuyo desenlace real vive en la memoria (2.1E.3B.6.4B.6.4B.6.4
      // -C.1, A). La reconciliación solo trabaja sobre el histórico que aún no
      // está en la historia viva; lo propio de esta instancia —con o sin fila
      // en el almacén— no se toca jamás.
      return {
        outcome: "notReconcilable",
        extra: {
          error: failure(
            "liveConversation",
            "La conversación está en la historia viva de esta instancia: su estado lo conoce la " +
              "memoria, no el almacén. La reconciliación solo cierra histórico no leído.",
          ),
        },
      };
    }
    if (this.controller.isIdentityLocallyIssued(conversationId)) {
      // El id es propio de esta instancia (emitido por ella, aunque la
      // conversación ya se haya borrado) pero NO está en la memoria: la fila
      // homónima del almacén es la sobra de un borrado o de un registro
      // ajeno que reutilizó el id. No es histórico ajeno reconciliable.
      return {
        outcome: "notReconcilable",
        extra: {
          error: failure(
            "identityConflict",
            "El identificador fue emitido por esta instancia: la fila del almacén con ese id " +
              "es la sobra de un borrado propio o un registro ajeno que reutilizó el id, y no se toca.",
          ),
        },
      };
    }
    return null;
  }

  private async reconcileReserved(
    conversationId: string,
  ): Promise<ConversationReconciliationResult> {
    const expectedEpoch = this.controller.conversationEpoch(conversationId);

    /* ── 1. RELECTURA obligatoria antes de escribir ── */
    let record: ConversationWithMessagesDto | null;
    try {
      record = await this.port.getConversation(conversationId);
    } catch (rejection) {
      const error = fromStorageError(asStorageError(rejection), "storageUnavailable");
      return this.result(conversationId, "declaredFailure", [], 0, { error });
    }
    if (record === null) {
      return this.result(conversationId, "conversationDeleted", [], 0, {
        error: failure(
          "conversationNotFound",
          "El almacén ya no tiene esta conversación: no hay registro que reconciliar.",
        ),
      });
    }
    // Identidad/propiedad/admisión del registro (decisión 40): se aplica la
    // MISMA puerta que la hidratación, y se declara el rechazo tal cual.
    const verified = verifyStoredRecord(record, conversationId);
    if (verified.error !== null) {
      return this.result(conversationId, "rejected", [], 0, { error: verified.error });
    }
    const mapped = verified.mapped;
    if (mapped.id !== conversationId || mapped.anomalies.some((a) => a.code === "messageFromOtherConversation")) {
      // Redundante con la admisión, pero el coste es cero y la garantía queda
      // explícita en el camino de escritura.
      return this.result(conversationId, "notReconcilable", [], 0, {
        error: failure("identityConflict", "Un mensaje del registro no pertenece a esta conversación."),
      });
    }
    // Identidad/propiedad contra las reservas del controlador (2.1E.3B.6.4
    // B.6.4B.6.4-C.1, B): TODOS los mensajes del registro, no solo los
    // candidatos. Una fila cuyo id es propio de esta instancia, o está
    // reservado por OTRA conversación, no es histórico de esta: un solo
    // conflicto invalida el registro entero y produce CERO escrituras. La
    // infraestructura de identidades es la del controlador (`identityOwnerOf`
    // / `isIdentityLocallyIssued`); aquí no se duplica ningún registro.
    for (const message of record.messages) {
      const blocker = this.identityBlocker(conversationId, message.id);
      if (blocker !== null) {
        return this.result(conversationId, "notReconcilable", [], 0, { error: blocker });
      }
    }
    const candidateIds = mapped.needsReconciliation;
    if (candidateIds.length === 0) {
      // Todos terminales: NADA que escribir. Pero la reconciliación limpia es
      // también la vía por la que una hidratación pendiente (relectura que
      // falló, o fila ya cerrada por otra reconciliación) puede completarse:
      // se reintenta la relectura del hidratador sin tocar el almacén. Lo
      // contrario dejaría la memoria condenada a un veredicto viejo mientras
      // el almacén está cerrado y correcto (2.1E.3B.6.4B.6.4B.6.4-C.1, F).
      return await this.finishClean(conversationId, expectedEpoch);
    }
    const rows = candidateRows(record, candidateIds);
    if (rows.length !== candidateIds.length) {
      return this.result(conversationId, "notReconcilable", [], candidateIds.length, {
        error: failure(
          "recordInvalid",
          "Un candidato de reconciliación no tiene fila en el registro releído: no se escribe a ciegas.",
        ),
      });
    }
    // Ciclo de vida tras el await (el id pudo cambiar mientras se leía).
    const lifecycle = this.lifecycleBreak(conversationId, expectedEpoch);
    if (lifecycle !== null) {
      return this.result(conversationId, lifecycle, [], candidateIds.length, {
        error: this.lifecycleError(lifecycle),
      });
    }

    this.beginProgress(conversationId, candidateIds);

    /* ── 2. Cierre declarado de cada candidato ── */
    const results: ReconciliationCandidateResult[] = [];
    for (const row of rows) {
      if (this.disposed) {
        // Tras la liberación NO se inicia ninguna escritura nueva. Lo que ya
        // estaba en vuelo quedó informado en su momento.
        results.push({
          messageId: row.id,
          outcome: "skippedLifecycle",
          error: failure("disposed", "El reconciliador se liberó antes de afirmar este cierre."),
        });
        continue;
      }
      const breakCode = this.lifecycleBreak(conversationId, expectedEpoch);
      if (breakCode !== null) {
        results.push({
          messageId: row.id,
          outcome: "skippedLifecycle",
          error: this.lifecycleError(breakCode),
        });
        continue;
      }
      // El candidato sale de la MISMA lectura verificada, así que su estado es
      // no terminal por construcción. Aun así, si el registro cambiara bajo
      // estos pies (otro escritor confirmable), `finishMessage` responde.
      results.push(await this.finishOne(conversationId, row, expectedEpoch));
    }

    /* ── 3. Verificación: releer y confirmar contra el almacén ── */
    const candidatesById = new Map(rows.map((row) => [row.id, row]));
    return await this.verifyAndFinish(conversationId, results, rows.length, expectedEpoch, candidatesById);
  }

  /** ¿La identidad de este mensaje bloquea la reconciliación? Cero escrituras
   *  si responde: el mensaje es propio de esta instancia (emitido por ella,
   *  aunque la conversación se hubiera borrado, o marcado por un conflicto
   *  declarado) o está reservado por OTRA conversación. La reserva de la MISMA
   *  conversación objetivo —puesta por el hidratador al retener la fila— no
   *  bloquea: es exactamente la fila que T4 viene a cerrar. */
  private identityBlocker(conversationId: string, messageId: string): ReconciliationError | null {
    if (this.controller.isIdentityLocallyIssued(messageId)) {
      return failure(
        "identityConflict",
        `El mensaje ${messageId} es propio de esta instancia: su desenlace lo conoce ` +
          "la memoria (o sus restos no son históricos). El almacén no se toca.",
      );
    }
    const owner = this.controller.identityOwnerOf(messageId);
    if (owner !== null && owner !== conversationId) {
      return failure(
        "identityConflict",
        `El mensaje ${messageId} está reservado por la conversación ${owner} de esta ` +
          "instancia: la fila que lo contiene no es histórico de esta conversación.",
      );
    }
    return null;
  }

  /** Afirmación del cierre de UN mensaje, con su veredicto honesto. */
  private async finishOne(
    conversationId: string,
    row: MessageRecordDto,
    expectedEpoch: number,
  ): Promise<ReconciliationCandidateResult> {
    const finish = recoveredFinish(row);
    try {
      const stored = await this.port.finishMessage(row.id, finish);
      if (!isRecord(stored)) {
        this.declare(conversationId, row.id);
        return {
          messageId: row.id,
          outcome: "notConfirmed",
          error: failure("verificationFailed", "El almacén devolvió un registro ilegible al cerrar el mensaje."),
        };
      }
      // La respuesta DIRECTA del almacén se compara contra el registro
      // COMPLETO esperado (C.1, C): tres campos que coincidan no prueban que
      // el cierre sea el nuestro.
      if (matchesRecoveredFinish(row, finish, stored)) {
        this.confirm(conversationId, row.id);
        return { messageId: row.id, outcome: "confirmed", storedStatus: stored.status, storedErrorCode: stored.error?.code };
      }
      if (statusIsTerminal(stored.status)) {
        // El almacén tiene UNA TERMINAL DISTINTA (o una terminal que repite
        // el código pero no el registro: contenido, métricas o metadatos
        // ajenos). No se sobrescribe ni se reafirma: otro escritor cerró el
        // mensaje (posible solo entre instancias). Se declara sin afirmar
        // cuál es la verdad local.
        this.declare(conversationId, row.id);
        return {
          messageId: row.id,
          outcome: "notConfirmed",
          storedStatus: stored.status,
          storedErrorCode: stored.error?.code,
          error: failure(
            "terminalConflict",
            "El almacén ya contenía un cierre terminal distinto: no se reescribe ni se afirma propio.",
          ),
        };
      }
      this.declare(conversationId, row.id);
      return {
        messageId: row.id,
        outcome: "notConfirmed",
        storedStatus: stored.status,
        error: failure("verificationFailed", "El almacén devolvió el mensaje sin estado terminal tras afirmar el cierre."),
      };
    } catch (rejection) {
      const error = asStorageError(rejection);
      // Ambiguo: se consulta el estado almacenado ANTES de declarar el fallo,
      // porque el rechazo puede venir de un cierre ya afirmado (idempotencia).
      const after = await this.readMessage(conversationId, row.id, expectedEpoch);
      if (after !== null && matchesRecoveredFinish(row, finish, after)) {
        this.confirm(conversationId, row.id);
        return {
          messageId: row.id,
          outcome: "confirmedIdentical",
          storedStatus: after.status,
          storedErrorCode: after.error?.code,
        };
      }
      if (after !== null && statusIsTerminal(after.status)) {
        this.declare(conversationId, row.id);
        return {
          messageId: row.id,
          outcome: "notConfirmed",
          storedStatus: after.status,
          storedErrorCode: after.error?.code,
          error: failure(
            "terminalConflict",
            `El cierre fue rechazado (${error.code}) y el almacén tiene una terminal distinta: se respeta.`,
          ),
        };
      }
      this.declare(conversationId, row.id);
      // El rechazo del puerto conserva su código original. Que la consulta de
      // estado no pueda responder (fila ausente, lectura fallida o ciclo de
      // vida roto) NO se convierte en una confirmación ni en una desmentida:
      // se declara el estado desconocido tal cual (C.1, C/E).
      const storageFailure = fromStorageError(error, "writeFailed");
      return {
        messageId: row.id,
        outcome: "writeRejected",
        storedStatus: after?.status,
        error:
          after === null
            ? {
                code: storageFailure.code,
                message:
                  storageFailure.message +
                  " El estado almacenado no pudo consultarse tras el rechazo: se declara sin afirmar.",
              }
            : storageFailure,
      };
    }
  }

  /** Lectura de UNA fila desde el registro completo. Devuelve la fila solo
   *  cuando puede leerla y la conversación sigue viva en el mismo ciclo de
   *  vida (`null` en cualquier otro caso: ausencia, fallo de lectura, borrado
   *  pendiente, liberación o ciclo de vida distinto). Ningún veredicto de
   *  confirmación se construye sobre `null`. */
  private async readMessage(
    conversationId: string,
    messageId: string,
    expectedEpoch: number,
  ): Promise<MessageRecordDto | null> {
    if (this.lifecycleBreak(conversationId, expectedEpoch) !== null) return null;
    try {
      const record = await this.port.getConversation(conversationId);
      // El resultado solo sirve si la conversación no cambió de vida mientras
      // se leía: lo leído podría ser de otra conversación o posterior a un
      // borrado declarado.
      if (this.lifecycleBreak(conversationId, expectedEpoch) !== null) return null;
      if (record === null) return null;
      return record.messages.find((message) => message.id === messageId) ?? null;
    } catch {
      return null;
    }
  }

  /** Relee el almacén UNA vez y convierte cada intento en un veredicto
   *  confirmado o declarado. Ningún cierre se afirma sin lectura que lo
   *  respalde; ningún fallo se esconde detrás de un estado optimista. */
  private async verifyAndFinish(
    conversationId: string,
    results: ReconciliationCandidateResult[],
    candidateCount: number,
    expectedEpoch: number,
    candidatesById: ReadonlyMap<string, MessageRecordDto>,
  ): Promise<ConversationReconciliationResult> {
    const candidateIds = results.map((result) => result.messageId);
    const breakCode = this.lifecycleBreak(conversationId, expectedEpoch);
    let record: ConversationWithMessagesDto | null | undefined;
    let verificationError: ReconciliationError | undefined;
    if (breakCode === null && !this.disposed) {
      try {
        record = await this.port.getConversation(conversationId);
      } catch (rejection) {
        verificationError = fromStorageError(asStorageError(rejection), "verificationReadFailed");
      }
    } else if (breakCode !== null) {
      verificationError = this.lifecycleError(breakCode);
    } else {
      verificationError = failure("disposed", "El reconciliador se liberó antes de verificar el almacén.");
    }

    const verified: ReconciliationCandidateResult[] = results.map((result) => {
      if (result.outcome === "skippedLifecycle") return result;
      if (record === undefined || record === null || verificationError !== undefined) {
        // Estado del almacén DESCONOCIDO para el agregado: lo único que se
        // mantiene como confirmado es lo que el propio almacén devolvió ya
        // cerrado (su lectura transaccional tras la escritura); lo demás se
        // declara, jamás se afirma.
        if (outcomeIsConfirmed(result.outcome)) return result;
        return {
          ...result,
          outcome: "notConfirmed" as const,
          error: verificationError ?? result.error,
        };
      }
      const row = record.messages.find((message) => message.id === result.messageId);
      if (row === undefined) {
        // Distinción honesta en el releído final: una COSA es que el propio
        // puerto haya afirmado el cierre y otra que la fila siga ahí. Que la
        // fila haya desaparecido NO confirma ni invalida la escritura: declara
        // ausencia, y nunca se afirma un cierre sobre una lectura que no lo
        // contiene (2.1E.3B.6.4B.6.4B.6.4-C.1, C).
        const wasConfirmed = outcomeIsConfirmed(result.outcome);
        return {
          ...result,
          outcome: "notConfirmed" as const,
          storedStatus: undefined,
          storedErrorCode: undefined,
          error: failure(
            "recordAbsent",
            wasConfirmed
              ? "El almacén confirmó el cierre al escribirlo, pero la fila ya no existe al releerla: " +
                "alguien la borró después. No se afirma ni se desdice la escritura."
              : "Tras afirmar el cierre, la fila del mensaje no existe en el registro releído: " +
                "no hay lectura que confirme el cierre.",
          ),
        };
      }
      const candidate = candidatesById.get(result.messageId);
      if (candidate !== undefined && matchesRecoveredFinish(candidate, recoveredFinish(candidate), row)) {
        return {
          ...result,
          // Se conserva la distinción: `confirmedIdentical` informa de que el
          // cierre llegó al almacén pese a una respuesta perdida del puerto.
          outcome: result.outcome === "confirmedIdentical" ? ("confirmedIdentical" as const) : ("confirmed" as const),
          storedStatus: row.status,
          storedErrorCode: row.error?.code,
          error: undefined,
        };
      }
      if (statusIsTerminal(row.status)) {
        return {
          ...result,
          outcome: "notConfirmed" as const,
          storedStatus: row.status,
          storedErrorCode: row.error?.code,
          error: failure(
            "terminalConflict",
            "El almacén contiene un cierre terminal distinto del afirmado: no se reescribe.",
          ),
        };
      }
      // El almacén confirma que el mensaje sigue abierto. Si el intento ya tenía
      // un veredicto del propio almacén, ese es el dato: su código original no
      // se aplana en un genérico.
      if (result.outcome === "writeRejected") return result;
      return {
        ...result,
        outcome: "notConfirmed" as const,
        storedStatus: row.status,
        error:
          result.error ??
          failure("verificationFailed", "El mensaje sigue sin estado terminal en el almacén tras afirmar su cierre."),
      };
    });

    const attempted = verified.filter((result) => result.outcome !== "skippedLifecycle").length;
    const confirmed = verified.filter((result) => outcomeIsConfirmed(result.outcome)).length;
    const declared = attempted - confirmed;
    const outcome = this.aggregate(breakCode, attempted, confirmed, verificationError);

    /* ── 4. Relectura por el hidratador: la readopción NO es de este módulo ── */
    // Con el ciclo de vida roto (`stale`) NO se pide relectura: la vida local
    // del id cambió (se adoptó, se borró o se recreó) y lo que la memoria diga
    // ya no depende de esta pasada. Releer sería escribir sobre un ciclo que
    // esta reconciliación ya declaró obsoleto (2.1E.3B.6.4B.6.4B.6.4-C.1, E).
    const memory =
      breakCode === "stale"
        ? { memoryState: "unknown" as const }
        : await this.reloadMemory(conversationId, candidateIds);

    const firstFailure = verified.find(
      (result) => !outcomeIsConfirmed(result.outcome) && result.error !== undefined,
    );
    // El error del agregado es el motivo del desenlace, en este orden: lo que
    // rompió el ciclo de vida manda sobre lo que ocurrió dentro de él.
    const outcomeError: ReconciliationError | undefined =
      breakCode !== null
        ? this.lifecycleError(breakCode)
        : outcome === "declaredFailure" || outcome === "verificationFailed"
          ? firstFailure?.error ?? verificationError
          : undefined;
    return this.result(conversationId, outcome, verified, candidateCount, {
      confirmed,
      declared,
      memoryState: memory.memoryState,
      error: outcomeError,
      verificationError,
      reloadError: memory.reloadError,
    });
  }

  /** Relectura del hidratador tras el cierre del almacén, y estado declarado de
   *  la memoria viva. La readopción la hace el hidratador (T2): este módulo
   *  llama, espera el veredicto y describe lo que ocurrió — un `await` que
   *  devuelve NO significa que la memoria haya admitido nada: si el hidratador
   *  retiene la fila, la memoria sigue pendiente y así se declara (
   *  2.1E.3B.6.4B.6.4B.6.4-C.1, F). El fallo de la relectura se propaga como
   *  `reloadError`; jamás se convierte en un optimismo en `memoryState`. */
  private async reloadMemory(
    conversationId: string,
    candidateIds: readonly string[],
  ): Promise<{ memoryState: ReconciliationMemoryState; reloadError?: ReconciliationError }> {
    if (this.disposed) return { memoryState: "unknown" };
    if (this.controller.isConversationDeletePending(conversationId)) return { memoryState: "absent" };
    let reloadError: ReconciliationError | undefined;
    if (this.reload !== undefined) {
      try {
        await this.reload(conversationId);
      } catch (rejection) {
        reloadError = failure(
          "reloadFailed",
          rejection instanceof Error
            ? rejection.message
            : "La relectura del hidratador falló: el almacén queda cerrado, la memoria pendiente.",
        );
      }
    }
    // Tras el await: el borrado pudo quedar pendiente mientras se releía.
    if (this.disposed) return { memoryState: "unknown", reloadError };
    if (this.controller.isConversationDeletePending(conversationId)) return { memoryState: "absent", reloadError };
    return { memoryState: this.memoryStateFor(conversationId, candidateIds), reloadError };
  }

  /** Reconciliación sin candidatos: el almacén ya está cerrado. No se escribe
   *  nada; lo que sí se hace es reintentar la hidratación pendiente, porque una
   *  reconciliación anterior pudo cerrar el almacén y fallar solo en su
   *  relectura (2.1E.3B.6.4B.6.4B.6.4-C.1, F). */
  private async finishClean(
    conversationId: string,
    expectedEpoch: number,
  ): Promise<ConversationReconciliationResult> {
    const breakCode = this.lifecycleBreak(conversationId, expectedEpoch);
    if (breakCode !== null) {
      return this.result(conversationId, breakCode, [], 0, { error: this.lifecycleError(breakCode) });
    }
    if (this.hydrationPending?.(conversationId) !== true) {
      // Nadie dejó hidratación pendiente: no hay nada que completar y NO se lee
      // el almacén otra vez ni se trae histórico a la memoria por las dudas.
      return this.result(conversationId, "clean", [], 0, { memoryState: this.liveMemoryState(conversationId) });
    }
    const memory = await this.reloadMemory(conversationId, []);
    return this.result(conversationId, "clean", [], 0, {
      memoryState: memory.memoryState,
      reloadError: memory.reloadError,
    });
  }

  /** Estado de la memoria viva SIN haber releído: el reconciliador no escribe
   *  en la memoria, así que solo puede informar si la conversación está o no
   *  en ella. `unknown` si el reconciliador ya se liberó. */
  private liveMemoryState(conversationId: string): ReconciliationMemoryState {
    if (this.disposed) return "unknown";
    return findLiveConversation(this.controller, conversationId) !== null ? "updated" : "absent";
  }

  /**
   * Desenlace agregado. No hay heurísticas: lo único que cambia el resultado es
   * el ciclo de vida, la liberación, y si las lecturas confirmaron o no.
   */
  private aggregate(
    breakCode: ReconciliationOutcome | null,
    attempted: number,
    confirmed: number,
    verificationError: ReconciliationError | undefined,
  ): ReconciliationOutcome {
    if (breakCode !== null) return breakCode;
    if (this.disposed) return "disposed";
    if (attempted === 0) return "stale";
    if (verificationError !== undefined) return "verificationFailed";
    if (confirmed === attempted) return "reconciled";
    if (confirmed > 0) return "reconciledPartial";
    return "declaredFailure";
  }

  private memoryStateFor(conversationId: string, candidateIds: readonly string[]): ReconciliationMemoryState {
    if (candidateIds.length === 0) {
      // Sin candidatos no hay fila cuya fase contrastar: lo único que puede
      // decirse es si la conversación vive ahora en la memoria (el reconciliador
      // no escribe en ella, así que no puede afirmar más que eso).
      return this.liveMemoryState(conversationId);
    }
    const phases = candidateIds.map((id) => liveMessagePhase(this.controller, conversationId, id));
    const known = phases.filter((phase) => phase !== undefined) as (TurnPhase | null)[];
    if (known.length === 0) return "absent";
    if (known.length !== phases.length) return "unknown";
    return known.every((phase) => isHydratedPhaseTerminal(phase)) ? "updated" : "stale";
  }

  /** Ruptura de ciclo de vida detectada tras un `await`. */
  private lifecycleBreak(
    conversationId: string,
    expectedEpoch: number,
  ): ReconciliationOutcome | null {
    if (this.disposed) return "disposed";
    if (this.controller.isConversationDeletePending(conversationId)) return "conversationGone";
    if (this.controller.conversationEpoch(conversationId) !== expectedEpoch) return "stale";
    return null;
  }

  private lifecycleError(outcome: ReconciliationOutcome): ReconciliationError {
    if (outcome === "conversationGone") {
      return failure(
        "deletePending",
        "El borrado de la conversación quedó pendiente durante la reconciliación: no se escribe más.",
      );
    }
    if (outcome === "stale") {
      return failure(
        "staleEpoch",
        "La vida local de esta conversación cambió durante la reconciliación: el resto de candidatos no se toca.",
      );
    }
    return failure("disposed", "El reconciliador está liberado.");
  }

  private beginProgress(conversationId: string, candidateIds: readonly string[]): void {
    this.progress.set(conversationId, { candidateIds, confirmedIds: [], declaredIds: [] });
    this.notify();
  }

  private confirm(conversationId: string, messageId: string): void {
    this.progress.get(conversationId)?.confirmedIds.push(messageId);
    this.notify();
  }

  private declare(conversationId: string, messageId: string): void {
    this.progress.get(conversationId)?.declaredIds.push(messageId);
    this.notify();
  }

  private notify(): void {
    for (const listener of [...this.listeners]) listener();
  }

  private result(
    conversationId: string,
    outcome: ReconciliationOutcome,
    results: readonly ReconciliationCandidateResult[],
    candidates: number,
    extra: Partial<ConversationReconciliationResult> = {},
  ): ConversationReconciliationResult {
    const confirmed = extra.confirmed ?? results.filter((result) => outcomeIsConfirmed(result.outcome)).length;
    const declared =
      extra.declared ??
      results.filter(
        (result) =>
          result.outcome === "skippedLifecycle" ||
          result.outcome === "notConfirmed" ||
          result.outcome === "writeRejected",
      ).length;
    this.progress.delete(conversationId);
    this.notify();
    return {
      conversationId,
      outcome,
      candidates,
      confirmed,
      declared,
      memoryState: extra.memoryState ?? "unknown",
      results,
      error: extra.error,
      verificationError: extra.verificationError,
      reloadError: extra.reloadError,
    };
  }
}
