/**
 * Hidratación asíncrona de conversaciones persistidas (Fase 2.1E.3B.6.4-B, T3).
 *
 * Capa de recuperación sobre el puerto `ConversationStoragePort` (decisión 37)
 * y el mapeo/admisión puros (decisiones 39 y 40). El `ConversationHydrator` es
 * el único lector: el listado se lee con `listConversations()` (metadatos, sin
 * tocar mensajes) y las entradas se cargan con `getConversation(id)` SOLO bajo
 * demanda. Jamás carga todos los mensajes de todas las conversaciones, jamás
 * escribe en el almacén durante la hidratación, y jamás toca el motor.
 *
 * Separación de estados (cada uno en su casa):
 * - Listado persistido + metadatos: los `ConversationSummaryDto` del propio
 *   hidratador, en el ORDEN declarado por el almacén. Un resumen listado NO es
 *   una conversación: mientras no se lea, su estado es `notHydrated` (filas que
 *   el almacén dice que existen pero cuyo contenido no se ha leído: no es una
 *   conversación ficticia ni utilizable). Una conversación realmente vacía es
 *   `empty` (confirmado por lectura) y una invalidada por borrado local vuelve
 *   a `idle`. Nunca se confunden.
 * - Mensajes de conversaciones hidratadas: la historia viva del
 *   `ConversationController`, que solo admite datos por
 *   `adoptHydratedConversation` (puerta de identidad, epoch de vida y rechazo
 *   de fases no terminales).
 * - Estado de recuperación: los snapshots observables de ESTE módulo
 *   (`subscribe`/`getSnapshot`, contrato `useSyncExternalStore`).
 * - Estado transitorio de inferencia: el controlador (no se toca ni se
 *   reactiva; una conversación recién hidratada nunca tiene turno en vuelo).
 *
 * Concurrencia:
 * - Una sola lectura por conversación o por listado (`single-flight`); las
 *   solicitudes redundantes consolidan en la promesa vigente. El registro en
 *   vuelo se hace ANTES de publicar el estado `loading`: un consumidor que,
 *   desde un suscriptor, reaccione al `loading` volviendo a pedir lo mismo
 *   consolida en la lectura ya iniciada y no dispara una segunda consulta.
 * - La activación depende de la INTENCIÓN VIGENTE, no del flag capturado al
 *   iniciar la primera consulta: si una lectura ya estaba en vuelo y después se
 *   pide con `activate`, esa misma lectura seleccionará al resolver. Solo la
 *   última intención puede seleccionar; una respuesta tardía de A no selecciona
 *   ni resucita una borrada (epoch del controlador) ni interviene sobre la
 *   conversación que el usuario eligió mientras tanto.
 * - El epoch de vida del id se comprueba en TODOS los desenlaces de la
 *   respuesta (registro ausente, rechazado, retenido, admitido, error y
 *   persistencia no disponible): una lectura obsoleta no publica NADA. Y
 *   mientras hay un borrado pendiente de confirmación del almacén, la
 *   conversación no puede leerse ni restaurarse.
 * - Ninguna publicación ni admisión tras `dispose()`.
 *
 * Frontera con T4: un asistente con estado no terminal (turno interrumpido)
 * se ADMITE si el registro es íntegro, pero queda RETENIDO en este módulo
 * (`needsReconciliation`): no entra a la historia operativa —presentarlo sería
 * fingir un turno vivo o inventar un estado terminal— y la conversación queda
 * bloqueada para nuevos turnos hasta la resolución segura de 2.1E.3B.6.4. Lo
 * que se conserva aquí es el VEREDICTO y las IDENTIDADES (ids de los
 * asistentes no terminales y conteo de la fila), no el contenido de los
 * mensajes: el contenido íntegro vuelve a leerse con `reloadConversation`
 * cuando T4 lo necesite (la identidad ya está reservada, la fila no se
 * reemite). Nada aquí llama a `finishMessage`, repara, borra fila ni inventa
 * desenlaces.
 */

import { ConversationControllerError } from "./inferenceController";
import type {
  ConversationSnapshot,
  HistoryVerdict,
  HydrationAdoptionOutcome,
} from "./inferenceController";
import {
  admitHydratedConversation,
  mapStoredConversation,
  type AdmissionDefect,
  type HydratedConversationDto,
} from "./storageMapping";
import {
  asStorageError,
  type ConversationStoragePort,
  type ConversationSummaryDto,
  type ConversationWithMessagesDto,
  type StorageCommandErrorDto,
} from "./storage";

/* ─────────────── Estado observable del listado ─────────────── */

/**
 * Estados del listado: no iniciado, cargando, disponible, error declarado y
 * persistencia no disponible. Un listado leído vacío es `ready` con `entries`
 * vacío (historial vacío CONFIRMADO por lectura); cualquier fallo conserva el
 * último listado leído y NO lo convierte en vacío.
 */
export type HydrationListStatus = "idle" | "loading" | "ready" | "error" | "unavailable";

export interface HydrationListSnapshot {
  status: HydrationListStatus;
  /** Resumenes en el orden declarado por el almacén (`updatedAtMs` desc,
   *  `id` asc). Aquí no se reordena ni se filtra: el orden es del almacén. */
  entries: readonly ConversationSummaryDto[];
  /** Último fallo declarado (se conserva hasta un intento exitoso; describe
   *  el último intento, no el estado vivo de la lista). */
  error: StorageCommandErrorDto | null;
}

/* ─────────────── Estado observable por conversación ─────────────── */

/**
 * Estados de recuperación de UNA conversación persistida:
 * - `notHydrated`: el listado del almacén declara que la fila existe, pero
 *   SU CONTENIDO nunca se ha leído. No es una conversación ficticia ni
 *   utilizable: hay que leerla. Se distingue de la ausencia del mapa (un id
 *   que este módulo jamás vio) y de `empty` (leída y vacía de verdad).
 * - `idle`: no hidratada (nunca leída sin haber aparecido en el listado, o
 *   invalidada tras un borrado local). NO es una conversación vacía.
 * - `loading`: lectura en curso (única).
 * - `ready`: admitida y en la historia viva, con mensajes.
 * - `empty`: admitida y en la historia viva; cero mensajes CONFIRMADOS por
 *   lectura (el contraste directo con `idle`).
 * - `missing`: el almacén respondió `null`: no hay registro.
 * - `rejected`: admisión rechazada (`admitHydratedConversation`): los defectos
 *   se declaran y las filas no entran a la historia ni al motor.
 * - `needsReconciliation`: admitida pero RETENIDA (T4): tiene asistentes no
 *   terminales. Se conservan el veredicto y las identidades (ids candidatos y
 *   conteo de la fila), no el contenido de los mensajes, que se releerá cuando
 *   T4 lo necesite. Bloqueada para nuevos turnos: no utilizable.
 * - `error`: lectura falló; recuperable con un nuevo intento explícito.
 * - `unavailable`: persistencia no disponible para esta conversación
 *   (sin puerto, o rechazo `storageUnavailable`/`incompatibleSchema`/
 *   `storageOccupied`/`storageLockUnavailable`: el almacén dijo que esta
 *   instancia no va a abrir la base).
 */
export type HydrationStatus =
  | "notHydrated"
  | "idle"
  | "loading"
  | "ready"
  | "empty"
  | "missing"
  | "rejected"
  | "needsReconciliation"
  | "error"
  | "unavailable";

/**
 * Estados que declaran «esta capa YA pidió leer y no dejó la conversación
 * utilizable»: ahí una relectura tiene sentido y es lo que completa el trabajo
 * pendiente. `notHydrated` e `idle` NO están: nadie pidió leer esa conversación
 * todavía, y releerla por las dudas traería histórico a la memoria como efecto
 * lateral de otra capa (2.1E.3B.6.4B.6.4B.6.4-C.1, F). `ready`/`empty` ya son
 * utilizables.
 */
const PENDING_HYDRATION_STATUSES: readonly HydrationStatus[] = [
  "loading",
  "missing",
  "rejected",
  "needsReconciliation",
  "error",
  "unavailable",
];

export interface HydrationEntrySnapshot {
  conversationId: string;
  status: HydrationStatus;
  /** Último fallo de lectura declarado (`error`/`unavailable`). */
  error: StorageCommandErrorDto | null;
  /** Defectos bloqueantes de la admisión (solo `rejected`; nunca vacío). */
  defects: readonly AdmissionDefect[];
  /** ids de asistentes interrumpidos (solo `needsReconciliation`): candidatos
   *  declarados para la reconciliación de T4, jamás en la historia. El
   *  contenido de esos mensajes no se copia aquí: se releerá la fila. */
  needsReconciliation: readonly string[];
  /** Mensajes CONOCIDOS de esa conversación: `empty` con 0 es una conversación
   *  realmente vacía (confirmado por lectura); `idle`/`notHydrated` con 0 es
   *  una conversación SIN leer, no una vacía. */
  messageCount: number;
}

export interface HydrationSnapshot {
  list: HydrationListSnapshot;
  /** Entradas CON estado declarado. La ausencia del mapa ya NO equivale a
   *  «no hidratada»: significa que este módulo jamás vio esa identidad (ni en
   *  un listado ni en una lectura). Lo listado sin leer se declara
   *  `notHydrated`; lo leído y vacío, `empty`; lo invalidado por un borrado
   *  local, `idle`. Nada se inventa: ninguna entrada crea una conversación. */
  conversations: ReadonlyMap<string, HydrationEntrySnapshot>;
}

/**
 * Códigos de almacén que declaran la persistencia NO disponible (contraste
 * con `error`, el fallo transitorio cualquiera). Todos permiten reintentos
 * explícitos; lo que cambia es el diagnóstico que se declara. Los dos últimos
 * son las dos formas de «esta instancia no abrió la base» de la decisión 45:
 * otra instancia la tiene en exclusiva, o no se pudo garantizar la exclusividad
 * (y sin ella no se afirma autoridad de escritura).
 */
export const HYDRATION_UNAVAILABLE_CODES: readonly string[] = [
  "storageUnavailable",
  "incompatibleSchema",
  "storageOccupied",
  "storageLockUnavailable",
];

export function isHydrationUnavailableCode(code: string): boolean {
  return HYDRATION_UNAVAILABLE_CODES.includes(code);
}

/* ─────────────── Veredicto para enviar ─────────────── */

/* El tipo del veredicto (`HistoryVerdict`) vive en `inferenceController.ts`,
 * que es quien consume la puerta (`historyGate` en sus opciones): la
 * dependencia va en un solo sentido. Aquí solo se declara la tabla de
 * motivos, que se deriva del estado recuperado —nunca se improvisa: nada de
 * aquí repara ni inventa desenlaces. */

const SEND_BLOCK_CODE: Readonly<Record<Exclude<HydrationStatus, "ready" | "empty">, string>> = {
  notHydrated: "historyNotHydrated",
  idle: "historyNotHydrated",
  loading: "historyLoading",
  missing: "historyRecordMissing",
  rejected: "historyRejected",
  needsReconciliation: "historyNeedsReconciliation",
  error: "historyReadFailed",
  unavailable: "historyStorageUnavailable",
};

const SEND_BLOCK_MESSAGE: Readonly<
  Record<Exclude<HydrationStatus, "ready" | "empty">, string>
> = {
  notHydrated:
    "El almacén tiene esta conversación pero su historial no se ha leído todavía: " +
    "hay que recuperarlo antes de escribir sobre él.",
  idle: "La conversación todavía no se ha recuperado del almacén: no se puede " +
    "escribir sobre una historia que no se ha leído.",
  loading: "La conversación se está recuperando del almacén: espera a que termine.",
  missing: "El almacén no tiene registro de esta conversación: no se crea una " +
    "ficticia ni se escribe sobre ella.",
  rejected: "El registro del almacén fue RECHAZADO por la admisión: mientras no " +
    "se resuelva, la conversación no admite nuevos turnos.",
  needsReconciliation:
    "La conversación tiene asistentes con estado no terminal (turno interrumpido): " +
    "quedan como candidatos de reconciliación y no admiten nuevos turnos hasta " +
    "resolverlos de forma segura.",
  error: "La última lectura de esta conversación falló: reintenta la hidratación " +
    "antes de escribir.",
  unavailable: "El almacenamiento de conversaciones no está disponible.",
};

/** Estados que autorizan seleccionar la conversación (ya en la historia viva). */
function isSelectableStatus(status: HydrationStatus): boolean {
  return status === "ready" || status === "empty";
}

/* ─────────────── Vista mínima del controlador ─────────────── */

/**
 * Lo justo que el hidratador necesita del controlador (estructural; un
 * `ConversationController` lo satisface). La historia sigue teniendo UN solo
 * dueño: el hidratador no toca `conversationsValue`, solo pide admitir.
 */
export interface HydrationControllerTarget {
  subscribe(listener: () => void): () => void;
  getSnapshot(): ConversationSnapshot;
  hasConversation(conversationId: string): boolean;
  conversationEpoch(conversationId: string): number;
  setActiveConversation(conversationId: string): void;
  /** Reserva atómica de identidades recuperadas (conversación + mensajes).
   *  `false` = alguna identidad ya es conocida: la reserva no se hizo
   *  (2.1E.3B.6.4-B.1). */
  registerHydratedIds(conversationId: string, messageIds: readonly string[]): boolean;
  /** ¿Alguna identidad de esta conversación fue emitida por esta instancia
   *  (incluida una conversación borrada)? Su fila nunca es histórico ajeno. */
  conversationOwnsIdentity(conversationId: string): boolean;
  /** ¿Hay un borrado de esta conversación esperando confirmación del
   *  almacén? Mientras lo haya no se lee ni se restaura. */
  isConversationDeletePending(conversationId: string): boolean;
  /** Puerta única de entrada de datos del almacén a la memoria. */
  adoptHydratedConversation(
    conversation: HydratedConversationDto,
    expectedEpoch: number,
  ): HydrationAdoptionOutcome;
}

export interface ConversationHydratorOptions {
  controller: HydrationControllerTarget;
  /** `null` = persistencia no disponible: se DECLARA, nunca se simula un
   *  listado vacío ni una hidratación. */
  storage: ConversationStoragePort | null;
}

/** Solicitud de carga; la última activable es la única que puede seleccionar. */
interface ActivationIntent {
  conversationId: string;
  /** Epoch capturada antes de leer: el desenlace debe seguir siendo el suyo. */
  expectedEpoch: number;
  /** Conversación activa al pedir la carga: si el usuario cambió de idea,
   *  la respuesta tardía no vuelve a seleccionarla. */
  activeIdAtRequest: string | null;
}

/** Lectura en vuelo de una conversación: promesa que consolida, epoch de la
 *  lectura (lo que la activación diferida debe comprobar al resolver) y la
 *  activación PEDIDA para esta lectura. El flag es mutable a propósito: una
 *  solicitud posterior que se consolida aquí pidiendo activar la lectura
 *  pendiente debe poder transmitir esa intención a la lectura que ya está en
 *  vuelo (2.1E.3B.6.4-B.1: la activación depende de la intención vigente, no
 *  del flag capturado al iniciar la primera consulta). */
interface InflightLoad {
  promise: Promise<void>;
  expectedEpoch: number;
  activate: boolean;
}

function emptyEntry(conversationId: string): HydrationEntrySnapshot {
  return {
    conversationId,
    status: "idle",
    error: null,
    defects: [],
    needsReconciliation: [],
    messageCount: 0,
  };
}

function storageUnavailableError(): StorageCommandErrorDto {
  return {
    code: "storageUnavailable",
    message:
      "El almacenamiento de conversaciones no está disponible: sin puerto " +
      "no hay nada que hidratar (se declara, nunca se simula).",
  };
}

function disposedError(): ConversationControllerError {
  return new ConversationControllerError(
    "disposed",
    "El hidratador está liberado; no admite operaciones.",
  );
}

/* ─────────────── Hidratador ─────────────── */

/**
 * Hidratador bajo demanda (ver el encabezado del módulo). Observable por
 * `subscribe`/`getSnapshot` con referencia estable entre emisiones (mismo
 * contrato que `ConversationController`); React lo consumirá con
 * `useSyncExternalStore` en la integración posterior.
 */
export class ConversationHydrator {
  private readonly controller: HydrationControllerTarget;
  private readonly storage: ConversationStoragePort | null;
  private readonly listeners = new Set<() => void>();
  private isDisposed = false;
  private readonly unsubscribeController: () => void;

  private listStatus: HydrationListStatus;
  private listEntries: readonly ConversationSummaryDto[] = [];
  private listError: StorageCommandErrorDto | null = null;
  private listInflight: Promise<void> | null = null;

  private readonly entries = new Map<string, HydrationEntrySnapshot>();
  /** Una sola lectura real por conversación (las redundantes consolidan en su
   *  promesa). Guarda el epoch capturado ANTES de leer: una activación pedida
   *  mientras la lectura está en vuelo debe referirse a esa lectura, no a la
   *  vida local de ahora. */
  private readonly inflight = new Map<string, InflightLoad>();
  /** Última activación pedida: la única respuesta que puede seleccionar. */
  private activation: ActivationIntent | null = null;
  /** Snapshot del controlador visto la última vez (referencia): el cambio de
   *  referencia permite invalidar hidrataciones al borrar sin sondear nada. */
  private lastControllerSnapshot: ConversationSnapshot;

  private snapshot: HydrationSnapshot;

  constructor(options: ConversationHydratorOptions) {
    this.controller = options.controller;
    this.storage = options.storage ?? null;
    this.listStatus = this.storage === null ? "unavailable" : "idle";
    this.lastControllerSnapshot = this.controller.getSnapshot();
    this.unsubscribeController = this.controller.subscribe(() => {
      this.syncWithController();
    });
    this.snapshot = this.buildSnapshot();
  }

  /* ─────────────── Contrato de store externo ─────────────── */

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): HydrationSnapshot => this.snapshot;

  /** Idempotente. Desde aquí no se publica ni se admite nada: la puerta se
   *  cierra antes de leer, y cada desenlace la vuelve a mirar. */
  dispose = (): void => {
    if (this.isDisposed) return;
    this.isDisposed = true;
    this.unsubscribeController();
    this.listeners.clear();
  };

  get disposed(): boolean {
    return this.isDisposed;
  }

  /* ─────────────── Listado (solo metadatos; jamás mensajes) ─────────────── */

  /**
   * Lee el listado persistido con `listConversations()` (nunca mensajes).
   * Idempotente si ya está `ready`; las solicitudes simultáneas consolidan
   * en la lectura vigente; `error`/`unavailable` admiten reintento explícito.
   * Sin puerto: declara `unavailable`, jamás un vacío fingido.
   */
  loadList(): Promise<void> {
    if (this.isDisposed) return Promise.reject(disposedError());
    if (this.listStatus === "ready") return Promise.resolve();
    return this.startListLoad();
  }

  /** Relectura forzada (los datos pueden haber cambiado fuera de esta
   *  instancia). Si hay una lectura en curso, consolida en ella. */
  reloadList(): Promise<void> {
    if (this.isDisposed) return Promise.reject(disposedError());
    return this.startListLoad();
  }

  private startListLoad(): Promise<void> {
    if (this.listInflight !== null) return this.listInflight;
    if (this.storage === null) {
      this.listStatus = "unavailable";
      this.listError = storageUnavailableError();
      this.emit();
      return Promise.resolve();
    }
    this.listStatus = "loading";
    const attempt: Promise<void> = this.storage
      .listConversations()
      .then((records) => {
        this.applyListRead(records);
      })
      .catch((rejection: unknown) => {
        this.applyListFailure(asStorageError(rejection));
      })
      .finally(() => {
        if (this.listInflight === attempt) this.listInflight = null;
      });
    // El registro en vuelo se hace ANTES de publicar el `loading`: un
    // consumidor que, desde un suscriptor, reaccione al estado pidiendo la
    // lista otra vez consolida en ESTA lectura y no dispara una segunda
    // consulta (2.1E.3B.6.4-B.1).
    this.listInflight = attempt;
    this.emit();
    return attempt;
  }

  private applyListRead(records: readonly ConversationSummaryDto[]): void {
    if (this.isDisposed) return;
    // Defensa declarada: el almacén no duplica; si lo hiciera, la copia
    // repetida se omite (no añade nada y duplicaría la identidad en pantalla).
    const seen = new Set<string>();
    const entries: ConversationSummaryDto[] = [];
    for (const record of records) {
      if (seen.has(record.id)) continue;
      seen.add(record.id);
      entries.push(record);
    }
    this.listEntries = entries;
    this.listError = null;
    this.listStatus = "ready";
    // Identidad de lo listado pero NO leído (2.1E.3B.6.4-B.1): cada fila que
    // el almacén declara pero que este módulo todavía no ha cargado queda
    // declarada `notHydrated` en lugar de simplemente ausente del mapa. Así la
    // pantalla puede distinguirla (no es una conversación vacía ni ficticia) y
    // la puerta de envío nombra el motivo exacto. Se omiten: (a) las filas
    // propias de esta instancia —las creó ella, no son histórico que recuperar
    // y no pueden bloquear su propio id— y (b) las que ya tienen estado
    // declarado (un re-listado jamás invalida ni reescribe lo hidratado).
    for (const record of entries) {
      if (this.entries.has(record.id)) continue;
      if (this.controller.conversationOwnsIdentity(record.id)) continue;
      this.entries.set(record.id, { ...emptyEntry(record.id), status: "notHydrated" });
    }
    this.emit();
  }

  private applyListFailure(error: StorageCommandErrorDto): void {
    if (this.isDisposed) return;
    // Un fallo de lectura NO es un historial vacío confirmado: el último
    // listado leído se conserva tal cual y solo se declara el error.
    this.listError = error;
    this.listStatus = isHydrationUnavailableCode(error.code) ? "unavailable" : "error";
    this.emit();
  }

  /* ─────────────── Conversaciones (lectura bajo demanda) ─────────────── */

  /**
   * Carga UNA conversación con `getConversation(id)` (nunca los mensajes de
   * otras conversaciones). Estados terminales (`ready`/`empty`/`missing`/
   * `rejected`/`needsReconciliation`) no vuelven a leerse: la operación es
   * idempotente y una hidratación repetida no duplica. `idle`, `error` y
   * `unavailable` releen; una lectura en curso consolida en la promesa vigente.
   * `activate`: si la conversación resulta utilizable, se selecciona. Cuando
   * ya estaba hidratada, la selección es inmediata; cuando hay lectura en
   * curso, solo se selecciona al resolver si sigue siendo la última
   * activación pedida (una respuesta tardía jamás selecciona ni resucita).
   */
  loadConversation(
    conversationId: string,
    options: { activate?: boolean } = {},
  ): Promise<void> {
    if (this.isDisposed) return Promise.reject(disposedError());
    // Ciclo de vida (2.1E.3B.6.4-B.1): mientras el almacén no confirme el
    // borrado, la conversación está muerta para la hidratación: no se lee su
    // fila ni se restaura por ninguna vía.
    if (this.controller.isConversationDeletePending(conversationId)) {
      return Promise.resolve();
    }
    const running = this.inflight.get(conversationId);
    if (options.activate === true) {
      // La intención se registra AUNQUE la lectura ya esté en vuelo: la última
      // activación pedida es la única que puede seleccionar al resolver, y la
      // lectura pendiente es ahora la portadora de esa intención.
      this.recordActivation(
        conversationId,
        running?.expectedEpoch ?? this.controller.conversationEpoch(conversationId),
      );
      if (running !== undefined) running.activate = true;
    }
    if (running !== undefined) return running.promise;
    const entry = this.entries.get(conversationId);
    if (entry !== undefined && !isReloadableStatus(entry.status)) {
      // Ya tiene estado declarado: no se vuelve a leer. Si lo que se pedía era
      // seleccionarla y es utilizable, se hace ahora, sin lectura.
      if (options.activate === true && isSelectableStatus(entry.status)) {
        this.activate(conversationId);
      }
      return Promise.resolve();
    }
    return this.startConversationLoad(conversationId, options.activate === true).promise;
  }

  /** Relectura explícita (recuperación/reevaluación tras T4): relea también
   *  sobre estados terminales. Si hay una lectura en curso, consolida. */
  reloadConversation(conversationId: string): Promise<void> {
    if (this.isDisposed) return Promise.reject(disposedError());
    if (this.controller.isConversationDeletePending(conversationId)) {
      return Promise.resolve();
    }
    const running = this.inflight.get(conversationId);
    if (running !== undefined) return running.promise;
    return this.startConversationLoad(conversationId, false).promise;
  }

  /** Veredicto para iniciar un nuevo turno: `null` = permitido. Lo consulta
   *  la capa que envía (el controlador lo recibe como puerta inyectada). Una
   *  conversación sin entrada en este módulo NO es bloqueada por él: las
   *  conversaciones creadas en esta sesión nunca se hidratan y siguen siendo
   *  utilizables; lo que se bloquea es lo que ESTE módulo sabe que está mal.
   *  Con `notHydrated` (listada sin leer) e `idle` (invalidada tras un borrado
   *  o nunca listada) el código es el mismo (`historyNotHydrated`) porque el
   *  efecto es el mismo —no hay historia leída sobre la que escribir—, pero el
   *  diagnóstico observable y el remedio difieren: la primera se carga con
   *  `loadConversation`; la segunda vuelve a leerse igual, y ambas siguen
   *  siendo distinguibles en el snapshot. */
  sendVerdict(conversationId: string): HistoryVerdict | null {
    const entry = this.entries.get(conversationId);
    if (entry === undefined) return null;
    if (entry.status === "ready" || entry.status === "empty") return null;
    return { code: SEND_BLOCK_CODE[entry.status], message: SEND_BLOCK_MESSAGE[entry.status] };
  }

  /** ¿Está la conversación totalmente hidratada y utilizable? Contraste con
   *  `idle` (no leída): jamás se presentan como iguales. */
  isConversationUsable(conversationId: string): boolean {
    return this.sendVerdict(conversationId) === null && this.entries.has(conversationId);
  }

  /** ¿Hay hidratación PENDIENTE de una relectura? Es el caso del histórico que
   *  esta capa ya intentó leer y NO pudo dejar utilizable (retenido por los
   *  candidatos de reconciliación, lectura fallida, registro ausente o admisión
   *  rechazada). Se distingue de la conversación de la que NADIE pidió leer
   *  todavía (`notHydrated`/`idle`): esa no tiene nada pendiente, y relee solo
   *  cuando alguien la pide (2.1E.3B.6.4B.6.4B.6.4-C.1, F). Lo consulta el
   *  reconciliador para saber si una reconciliación sin candidatos debe
   *  completar una hidratación o simplemente no hacer nada. */
  needsRehydration(conversationId: string): boolean {
    const entry = this.entries.get(conversationId);
    return entry !== undefined && PENDING_HYDRATION_STATUSES.includes(entry.status);
  }

  /** Selección inmediata (ya hidratada). Solo conversa en la historia viva. */
  private activate(conversationId: string): void {
    if (!this.controller.hasConversation(conversationId)) return;
    this.controller.setActiveConversation(conversationId);
  }

  /** Mensajes que la historia viva tiene AHORA para ese id (`0` si ya no
   *  existe). El hidratador no lee el contenido: pregunta por el estado. */
  private liveMessageCount(conversationId: string): number {
    for (const conversation of this.controller.getSnapshot().conversations) {
      if (conversation.id === conversationId) return conversation.messages.length;
    }
    return 0;
  }

  private startConversationLoad(
    conversationId: string,
    activationRequested: boolean,
  ): InflightLoad {
    const expectedEpoch = this.controller.conversationEpoch(conversationId);
    if (this.storage === null) {
      this.setEntry(conversationId, {
        ...emptyEntry(conversationId),
        status: "unavailable",
        error: storageUnavailableError(),
      });
      return { promise: Promise.resolve(), expectedEpoch, activate: activationRequested };
    }
    if (activationRequested) this.recordActivation(conversationId, expectedEpoch);
    const load: InflightLoad = {
      promise: Promise.resolve(),
      expectedEpoch,
      activate: activationRequested,
    };
    load.promise = this.storage
      .getConversation(conversationId)
      .then((record) => {
        // Ninguna publicación ni admisión tras `dispose()`.
        if (this.isDisposed) return;
        // Respuesta tardía, en CUALQUIER desenlace (registro ausente,
        // rechazado, retenido o admitido): si el ciclo de vida del id cambió
        // durante la lectura o hay un borrado esperando confirmación, lo leído
        // es obsoleto y no se publica NADA (2.1E.3B.6.4-B.1).
        if (this.isReadObsolete(conversationId, expectedEpoch)) return;
        this.applyFetched(conversationId, record, expectedEpoch, load.activate);
      })
      .catch((rejection: unknown) => {
        if (this.isDisposed) return;
        // Un fallo obsoleto tampoco publica: el estado vivo manda.
        if (this.isReadObsolete(conversationId, expectedEpoch)) return;
        const error = asStorageError(rejection);
        this.setEntry(conversationId, {
          ...emptyEntry(conversationId),
          status: isHydrationUnavailableCode(error.code) ? "unavailable" : "error",
          error,
        });
      })
      .finally(() => {
        if (this.inflight.get(conversationId) === load) this.inflight.delete(conversationId);
      });
    // El registro en vuelo se hace ANTES de publicar `loading`: si un
    // consumidor reacciona al estado pidiendo la misma lectura de forma
    // reentrante, consolida en ESTA lectura y no se inicia una segunda
    // consulta al almacén (2.1E.3B.6.4-B.1).
    this.inflight.set(conversationId, load);
    this.setEntry(conversationId, { ...emptyEntry(conversationId), status: "loading" });
    return load;
  }

  /** ¿La lectura dejó de ser la vigente para ese id? El epoch de vida local
   *  cambió (conversación borrada o reemitida) o hay un borrado esperando la
   *  confirmación del almacén. Lo leído es obsoleto sea cual sea el desenlace
   *  (2.1E.3B.6.4-B.1). */
  private isReadObsolete(conversationId: string, expectedEpoch: number): boolean {
    if (this.controller.isConversationDeletePending(conversationId)) return true;
    return this.controller.conversationEpoch(conversationId) !== expectedEpoch;
  }

  /** Última activación pedida: la única que puede seleccionar al resolver. */
  private recordActivation(conversationId: string, expectedEpoch: number): void {
    this.activation = {
      conversationId,
      expectedEpoch,
      activeIdAtRequest: this.controller.getSnapshot().activeConversationId,
    };
  }

  /**
   * Fila leída → mapeo puro → admisión obligatoria → destino según veredicto.
   * Ninguna rama escribe en el almacén ni envía nada al motor; un rechazo no
   * incorpora filas, no borra ni repara registros, y no invalida nada.
   */
  private applyFetched(
    conversationId: string,
    record: ConversationWithMessagesDto | null,
    expectedEpoch: number,
    activationRequested: boolean,
  ): void {
    const base = emptyEntry(conversationId);
    if (record === null) {
      // Registro inexistente: se declara `missing`, no se crea una sustituta.
      this.setEntry(conversationId, { ...base, status: "missing" });
      return;
    }
    const conversation = mapStoredConversation(record);
    const admission = admitHydratedConversation(conversation, conversationId);
    if (!admission.admitted) {
      this.setEntry(conversationId, {
        ...base,
        status: "rejected",
        defects: admission.defects,
      });
      return;
    }
    const admitted = admission.conversation;
    if (admitted.needsReconciliation.length > 0) {
      // Admitida pero RETENIDA (T4): se declaran el veredicto y las
      // identidades (ids candidatos y conteo); la identidad recuperada queda
      // reservada (no se reemitirá) aunque la conversación nunca entre a la
      // historia, y queda bloqueada para nuevos turnos. La reserva es
      // atómica: si alguna identidad de la fila ya es conocida —propia de esta
      // instancia o reservada por OTRA conversación— no es una conversación
      // retenida, es una colisión real, y se declara como tal sin dejar
      // registros parciales (2.1E.3B.6.4-B.1).
      const messageIds = admitted.messages.map((message) => message.id);
      if (!this.controller.registerHydratedIds(admitted.id, messageIds)) {
        this.setEntry(conversationId, {
          ...base,
          status: "error",
          error: {
            code: "hydrationIdentityConflict",
            message:
              `La fila retenida de ${conversationId} reutiliza una identidad ya en ` +
              "uso (propia de esta instancia o de otra conversación del almacén): " +
              "no se reserva ni se declara recuperable.",
          },
        });
        return;
      }
      this.setEntry(conversationId, {
        ...base,
        status: "needsReconciliation",
        needsReconciliation: admitted.needsReconciliation,
        messageCount: admitted.messages.length,
      });
      return;
    }
    const outcome = this.controller.adoptHydratedConversation(admitted, expectedEpoch);
    if (outcome === "disposed") return;
    if (outcome === "alreadyAdopted") {
      // La fila ya está en la historia viva de esta instancia: NADA se vuelve a
      // insertar (una hidratación repetida no duplica) y los cambios locales
      // subsecuentes (título, mensajes) NO se sobrescriben con la lectura. El
      // conteo declarado es el de la historia viva, no el de la fila leída.
      const liveCount = this.liveMessageCount(conversationId);
      this.setEntry(conversationId, {
        ...base,
        status: liveCount === 0 ? "empty" : "ready",
        messageCount: liveCount,
      });
      if (activationRequested && this.shouldActivate(conversationId, expectedEpoch)) {
        this.activate(conversationId);
      }
      return;
    }
    if (outcome === "stale") {
      // La vida local cambió durante la lectura (p. ej. borrada): la respuesta
      // tardía se descarta; el estado actual (invalidado a `idle`) manda.
      return;
    }
    if (outcome === "invalid") {
      // Contradicción entre el mapeo y la puerta del controlador: se declara
      // como fallo recuperable sin tocar nada (defensa en profundidad; T4).
      this.setEntry(conversationId, {
        ...base,
        status: "error",
        error: {
          code: "hydrationRejectedUnsafe",
          message:
            `La conversación ${conversationId} admitida contenía un asistente sin ` +
            "estado terminal y fue retenida por la puerta del controlador.",
        },
      });
      return;
    }
    if (outcome === "conflict") {
      // Colisión entre el registro hidratado y una identidad local ya ocupada
      // (conversación o mensaje emitidos por esta instancia). Se declara como
      // fallo de identidad —no como defecto de admisión, que no lo es— y la
      // fila no entra a la historia: los cambios locales mandan.
      this.setEntry(conversationId, {
        ...base,
        status: "error",
        error: {
          code: "hydrationIdentityConflict",
          message:
            `El registro hidratado de ${conversationId} colisiona con una identidad ` +
            "local ya en uso: la lectura no se aplica (los cambios locales no se " +
            "sobrescriben).",
        },
      });
      return;
    }
    this.setEntry(conversationId, {
      ...base,
      status: admitted.messages.length === 0 ? "empty" : "ready",
      messageCount: admitted.messages.length,
    });
    if (activationRequested && this.shouldActivate(conversationId, expectedEpoch)) {
      this.activate(conversationId);
    }
  }

  /** Selección legítima: la activación sigue siendo la última pedida para
   *  esta conversación y la interfaz no cambió desde la petición. */
  private shouldActivate(conversationId: string, expectedEpoch: number): boolean {
    const intent = this.activation;
    if (intent === null) return false;
    if (intent.conversationId !== conversationId) return false;
    if (intent.expectedEpoch !== expectedEpoch) return false;
    const snapshot = this.controller.getSnapshot();
    if (snapshot.activeConversationId !== intent.activeIdAtRequest) return false;
    return this.controller.hasConversation(conversationId);
  }

  /* ─────────────── Invalidación por cambios del controlador ─────────────── */

  private syncWithController(): void {
    if (this.isDisposed) return;
    const snapshot = this.controller.getSnapshot();
    if (snapshot === this.lastControllerSnapshot) return;
    const previous = this.lastControllerSnapshot;
    this.lastControllerSnapshot = snapshot;
    const alive = new Set(snapshot.conversations.map((conversation) => conversation.id));
    let invalidated = false;
    for (const conversation of previous.conversations) {
      if (alive.has(conversation.id)) continue;
      const entry = this.entries.get(conversation.id);
      if (entry === undefined || entry.status === "idle") continue;
      // Borrada de la historia viva: su hidratación vuelve a `idle` (puede
      // volver a leerse desde el listado). Una lectura en vuelo ya está
      // impedida de aterrizar por el epoch del controlador.
      this.entries.set(conversation.id, emptyEntry(conversation.id));
      invalidated = true;
    }
    if (invalidated) this.emit();
  }

  /* ─────────────── Internos ─────────────── */

  private setEntry(conversationId: string, entry: HydrationEntrySnapshot): void {
    this.entries.set(conversationId, entry);
    this.emit();
  }

  private buildSnapshot(): HydrationSnapshot {
    return {
      list: {
        status: this.listStatus,
        entries: this.listEntries,
        error: this.listError,
      },
      conversations: new Map(this.entries),
    };
  }

  private emit(): void {
    if (this.isDisposed) return;
    this.snapshot = this.buildSnapshot();
    for (const listener of [...this.listeners]) listener();
  }
}

/** Estados que autorizan (re)leer; los demás son terminales para la idempotencia.
 *  `notHydrated` es releíble por definición: es justo la fila listada cuyo
 *  contenido aún no se ha cargado (2.1E.3B.6.4-B.1).
 *
 *  `needsReconciliation` TAMBIÉN es releíble (2.1E.3B.6.4B.6.4B.6.4-C.1, F):
 *  el veredicto retenido por T3 es precisamente una petición de trabajo para
 *  T4 —la fila se releerá cuando T4 la necesite—, no un estado terminal. Si
 *  no se releyera, una reconciliación que cerró el almacén no podría completar
 *  jamás la hidratación pendiente (la conversación quedaría retenida para
 *  siempre aunque el almacén ya estuviera cerrado). La relectura no duplica
 *  nada: el registro ya está reservado, la fila no se reemite, y la admisión
 *  sigue siendo obligatoria. */
function isReloadableStatus(status: HydrationStatus): boolean {
  return (
    status === "notHydrated" ||
    status === "idle" ||
    status === "error" ||
    status === "unavailable" ||
    status === "needsReconciliation"
  );
}
