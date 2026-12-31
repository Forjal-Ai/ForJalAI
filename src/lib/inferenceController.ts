/**
 * Controlador de conversaciones e inferencia (Fase 2.1E.3B.4).
 *
 * Capa de estado framework-agnostic (React solo la consume en
 * `inferenceStore.tsx`), separada en responsabilidades:
 * - **transporte** (`inference.ts`): DTOs, guards e invocaciones IPC;
 * - **correlación** (este módulo): associa eventos del canal con la petición
 *   en vuelo aunque lleguen ANTES de que `basalt_chat_send` resuelva;
 * - **estado de conversaciones**: mensajes en memoria, historial válido,
 *   métricas del motor y tiempos del cliente separados;
 * - **ciclo de vida**: una sola inferencia activa, cancelación local,
 *   desconexión por parada/reinicio del motor.
 *
 * Máquina de estados de un turno (asistente). `idle` es la ausencia de turno:
 *   submitting  ── ack/started ──▶ streaming ── terminal evento ──▶ completed
 *       │                            │                                cancelled
 *       │                            ├── cancel pedido ──▶ cancelling ─▶ failed
 *       │                            │                                disconnected
 *       └── rechazo IPC ──▶ failed   └── motor parado ──▶ disconnected
 * Toda salida NO terminal conserva el texto parcial en el mensaje; ninguna
 * salida cancelada se representa como completada.
 *
 * Reglas duras de esta capa (verificadas por las pruebas):
 * - La suscripción al canal se abre al construir el controlador, SIEMPRE
 *   antes de cualquier `send`.
 * - Correlación: un evento cuyo `requestId` no es el de la petición en vuelo
 *   no se deja pasar. Antes del `ack` se atribuye por ser la única petición
 *   en vuelo (el backend sostiene una sola activa) y se bufferiza con tope;
 *   si el `ack` no lo confirma, el buffer se descarta.
 * - Un turno terminado (o un `requestId` ya terminado) jamás vuelve a
 *   recibir contenido: todo evento posterior se descarta y se cuenta.
 * - La cancelación es LOCAL (Basalt no la confirma): `cancelled` del backend
 *   significa «cierre local ordenado», y solo el evento terminal del canal
 *   cierra el turno. `requestUnknown` en el cancel NO libera el turno.
 * - `reasoningContent` nunca se mezcla con `content` ni viaja al historial.
 *   Desde 3B.4.1 el canal lo trae separado (`text` y `reasoningContent` son
 *   campos independientes del delta) y se acumula aparte.
 * - El historial multi-turno SÍ viaja al motor desde 3B.4.1: `basalt_chat_send`
 *   recibe `messages` (system en cabeza + turnos completos + el turno actual
 *   como último `user`), construido por `buildRequestHistory`. Desde T3
 *   (decisión 93) solo viajan PARES completos: una pregunta cuya respuesta
 *   se detuvo, falló, se desconectó o terminó vacía no viaja, ni su trozo de
 *   respuesta. Solo cambia lo que se ENVÍA: la memoria y la base guardan
 *   todos los mensajes igual que antes.
 * - Ninguna métrica inventada: `usage`/`timings` solo existen si llegaron.
 *   Los tiempos del cliente (`clientStartedAtMs`/`clientEndedAtMs`) son
 *   observaciones locales, distintas de las del motor, y no se usan para
 *   calcular velocidades.
 *
 * Persistencia (2.1E.3B.6.3-B): el puerto `ConversationStoragePort` se
 * INYECTA por opciones; sin puerto el controlador es exactamente el de 3B.4
 * (solo memoria) y `persistence.enabled` lo declara — nunca se dice que algo
 * está guardado cuando no lo está. Reglas del bloque B:
 * - La conversación se persiste ANTES de añadir mensajes; el turno no
 *   arranca si la persistencia inicial requerida falla (rechazo explícito
 *   `storageFailed`, memoria intacta).
 * - Las escrituras de un mismo mensaje se SERIALIZAN (cola FIFO por id) y el
 *   progreso del stream se agrupa (una escritura cada
 *   `PROGRESS_FLUSH_EVERY` deltas, más el cierre de la cancelación); nunca
 *   se escribe por cada token. Un progreso encolado tras el terminal se
 *   omite: nada sobrescribe el estado terminal.
 * - Cada operación `storage_*` es atómica en SQLite, pero append + N
 *   progreso + finish NO forman una transacción global. Los estados parciales
 *   posibles (p. ej. usuario persistido y asistente sin append; turno
 *   terminal en memoria y no terminal en el almacén) se DECLARAN en
 *   `persistence.lastFailure` con la operación fallida; no hay reintentos
 *   automáticos ni ilimitados — la escritura sucesiva de datos reales es el
 *   único reintento implícito — y la reconciliación/hidratación corresponde
 *   a 2.1E.3B.6.4.
 * - Los errores de almacenamiento NUNCA se mezclan con los de inferencia:
 *   viajan por `snapshot.persistence`, los del motor siguen en el mensaje.
 *
 * Identidad (2.1E.3B.6.4-A): los ids de conversación y de mensaje son UUID v4
 * criptográficos (`ids.ts`), no un contador por instancia; un contador vuelve a
 * cero en cada arranque y reemite ids ya escritos en el almacén. Si el almacén
 * rechaza un `create` porque el id YA existe (`conversationIdAlreadyExists`),
 * eso es un CONFLICTO DE IDENTIDAD, no un fallo transitorio: se declara, la
 * conversación queda marcada en conflicto (nunca se reintenta un `create`
 * condenado ni se escribe en la fila ajena, porque `appendMessage` sobre un id
 * existente SÍ lo acepta el store) y el rechazo que recibe la capa superior es
 * `storageIdConflict`, distinto de `storageFailed`. Un generador que repita un
 * id dentro de la misma instancia se rechaza declarado (`idCollision`): dos
 * entidades con el mismo id corromperían el árbol de estado.
 *
 * Identidad confirmada (2.1E.3B.6.4-A.1): la identidad de una conversación
 * queda confirmada SOLO cuando el `create` resolvió con éxito devolviendo el
 * id exacto que se envió (`persisted: true` confirmado por lectura). Ninguna
 * operación de almacén sobre el registro —borrado, renombrado, append,
 * progreso ni terminal— se ejecuta antes de esa confirmación: con un `create`
 * en vuelo puede existir una fila AJENA con el mismo id. El borrado pedido
 * durante la creación espera su desenlace en la cola FIFO de la conversación:
 * éxito → se borra exactamente una vez; conflicto → se re-declara el rechazo
 * y la fila ajena no se toca; transitorio o ambiguo → se declara
 * `identityUnconfirmed` y la fila no se toca (la reconciliación de 3B.6.4 ya
 * cubre la fila propia que quede huérfana). La colisión del id de un MENSAJE
 * es un conflicto del mensaje: no convierte la conversación propia en ajena
 * ni impide seguir escribiendo en ella con ids frescos, y el rechazo de capa
 * nombra el código real (`messageIdAlreadyExists` ≠ `conversationIdAlreadyExists`).
 */

import {
  asChatIpcError,
  contextReportOf,
  isChatCancelResult,
  isChatSendAck,
  isInferenceEvent,
  isTerminalEventType,
  type ChatCancelResultDto,
  type ChatIpcErrorDto,
  type ChatMessageInputDto,
  type ChatSendAckDto,
  type ChatSendInputDto,
  type ChatTimingsDto,
  type ChatUsageDto,
  type ContextReportDto,
  type InferenceEventDto,
  type InferenceEventSource,
  type StepDto,
  type SummaryDto,
  type ThinkingDto,
  type WorkingDto,
} from "./inference";
import { isAppProblem, type PermissionDto, type TurnAppsDto } from "./apps";
import { isAttachmentProblem, type AttachmentDto } from "./attachments";
import { isSkillProblem, type TurnSkillsDto } from "./skills";
import { titleFromQuestion } from "./conversationTitle";
import type { ChangeDto, ChangesByMessage, WritingDto } from "./changes";
import { createSecureIdFactory, type IdFactory } from "./ids";
import type { SupervisorStatusDto } from "./supervisor";
import {
  asStorageError,
  type ConversationStoragePort,
  type NewMessageInputDto,
  type StorageCommandErrorDto,
} from "./storage";
import type { HydratedConversationDto } from "./storageMapping";

/* ─────────────── Tipos del dominio local ─────────────── */

/** Fase de un turno asistente (el reposo no es un turno). */
export type TurnPhase =
  | "submitting"
  | "streaming"
  | "cancelling"
  | "completed"
  | "cancelled"
  | "failed"
  | "disconnected";

export const NON_TERMINAL_PHASES: readonly TurnPhase[] = [
  "submitting",
  "streaming",
  "cancelling",
];

export function isTerminalPhase(phase: TurnPhase): boolean {
  return !NON_TERMINAL_PHASES.includes(phase);
}

export type MessageRole = "user" | "assistant";

export interface UserMessageDto {
  id: string;
  role: "user";
  content: string;
  createdAtMs: number;
  /** Las versiones de esta pregunta, en el orden en que se escribieron y
   *  contándola a ella (T8, fase 1c). Ausente = solo hay esta. */
  versions?: readonly string[];
  /** Los archivos que lleva y ha leído Rust (T13). Ausente = ninguno. */
  files?: readonly AttachmentDto[];
}

/** Desde qué mensaje leyó el modelo; `null` = desde el principio. */
export type ReadFromDto = Pick<ContextReportDto, "firstReadId" | "exact">;

export interface AssistantMessageDto {
  id: string;
  role: "assistant";
  content: string;
  /** Razonamiento del motor, SIEMPRE separado del contenido. `null` = el
   *  motor no lo informó (nunca se deduce del contenido). */
  reasoningContent: string | null;
  createdAtMs: number;
  /** `requestId` solo tras conocerse; `null` mientras no haya ack. */
  requestId: string | null;
  /** Perfil con el que se ejecutó el turno. En un turno vivo es siempre un
   *  `string` (el envío exige perfil conocido). `null` aparece SOLO en
   *  mensajes hidratados (2.1E.3B.6.4-B/T3) cuya fila no registró
   *  `profile_id`: jamás se rellena con un id inventado ni con el perfil que
   *  esté activo ahora. */
  profileId: string | null;
  phase: TurnPhase;
  /** Metadatos del primer fragmento del motor (`meta`), si llegaron. */
  meta: { chatId: string | null; model: string | null; created: number | null } | null;
  finishReason: string | null;
  /** Métricas reales del motor; `null` = no las envió. Nunca se estiman. */
  usage: ChatUsageDto | null;
  timings: ChatTimingsDto | null;
  /** Error terminal del turno (`failed`/`disconnected`); `null` si no hubo. */
  error: ChatIpcErrorDto | null;
  /** Qué parte de la conversación se envió para contestar (T8, fase 1a).
   *  Ausente = no se sabe. */
  context?: ReadFromDto | null;
  /** Cuánto se le pidió que pensara; ausente = lo normal. */
  thinking?: ThinkingDto | null;
  /** Lo que ha mirado para contestar (T8, fase 2b). Ausente en el Chat. */
  steps?: readonly StepDto[];
  /** Una aplicación espera permiso; solo mientras espera (T9, fase 2c). */
  permission?: PermissionDto | null;
  /** Desde cuándo espera, y lo que se ha esperado ya al usuario en esta respuesta: no es
   *  tiempo del modelo. */
  askedAtMs?: number;
  waitedMs?: number;
  /** La aplicación que eligió el usuario para esta pregunta. No se guarda. */
  calledApp?: string;
  /** Cuánto lleva leído de lo que se le ha enviado; solo mientras lee. */
  reading?: { processed: number; total: number } | null;
  /** Los cambios que propone en el proyecto y qué se ha hecho con ellos (T8,
   *  fase 3). Ausente = ninguno. */
  changes?: readonly ChangeDto[];
  /** El cambio que está escribiendo; solo mientras lo escribe. */
  writing?: WritingDto | null;
  /** Cómo va el paso que se está haciendo, si tarda (T10, fase 2). */
  working?: WorkingDto | null;
  /** Observaciones del cliente: NO son tiempos del motor. `null` declara
   *  «esta sesión no observó ese turno», que es el caso de los mensajes
   *  hidratados (2.1E.3B.6.4-B/T3): un `0` o un `false` parecerían una
   *  medición real. En los turnos vivos siempre hay valor. */
  clientStartedAtMs: number | null;
  clientEndedAtMs: number | null;
  /** El cancel devolvió `requestUnknown`: el cierre aún es incierto. */
  cancelUncertain: boolean | null;
  /** Se descartaron eventos por buffer desbordado o índices fuera de orden. */
  eventsDropped: boolean | null;
  deltaCount: number | null;
}

export type ChatMessageDto = UserMessageDto | AssistantMessageDto;

export interface ConversationDto {
  id: string;
  title: string;
  system: string | null;
  messages: ChatMessageDto[];
  createdAtMs: number;
  updatedAtMs: number;
  /** `true` SOLO cuando el almacén confirmó la creación (2.1E.3B.6.3-B).
   *  Sin puerto inyectado es siempre `false`: la memoria no se presenta como
   *  guardada. No afirma que los mensajes estén persistidos: el orden de
   *  escritura (append → progreso → finish) lo decide el turno. */
  persisted: boolean;
  /** Mensajes guardados en otras versiones, que no se ven (T8, fase 1c).
   *  Cuentan para el máximo de la conversación. */
  hiddenMessages?: number;
  /** Lo que lee el modelo en lugar de lo más antiguo, por orden: manda el último (T10, fase
   *  2). */
  summaries?: readonly SummaryDto[];
}

/** Entrada al modelo que puede construirse a partir del estado (ver límite
 *  declarado: el backend 3B.3 solo envía `prompt` + `system`). */
export interface ModelMessageDto {
  role: "user" | "assistant";
  content: string;
}

/** Operación de persistencia que falló (2.1E.3B.6.3-B). Se declara para que
 *  la capa superior distinga fallos de almacenamiento de fallos de inferencia
 *  y sepa QUÉ quedó posiblemente parcial (las operaciones IPC separadas no
 *  forman una transacción global). */
export type StorageOperation =
  | "createConversation"
  | "renameConversation"
  | "deleteConversation"
  | "appendMessage"
  | "saveProgress"
  | "finishMessage";

/** Último fallo de persistencia declarado. `error` es el rechazo tipado del
 *  puerto (`asStorageError`) o el código propio de esta capa
 *  (`identityUnconfirmed`: la identidad del registro no está confirmada y se
 *  omitió la operación). Nunca se inventa un código ausente del almacén. */
export interface StorageFailureDto {
  operation: StorageOperation;
  conversationId: string;
  messageId: string | null;
  error: { code: string; message: string };
}

/**
 * Códigos del almacén que son CONFLICTO DE IDENTIDAD y no un fallo
 * recuperable: la fila con ese id ya existe, así que reintentar la misma
 * escritura no puede funcionar y escribirla sería corromper la ajena. Son los
 * dos únicos códigos de `StorageErrorCode` que describen unicidad de clave
 * (`terminalConflict` es conflicto de estado, no de identidad).
 */
export const IDENTITY_CONFLICT_CODES: readonly string[] = [
  "conversationIdAlreadyExists",
  "messageIdAlreadyExists",
];

export function isIdentityConflictCode(code: string): boolean {
  return IDENTITY_CONFLICT_CODES.includes(code);
}

/**
 * Subconjunto que afecta a la CONVERSACIÓN entera: solo este código significa
 * que la fila de la conversación pertenece a otra sesión, y por tanto es el
 * único que marca la conversación en conflicto (`idConflicts`) y prohíbe
 * borrarla, renombrarla o escribir en ella. El conflicto del id de un MENSAJE
 * es un conflicto de ESE mensaje: la conversación propia sigue siendo propia y
 * admite escrituras nuevas con ids frescos (2.1E.3B.6.4-A.1, C).
 */
export const CONVERSATION_CONFLICT_CODES: readonly string[] = ["conversationIdAlreadyExists"];

export function isConversationConflictCode(code: string): boolean {
  return CONVERSATION_CONFLICT_CODES.includes(code);
}

/**
 * Código del controlador para un desenlace de creación NO confirmado: el
 * `create` no resolvió con el id exacto enviado (rechazo transitorio,
 * respuesta ambigua o desenlace aún pendiente). No afirma que la fila sea
 * ajena —afirma que NO se sabe—, y por eso prohíbe tocarla. No es un código
 * del almacén: lo genera esta capa.
 */
export const IDENTITY_UNCONFIRMED_CODE = "identityUnconfirmed";

/**
 * Desenlace de admitir una conversación del almacén ya mapeada y ADMITIDA
 * (`admitHydratedConversation`, decisión 40) en la historia viva
 * (2.1E.3B.6.4-B, T3). Ningún resultado escribe en el almacén: la hidratación
 * es de solo lectura.
 * - `adopted`: la conversación entró en la historia (ids protegidos, orden
 *   local declarado).
 * - `alreadyAdopted`: ya estaba en la historia — la admisión repetida no
 *   duplica nada.
 * - `stale`: la vida local de ese id cambió desde que se lanzó la lectura
 *   (p. ej. borrado durante la consulta): la respuesta se descarta, jamás
 *   resucita ni sobrescribe.
 * - `conflict`: la identidad ya la ocupa un registro local emitido por esta
 *   instancia (conversación o mensaje): los cambios locales nunca se
 *   sobrescriben con una lectura vieja.
 * - `invalid`: el registro admitido trae un asistente sin estado o no
 *   terminal: eso es un candidato de reconciliación (T4), prohibido en la
 *   historia operativa — quedaría presentado como inferencia viva o
 *   obligaría a inventar un estado terminal.
 * - `disposed`: el controlador está liberado; nada se publica.
 */
export type HydrationAdoptionOutcome =
  | "adopted"
  | "alreadyAdopted"
  | "stale"
  | "conflict"
  | "invalid"
  | "disposed";

function identityUnconfirmedError(conversationId: string): StorageCommandErrorDto {
  return {
    code: IDENTITY_UNCONFIRMED_CODE,
    message:
      `La identidad de la conversación ${conversationId} no está confirmada por el ` +
      "almacén (la creación no resolvió con el id enviado): se omite la operación " +
      "para no tocar una posible fila ajena.",
  };
}

export interface ConversationSnapshot {
  conversations: ConversationDto[];
  activeConversationId: string | null;
  /** `requestId` de la única inferencia en vuelo (o `null`). */
  activeRequestId: string | null;
  /** Última generación del supervisor conocida (motor ≠ inferencia). */
  supervisorGeneration: number | null;
  /** Eventos recibidos que no cuadraron con nada (diagnóstico, no UI). */
  droppedEvents: number;
  /** Estado de persistencia (2.1E.3B.6.3-B): explícito, jamás supuesto. */
  persistence: {
    /** `false` = sin puerto: modo memoria, nada se guarda ni se afirma. */
    enabled: boolean;
    /** Último fallo declarado desde la última emisión relevante; `null` =
     *  ninguno tras el último arranque de turno. */
    lastFailure: StorageFailureDto | null;
  };
}

/** Error propio del controlador (no viene del backend). */
export class ConversationControllerError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "ConversationControllerError";
    this.code = code;
  }
}

/** Transporte inyectable: la producción usa `inference.ts`; los tests,
 *  fixtures guionizados. Ningún componente de estado toca Tauri directamente. */
export interface InferenceTransport {
  send(input: ChatSendInputDto): Promise<ChatSendAckDto>;
  cancel(requestId: string): Promise<ChatCancelResultDto>;
  events: InferenceEventSource;
}

/**
 * Contexto de un turno al iniciarse su envío (T0.I4): los datos EXACTOS que
 * `sendMessage` generó para el turno (conversación destino y los dos
 * mensajes). Lo consume el observador opcional de arranque de turno: el
 * contrato del transporte (`ChatSendInputDto`) solo lleva la petición, así
 * que una integración cuyo backend necesite el par conversación/mensajes
 * (p. ej. la ruta experimental con su gateway de turnos, que persiste los
 * dos mensajes y rastrea el par `(requestId, messageId)`) observa el
 * arranque con este contexto en vez de reconstruirlo.
 *
 * El observador debe ser TOTAL (no lanzar): si lanza, el envío se rechaza
 * antes de que el turno llegue a activo (estado limpio: sin reserva y sin
 * `active`; los mensajes ya añadidos a la memoria quedan huérfanos hasta
 * otra operación — defecto del observador, no del controlador).
 */
export interface TurnStartContext {
  conversationId: string;
  userMessage: UserMessageDto;
  assistantMessage: AssistantMessageDto;
  /** El mensaje guardado al que sigue la pregunta; `null` = es la primera. */
  follows: string | null;
}

/** Tope de eventos bufferizados antes del `ack` (memoria acotada). */
export const MAX_PRE_ACK_EVENTS = 256;
/** Peticiones terminadas que se siguen reconociendo para descartar sus
 *  eventos tardíos (memoria acotada; el backend recuerda las suyas 60 s). */
export const MAX_KNOWN_FINISHED = 64;
/** Deltas acumulados antes de emitir una escritura de progreso agrupada
 *  (2.1E.3B.6.3-B). NUNCA se escribe en SQLite por fragmento SSE; la escritura
 *  siempre lleva el estado completo observado hasta ese momento. */
export const PROGRESS_FLUSH_EVERY = 32;

/* ─────────────── Estado interno de un turno ─────────────── */

/** Dueño de la exclusividad de una conversación (2.1E.3B.6.4-C, T4). */
export type TurnReservationOwner = "inference" | "reconciliation";

interface ActiveTurn {
  conversationId: string;
  messageId: string;
  /** `null` hasta el ack; un terminal pre-ack lo atribuye por ser el único. */
  requestId: string | null;
  profileId: string;
  /** Generación del supervisor al enviar; `null` = aún desconocida. */
  generationAtSend: number | null;
  phase: TurnPhase;
  /** Mayor `index` aplicado; los eventos con `index <=` este son obsoletos. */
  lastAppliedIndex: number;
  /** Eventos previos al ack, en orden de llegada (tope MAX_PRE_ACK_EVENTS). */
  preAckBuffer: InferenceEventDto[];
  bufferOverflow: boolean;
  cancelRequested: boolean;
  cancelSent: boolean;
  terminalApplied: boolean;
}

/* ─────────────── Estado interno de persistencia (2.1E.3B.6.3-B) ─────────────── */

/** Cola de escrituras de UN mensaje o conversación: estrictamente serial y
 *  FIFO (una escritura activa por clave; lo encolado después se ejecuta
 *  después). La cola sobrevive a los fallos: un rechazo se declara y la
 *  siguiente escritura real puede seguir (no es un reintento: son datos
 *  nuevos, y sin reintentos automáticos no hay bucles ilimitados). */
interface WriteQueue {
  chain: Promise<void>;
}

/** Estado de persistencia de un mensaje asistente del turno en vuelo. */
interface MessageStorageState {
  queue: WriteQueue;
  /** El `appendMessage` inicial de este id se ejecutó (éxito o fracaso).
   *  Garantiza que nunca se encola un segundo append para el mismo id. */
  appendAttempted: boolean;
  /** El append resolvió con éxito: hay fila que actualizar/finalizar. */
  appended: boolean;
  /** Deltas pendientes de progreso agrupado desde la última escritura. */
  dirtyDeltas: number;
  /** El terminal ya quedó encolado: cualquier progreso posterior (tardío o
   *  de otra carrera) se OMITE, nunca puede sobrescribir el estado terminal. */
  terminalEnqueued: boolean;
}

/* ─────────────── Controlador ─────────────── */

/**
 * Veredicto de la puerta de utilidad de la historia (2.1E.3B.6.4-B, T3).
 * `null` = el envío está permitido. Lo responde quien conoce el estado de
 * recuperación (el hidratador, en `storageHydration.ts`), NUNCA el
 * controlador: así el controlador sigue sin conocer el almacén ni sus
 * estados de lectura y la puerta no introduce dependencias de vuelta.
 */
export interface HistoryVerdict {
  readonly code: string;
  readonly message: string;
}

export type HistoryGate = (conversationId: string) => HistoryVerdict | null;

/** Opciones comunes a los dos modos de construcción (T0.I1). */
interface ConversationControllerCommonOptions {
  transport: InferenceTransport;
  /** Perfil gestionado contra el que se envía (lo fija el supervisor). */
  profileId?: string | null;
  /** Reloj inyectable para pruebas deterministas. */
  now?: () => number;
  /** Generación del supervisor conocida al construir (normalmente `null`). */
  supervisorGeneration?: number | null;
  /**
   * Fábrica de ids (2.1E.3B.6.4-A). Por defecto UUID v4 criptográficos
   * (`ids.ts`); se inyecta solo para tener secuencias deterministas en las
   * pruebas (p. ej. fabricar una colisión de identidad). El controlador no
   * valida la forma del id inyectado —la autoridad de unicidad global es el
   * almacén—, pero sí rechaza un id ya emitido por esta misma instancia.
   */
  idFactory?: IdFactory;
  /**
   * Observador OPCIONAL del arranque de turno (T0.I4): se invoca de forma
   * síncrona justo antes de que el turno llegue a activo y del envío al
   * transporte, con el contexto EXACTO del turno (conversación y los dos
   * mensajes generados). Sin observador, el comportamiento del controlador
   * es idéntico al anterior: la pieza es una costura para integraciones
   * cuyo backend necesita el par conversación/mensajes (la ruta experimental
   * con su gateway). El observador debe ser total (no lanzar).
   */
  turnStartObserver?: (context: TurnStartContext) => void;
}

/**
 * Contrato de construcción (T0.I1): unión discriminada por `storage`.
 *
 * - **Modo memoria**: sin puerto (ausente o `null`). Nada se persiste y
 *   `snapshot.persistence.enabled` lo declara. `historyGate` sigue siendo
 *   opcional: un hidratador sin puerto puede cablearse para declarar
 *   `historyStorageUnavailable` (composición existente de T3).
 * - **Modo persistido**: el puerto EXIGE una `historyGate` real. Un
 *   controlador persistido no puede iniciar turnos sobre un histórico cuya
 *   fiabilidad nadie declara. El constructor lo exige además en runtime
 *   (`storageGateMissing`): un cast o un llamador JS pueden mentir, y la
 *   puerta debe ser REALMENTE una función.
 */
export type ConversationControllerOptions = ConversationControllerCommonOptions &
  (
    | { storage?: null; historyGate?: HistoryGate }
    | { storage: ConversationStoragePort; historyGate: HistoryGate }
  );

/**
 * Controlador de conversaciones con correlación de eventos IPC.
 * Framework-agnostic: React lo consume por `subscribe`/`getSnapshot`
 * (contrato de `useSyncExternalStore`) en `inferenceStore.tsx`.
 *
 * El árbol de estado es inmutable hacia fuera: cada cambio sustituye los
 * objetos del mensaje y de la conversación, y el snapshot se reconstruye al
 * emitir. `getSnapshot` devuelve referencias estables entre emisiones.
 */
export class ConversationController {
  private readonly transport: InferenceTransport;
  private readonly now: () => number;
  private readonly listeners = new Set<() => void>();
  private readonly failureListeners = new Set<() => void>();
  private readonly knownFinished: string[] = [];

  private conversationsValue: ConversationDto[] = [];
  private activeConversationIdValue: string | null = null;
  private active: ActiveTurn | null = null;
  /** Reserva exclusiva durante el gate de persistencia, antes de publicar
   *  el turno en memoria. No es aún una petición del motor. */
  private pendingStartConversationId: string | null = null;
  /** Exclusividad de la conversación objetivo (2.1E.3B.6.4-C, T4): la toma el
   *  arranque de un turno (`inference`) o una reconciliación del histórico
   *  (`reconciliation`). Ninguna de las dos escribe mientras la otra la
   *  sostiene. Solo prueba la actividad de ESTA instancia. */
  private readonly turnReservations = new Map<string, TurnReservationOwner>();
  private supervisorGenerationValue: number | null;
  private profileIdValue: string | null;
  /**
   * Modelo elegido por el usuario entre varios elegibles (2.1E.3B.5.1).
   * `null` = que el backend resuelva (auto solo con un único elegible).
   */
  private selectedModelValue: string | null = null;
  private droppedEventsValue = 0;
  /** Fuente de ids de identidad (UUID v4 por defecto; inyectable en pruebas).
   *  `null` = aún no resuelta: se crea a la primera necesidad (decisión 39). */
  private readonly injectedIdFactory: IdFactory | null;
  private lazyIdFactory: IdFactory | null = null;
  /** Observador opcional del arranque de turno (T0.I4): `null` = sin
   *  observador, comportamiento idéntico al de antes de la pieza. */
  private readonly turnStartObserver: ((context: TurnStartContext) => void) | null;
  /** ids emitidos por esta instancia: el mismo generador jamás debe repetir
   *  uno; si lo hace, se declara (`idCollision`) en vez de corromper el árbol. */
  private readonly issuedIds = new Set<string>();
  /** Mensajes que se ven pero no llegaron a la base: el envío se rechazó antes
   *  de guardarlos. Ningún otro puede ir detrás de ellos. */
  private readonly unsavedIds = new Set<string>();
  /** Conversaciones cuyo `create` fue rechazado porque el id ya existe en el
   *  almacén: el conflicto es definitivo hasta la reconciliación de 3B.6.4.
   *  Guarda el rechazo original para re-declararlo sin repetir la escritura. */
  private readonly idConflicts = new Map<string, StorageCommandErrorDto>();
  private isDisposed = false;
  private snapshot: ConversationSnapshot;
  /** Baja de la suscripción al canal (abierta en el constructor). */
  private readonly unsubscribe: () => void;
  /** Puerto de persistencia inyectado (`null` = modo memoria). */
  private readonly storage: ConversationStoragePort | null;
  /** Puerta de utilidad de la historia (T3); `null` = sin hidratación. */
  private readonly historyGate: HistoryGate | null;
  private lastStorageFailure: StorageFailureDto | null = null;
  /** Colas de escritura por conversación (crear/renombrar/borrar). */
  private readonly conversationQueues = new Map<string, WriteQueue>();
  /** Estado de persistencia por id de mensaje en vuelo o recién cerrado. */
  private readonly messageStates = new Map<string, MessageStorageState>();
  /** Creación de conversación en curso o resuelta por id: una sola llamada
   *  real al puerto por conversación (nunca dos `create` en paralelo). */
  private readonly conversationCreates = new Map<string, Promise<void>>();
  /** Título confirmado por el almacén por conversación (para detectar la
   *  divergencia que justifica un rename; evita renombrar sin necesidad). */
  private readonly persistedTitles = new Map<string, string>();
  /**
   * Epochs de vida por id de conversación (2.1E.3B.6.4-B, T3): +1 cada vez
   * que un id nace localmente, se adopta desde el almacén o se borra. La
   * hidratación captura el valor ANTES de leer y solo adopta si no cambió:
   * una lectura antigua jamás resucita una conversación borrada ni interviene
   * tras un cambio de ciclo local.
   */
  private readonly conversationEpochs = new Map<string, number>();
  /**
   * ids registrados por la hidratación (conversaciones admitidas y sus
   * mensajes, 2.1E.3B.6.4-B, T3): el generador propio jamás puede volver a
   * emitirlos, y un borrado + re-hidratación se distingue de una colisión con
   * un registro local (los ids locales propios viven en `issuedIds`).
   *
   * Cada identidad apunta a la CONVERSACIÓN que la reservó (2.1E.3B.6.4-B.1):
   * los mensajes que una misma conversación reservó en una lectura anterior
   * son SUYOS, así que la relectura de esa fila (p. ej. un asistente no
   * terminal que al fin aparece terminal, contrato de T4) puede admitirse;
   * la misma identidad reservada por OTRA conversación sí es una colisión.
   */
  private readonly hydratedIds = new Map<string, string>();
  /** Borrados en curso cuya confirmación no ha vuelto del almacén
   *  (2.1E.3B.6.4-B.1): mientras hay uno, la conversación está muerta para
   *  la hidratación y no puede leerse ni restaurarse. */
  private readonly pendingDeletes = new Set<string>();
  /** Escrituras TERMINALES encoladas por esta instancia cuyo veredicto del
   *  puerto aún no ha vuelto (2.1E.3B.6.4B.6.4B.6.4-C.1, A). `applyTerminal`
   *  libera `active` ANTES de que el `finishMessage` encolado se resuelva:
   *  mientras esa escritura está en vuelo el mensaje sigue siendo de ESTA
   *  instancia, así que la reconciliación del histórico no puede afirmar un
   *  cierre sobre él. Se cuenta por conversación porque la exclusividad se
   *  consulta por conversación. */
  private readonly pendingTerminalWrites = new Map<string, number>();

  constructor(options: ConversationControllerOptions) {
    this.transport = options.transport;
    this.now = options.now ?? Date.now;
    this.profileIdValue = options.profileId ?? null;
    this.supervisorGenerationValue = options.supervisorGeneration ?? null;
    this.storage = options.storage ?? null;
    this.historyGate = options.historyGate ?? null;
    // T0.I1: el modo persistido EXIGE una puerta de historial real. Se
    // comprueba `typeof` (no «distinto de null»): un cast o un llamador JS
    // pueden pasar un valor que no es función. La validación ocurre antes de
    // abrir la suscripción al canal: una construcción rechazada no deja
    // efectos.
    if (this.storage !== null && typeof this.historyGate !== "function") {
      throw new ConversationControllerError(
        "storageGateMissing",
        "Persistencia activa sin una puerta de historial funcional " +
          "(historyGate): ningún turno puede iniciarse sobre un histórico " +
          "cuya fiabilidad no declara nadie.",
      );
    }
    // La fábrica se resuelve al pedir el primer id, no aquí: un entorno sin
    // fuente criptográfica debe declarar el fallo al crear una conversación,
    // no impedir arrancar la app (el singleton se construye al cargar el módulo).
    this.injectedIdFactory = options.idFactory ?? null;
    this.turnStartObserver = options.turnStartObserver ?? null;
    // La escucha se abre AQUÍ, antes de cualquier envío: ningún evento puede
    // nacer ya perdido. Con el singleton de módulo es exactamente una.
    this.unsubscribe = options.transport.events.subscribe((event) => {
      this.handleRawEvent(event);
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

  getSnapshot = (): ConversationSnapshot => this.snapshot;

  /** Avisa cuando una respuesta acaba mal (fallida o cortada). Es la única
   *  señal de que el motor puede haberse parado solo: con el modelo ya listo
   *  nadie lo sondea. */
  onTurnFailed = (listener: () => void): (() => void) => {
    this.failureListeners.add(listener);
    return () => {
      this.failureListeners.delete(listener);
    };
  };

  /** Cierra la suscripción al canal y vacía los listeners. Idempotente. */
  dispose = (): void => {
    if (this.isDisposed) return;
    this.isDisposed = true;
    this.unsubscribe();
    this.listeners.clear();
    this.failureListeners.clear();
    this.active = null;
    // El ciclo de vida del motor/controlador es INDEPENDIENTE del
    // almacenamiento: las escrituras ya encoladas se completarán (cada
    // operación `storage_*` es atómica en SQLite); aquí solo se liberan las
    // referencias de memoria. No se inicia nada nuevo: `isDisposed` corta.
    this.conversationQueues.clear();
    this.messageStates.clear();
    this.conversationCreates.clear();
    this.persistedTitles.clear();
    this.pendingTerminalWrites.clear();
    this.idConflicts.clear();
    this.issuedIds.clear();
    this.conversationEpochs.clear();
    this.hydratedIds.clear();
    this.pendingDeletes.clear();
  };

  get disposed(): boolean {
    return this.isDisposed;
  }

  /* ─────────────── Consultas y configuración ─────────────── */

  get activeRequestId(): string | null {
    return this.active !== null && !this.active.terminalApplied
      ? this.active.requestId
      : null;
  }

  get answering(): boolean {
    return this.active !== null || this.pendingStartConversationId !== null;
  }

  /** La conversación en la que una aplicación espera permiso; `null` = ninguna. */
  get waitingPermissionIn(): string | null {
    const turn = this.active;
    if (turn === null) return null;
    const message = this.conversationsValue
      .find(({ id }) => id === turn.conversationId)
      ?.messages.find(({ id }) => id === turn.messageId);
    return message?.role === "assistant" && message.permission != null
      ? turn.conversationId
      : null;
  }

  get supervisorGeneration(): number | null {
    return this.supervisorGenerationValue;
  }

  get profileId(): string | null {
    return this.profileIdValue;
  }

  setProfileId(profileId: string | null): void {
    this.profileIdValue = profileId;
  }

  /** Modelo elegido actualmente (`null` = resolución automática del backend). */
  get selectedModel(): string | null {
    return this.selectedModelValue;
  }

  /**
   * Fija la elección de modelo (2.1E.3B.5.1). No valida el id contra el
   * motor: esa revalidación la hace SIEMPRE el backend contra `/v1/models`
   * viva en el momento del envío; aquí solo se registra la intención.
   */
  setSelectedModel(modelId: string | null): void {
    this.selectedModelValue = modelId;
  }

  /**
   * Historial que viaja al modelo (decisión 93, T3): solo PARES completos
   * pregunta + respuesta, en orden. Un par viaja si la pregunta va seguida
   * de su respuesta y esa respuesta terminó en `completed` con texto real
   * (no solo espacios). Si no (detenida, fallida, desconectada, sin terminar
   * o vacía), no viaja NI la pregunta NI el trozo de respuesta: así el
   * historial alterna usuario/asistente y «Reintentar» no repite la
   * pregunta. `currentUserMessageId` es la pregunta del turno que se envía
   * ahora (su respuesta aún no existe): viaja siempre (y es la última, porque
   * el turno se acaba de añadir al final).
   *
   * Solo cambia lo que se ENVÍA: este método no escribe nada; la memoria y
   * la base conservan todos los mensajes con su estado y sus métricas.
   * El razonamiento NUNCA forma parte.
   */
  buildRequestHistory(
    conversationId: string,
    currentUserMessageId: string | null = null,
  ): ModelMessageDto[] {
    return this.requestMessages(conversationId, currentUserMessageId).map(
      ({ role, content }) => ({ role, content }),
    );
  }

  /** Los mismos mensajes con su identificador, que es como se envían: Rust dice
   *  con él desde cuál ha podido mandar (T8, fase 1a). */
  private requestMessages(
    conversationId: string,
    currentUserMessageId: string | null,
  ): (ModelMessageDto & { id: string })[] {
    const conversation = this.findConversation(conversationId);
    if (conversation === null) return [];
    const history: (ModelMessageDto & { id: string })[] = [];
    const messages = conversation.messages;
    for (let index = 0; index < messages.length; index += 1) {
      const message = messages[index]!;
      if (message.role !== "user") continue;
      if (message.id === currentUserMessageId) {
        history.push({ id: message.id, role: "user", content: message.content });
        continue;
      }
      const answer = messages[index + 1];
      if (
        answer !== undefined &&
        answer.role === "assistant" &&
        answer.phase === "completed" &&
        answer.content.trim().length > 0
      ) {
        history.push({ id: message.id, role: "user", content: message.content });
        history.push({ id: answer.id, role: "assistant", content: answer.content });
      }
    }
    return history;
  }

  /* ─────────────── Conversaciones ─────────────── */

  createConversation(input?: {
    title?: string;
    system?: string | null;
  }): ConversationDto {
    this.assertUsable();
    const now = this.now();
    const conversation: ConversationDto = {
      id: this.newId(),
      title: input?.title ?? "Nueva conversación",
      system: input?.system ?? null,
      messages: [],
      createdAtMs: now,
      updatedAtMs: now,
      persisted: false,
    };
    this.conversationsValue = [...this.conversationsValue, conversation];
    this.activeConversationIdValue = conversation.id;
    this.bumpConversationEpoch(conversation.id);
    if (this.storage !== null) {
      // Intento de persistencia inmediato (best-effort): el éxito marca
      // `persisted`; el fracaso queda declarado y `sendMessage` volverá a
      // intentar (una sola vez por conversación y en curso) y bloqueará el
      // envío si sigue sin poder guardarse. Nunca se afirma guardado sin
      // confirmación del almacén.
      this.ensureConversationPersisted(conversation.id).catch(() => {
        // El fallo ya se declaró en snapshot.persistence; aquí nadie espera.
      });
    }
    this.emit();
    return conversation;
  }

  /** `null` deja la interfaz sin conversación activa (permite navegar). */
  setActiveConversation(conversationId: string | null): void {
    this.assertUsable();
    if (conversationId !== null && this.findConversation(conversationId) === null) {
      throw new ConversationControllerError(
        "invalidConversation",
        `No existe la conversación ${conversationId}.`,
      );
    }
    // Un turno en vuelo NO cambia de dueño al navegar: sigue atado a su
    // conversación y conserva sus eventos.
    this.activeConversationIdValue = conversationId;
    this.emit();
  }

  /** Borrado solo si no hay turno activo en esa conversación. */
  deleteConversation(conversationId: string): void {
    this.assertUsable();
    if (this.turnReservations.get(conversationId) === "reconciliation") {
      // El histórico de esta conversación se está cerrando contra el almacén:
      // borrarla ahora dejaría escrituras cuyo destino ya no existe.
      throw new ConversationControllerError(
        "reconciliationActive",
        "No se puede borrar una conversación mientras se reconcilia su histórico.",
      );
    }
    if (
      this.pendingStartConversationId === conversationId ||
      (this.active !== null && this.active.conversationId === conversationId)
    ) {
      throw new ConversationControllerError(
        "inferenceActive",
        "No se puede borrar una conversación con inferencia en curso.",
      );
    }
    const index = this.conversationsValue.findIndex((c) => c.id === conversationId);
    if (index === -1) return;
    const removed = this.conversationsValue[index];
    this.conversationsValue = this.conversationsValue.filter((c) => c.id !== conversationId);
    this.bumpConversationEpoch(conversationId);
    if (this.activeConversationIdValue === conversationId) {
      this.activeConversationIdValue =
        this.conversationsValue.length > 0 ? this.conversationsValue[0].id : null;
    }
    // Liberar el estado de persistencia de los mensajes borrados (memoria
    // acotada; las colas en vuelo siguen vivas por su propia referencia).
    for (const message of removed.messages) {
      this.messageStates.delete(message.id);
    }
    // El borrado local deja de ser dueño de esas filas: si había una escritura
    // terminal en vuelo, ya no hay mensaje propio que pueda cerrarse (la cola
    // lo declarará al ejecutarse, `findAssistantMessage` responde `null`), y
    // su contador no puede seguir excluyendo el id (C.1, A).
    this.pendingTerminalWrites.delete(conversationId);
    const deleteConflict = this.idConflicts.get(conversationId);
    // Confirmación LEÍDA antes de borrar el estado local: después del `emit`
    // ya no hay registro que consultar, y la cola se ejecuta más tarde.
    const wasPersisted = removed.persisted === true;
    // La creación en vuelo, capturada AQUÍ (síncrono): la cola puede tardar en
    // ejecutar y el registro transitorio de `conversationCreates` se limpia al
    // resolver. Es la única manera de esperar un desenlace que se desconoce.
    const inflightCreate = this.conversationCreates.get(conversationId);
    // Ciclo de vida (2.1E.3B.6.4-B.1): desde este instante y hasta que el
    // almacén confirme el borrado (o la cola descarte el intento), la
    // conversación está MUERTA para la hidratación: ni una lectura nueva la
    // toca ni una respuesta antigua puede restaurarla.
    this.pendingDeletes.add(conversationId);
    this.persistedTitles.delete(conversationId);
    this.idConflicts.delete(conversationId);
    this.emit();
    if (this.storage !== null) {
      if (deleteConflict !== undefined) {
        // La fila del almacén con ese id NO es nuestra: borrarla sería borrar
        // la conversación de otra sesión. Se elimina solo la copia local y el
        // conflicto de identidad queda declarado.
        this.reportStorageFailure({
          operation: "deleteConversation",
          conversationId,
          messageId: null,
          error: deleteConflict,
        });
        // No hay escritura que esperar: el ciclo local ya terminó.
        this.pendingDeletes.delete(conversationId);
      } else {
        // Borrado en el almacén DESPUÉS del estado local (orden declarado): si
        // la operación IPC falla, la conversación ya no existe en memoria pero
        // puede seguir en el almacén hasta la reconciliación de 3B.6.4. El
        // fallo queda declarado; el store es idempotente en el borrado. Con la
        // identidad SIN confirmar (create pendiente, transitorio o ambiguo)
        // NO se borra: puede haber una fila ajena con ese id.
        this.enqueueConversationWrite(conversationId, "deleteConversation", () =>
          this.confirmConversationIdentity(conversationId, inflightCreate, wasPersisted).then(
            (confirmation) => {
              if (!confirmation.confirmed) {
                this.reportStorageFailure({
                  operation: "deleteConversation",
                  conversationId,
                  messageId: null,
                  error: confirmation.error ?? identityUnconfirmedError(conversationId),
                });
                return false;
              }
              return this.storage!.deleteConversation(conversationId);
            },
          ),
        ).catch(() => {
          // Declarado por enqueueConversationWrite; nadie espera aquí.
        }).then(() => {
          // El almacén devolvió su veredicto (o el intento se descartó): el
          // ciclo del borrado terminó. Solo entonces la hidratación puede
          // volver a ocuparse del id si el usuario lo pide explícitamente.
          this.pendingDeletes.delete(conversationId);
        });
      }
    } else {
      // Modo memoria: no hay confirmación del almacén que esperar.
      this.pendingDeletes.delete(conversationId);
    }
  }

  /** Enseña otra rama de una conversación, ya puesta a la vista en la base (T8,
   *  fase 1c). Los mensajes que ya estaban en memoria siguen siendo los suyos:
   *  saben más que los leídos. Devuelve `false`, sin tocar nada, si no se puede
   *  enseñar: hay una respuesta en marcha o alguna quedó a medias. */
  showBranch(branch: HydratedConversationDto): boolean {
    this.assertUsable();
    const conversation = this.findConversation(branch.id);
    if (conversation === null || this.hasActiveTurnFor(branch.id)) return false;
    const known = new Map(conversation.messages.map((message) => [message.id, message]));
    const messages: ChatMessageDto[] = [];
    for (const message of branch.messages) {
      const mine = known.get(message.id);
      if (message.role === "user") {
        messages.push({ ...message });
      } else if (mine !== undefined) {
        messages.push(mine);
      } else if (message.phase === null || !isTerminalPhase(message.phase)) {
        return false;
      } else {
        messages.push({ ...message, phase: message.phase });
      }
    }
    for (const { id } of messages) {
      if (!this.isLocallyIssuedId(id)) this.hydratedIds.set(id, branch.id);
    }
    this.replaceConversation(branch.id, ({ hiddenMessages: _before, summaries: _old, ...rest }) => ({
      ...rest,
      messages,
      ...(branch.summaries === undefined ? {} : { summaries: branch.summaries }),
      ...(branch.hiddenMessages === undefined ? {} : { hiddenMessages: branch.hiddenMessages }),
    }));
    this.emit();
    return true;
  }

  /** Instrucciones de una conversación, ya guardadas en la base: viajan desde
   *  la siguiente pregunta. `null` = ninguna. */
  setInstructions(conversationId: string, system: string | null): void {
    this.assertUsable();
    if (this.findConversation(conversationId) === null) return;
    this.replaceConversation(conversationId, (c) => ({ ...c, system }));
    this.emit();
  }

  renameConversation(conversationId: string, title: string): void {
    this.assertUsable();
    const trimmed = title.trim();
    const conversation = this.findConversation(conversationId);
    if (trimmed.length === 0 || conversation === null) return;
    if (conversation.title !== trimmed) {
      this.replaceConversation(conversationId, (c) => ({ ...c, title: trimmed }));
      this.emit();
    }
    // Un título local idéntico puede seguir sin confirmarse si falló el
    // rename anterior. La cola compara contra el título CONFIRMADO, no
    // contra el estado de memoria, y permite un nuevo intento explícito.
    this.persistTitleIfDiverged(conversationId);
  }

  /* ─────────────── Hidratación (2.1E.3B.6.4-B, T3) ─────────────── */

  /** Existe la conversación en la historia viva (sin exponer el objeto). */
  hasConversation(conversationId: string): boolean {
    return this.findConversation(conversationId) !== null;
  }

  /**
   * Epoch de vida del id (create/adopt/borrar). La hidratación lo captura
   * antes de leer el almacén y solo adopta si sigue igual. `0` = sin eventos
   * registrados.
   */
  conversationEpoch(conversationId: string): number {
    return this.conversationEpochs.get(conversationId) ?? 0;
  }

  /**
   * Reserva identidades recuperadas del almacén (conversación admitida y sus
   * mensajes) frente al generador propio, tanto para conversaciones adoptadas
   * como para las admitidas pero retenidas (candidatas de reconciliación), que
   * nunca entran a la historia pero cuyas identidades no pueden volver a
   * emitirse (2.1E.3B.6.4-B, T3).
   *
   * La reserva es **atómica y validada** (2.1E.3B.6.4-B.1): si el id de la
   * conversación o CUALQUIERA de sus mensajes ya es conocido —emitido por esta
   * instancia (aunque la conversación se haya borrado), en conflicto, o
   * reservado por la lectura de OTRA conversación— se rechaza ENTERA y no
   * queda ningún registro parcial. Así una fila histórica que reutiliza un id
   * ajeno no puede quedar «retenida» creyendo identidades que no son suyas.
   * Las identidades que YA reservó esta misma conversación sí se aceptan
   * (relectura de la misma fila). Devuelve `false` al rechazar.
   */
  registerHydratedIds(conversationId: string, messageIds: readonly string[]): boolean {
    if (this.isDisposed) return false;
    for (const id of [conversationId, ...messageIds]) {
      const owner = this.hydratedIds.get(id);
      if (owner !== undefined && owner !== conversationId) return false;
      if (this.isLocallyIssuedId(id)) return false;
    }
    this.hydratedIds.set(conversationId, conversationId);
    for (const messageId of messageIds) {
      this.hydratedIds.set(messageId, conversationId);
    }
    return true;
  }

  /**
   * ¿El id pertenece a un registro local de esta instancia (emitido por el
   * generador o marcado por un conflicto de identidad con una fila ajena)?
   * Un id propio no puede adoptarse nunca del almacén, ni como conversación
   * ni como mensaje.
   */
  private isLocallyIssuedId(id: string): boolean {
    return this.issuedIds.has(id) || this.idConflicts.has(id);
  }

  /** ¿El id (de conversación o de mensaje) es propio de esta instancia o ya
   *  fue reservado desde el almacén por una lectura? */
  hasKnownIdentity(id: string): boolean {
    return this.isLocallyIssuedId(id) || this.hydratedIds.has(id);
  }

  /** ¿Qué conversación de esta instancia conoce esta identidad? Los ids que la
   *  propia instancia emitió (conversación o mensaje, aunque la conversación ya
   *  se haya borrado) se responden con el propio id, y los que reservó una
   *  lectura del almacén con la conversación que los reservó. `null` = ninguna
   *  la conoce. El reconciliador del histórico la usa para NO tocar jamás una
   *  fila cuyo id es propio de esta instancia (2.1E.3B.6.4B.6.4B.6.4-C.1, B). */
  identityOwnerOf(id: string): string | null {
    const fromHydrated = this.hydratedIds.get(id);
    if (fromHydrated !== undefined) return fromHydrated;
    if (this.isLocallyIssuedId(id)) return id;
    return null;
  }

  /** ¿Este id —conversación o mensaje— fue emitido por esta instancia o
   *  marcado por un conflicto de identidad? Un id propio —vivo, de una
   *  conversación ya borrada, o en conflicto— jamás es histórico ajeno
   *  (2.1E.3B.6.4B.6.4B.6.4-C.1, B). Se distingue de `identityOwnerOf` porque
   *  una identidad retenida por el hidratador TAMBIÉN responde `identityOwnerOf`
   *  y sí es reconciliable cuando pertenece a la conversación objetivo. */
  isIdentityLocallyIssued(id: string): boolean {
    return this.isLocallyIssuedId(id);
  }

  /**
   * ¿Esta instancia emitió alguna identidad de esta conversación (su id, o el
   * id de uno de sus mensajes, viva o ya borrada)? Lo que esta sesión creó
   * es propio, no histórico: ni una lectura ni un listado pueden convertirlo
   * en una fila recuperable (2.1E.3B.6.4-B.1).
   */
  conversationOwnsIdentity(conversationId: string): boolean {
    return (
      this.issuedIds.has(conversationId) ||
      this.idConflicts.has(conversationId) ||
      this.conversationCreates.has(conversationId) ||
      this.persistedTitles.has(conversationId)
    );
  }

  /**
   * ¿Hay un borrado de esta conversación en curso cuya confirmación aún no
   * volvió del almacén? Mientras lo haya la conversación está muerta para la
   * hidratación: no se lee ni se restaura (2.1E.3B.6.4-B.1).
   */
  isConversationDeletePending(conversationId: string): boolean {
    return this.pendingDeletes.has(conversationId);
  }

  /* ─────────────── Exclusividad de la conversación objetivo (2.1E.3B.6.4-C) ─────────────── */

  /**
   * ¿Algo de ESTA instancia está escribiendo en la historia de esta
   * conversación: un turno en arranque, un turno en vuelo, una escritura
   * terminal de esta instancia aún sin veredicto del almacén, o una
   * reconciliación del histórico? Es la única exclusividad que puede
   * comprobarse desde aquí; NO prueba la ausencia de otros procesos (ver
   * `docs/ARCHITECTURE.md`, limitación pre-T0 declarada).
   *
   * Las escrituras terminales pendientes cuentan (2.1E.3B.6.4B.6.4B.6.4-C.1,
   * A): `applyTerminal` libera `active` en cuanto el terminal se aplica en
   * memoria, pero el `finishMessage` encolado todavía no ha devuelto; mientras
   * ese tramo dura, el estado del mensaje lo conoce el terminal de ESTA
   * instancia y la reconciliación no puede afirmar un cierre sobre él.
   */
  hasActiveTurnFor(conversationId: string): boolean {
    return (
      this.turnReservations.has(conversationId) ||
      this.pendingStartConversationId === conversationId ||
      (this.active !== null && this.active.conversationId === conversationId) ||
      (this.pendingTerminalWrites.get(conversationId) ?? 0) > 0
    );
  }

  /**
   * Reserva la conversación para una operación externa (la reconciliación del
   * histórico). Rechaza si ya hay algo escribiendo en ella. La reserva se toma
   * de forma síncrona, antes de cualquier `await`, igual que el arranque de un
   * turno: dos intentos concurrentes no pueden colarse los dos.
   */
  beginTurn(conversationId: string): void {
    this.assertUsable();
    this.reserveTurn(conversationId, "reconciliation");
  }

  /** Libera una reserva de reconciliación. Una reserva ajena nunca se toca. */
  endTurn(conversationId: string): void {
    this.releaseTurn(conversationId, "reconciliation");
  }

  private reserveTurn(conversationId: string, owner: TurnReservationOwner): void {
    if (this.hasActiveTurnFor(conversationId)) {
      throw new ConversationControllerError(
        this.turnReservations.get(conversationId) === "reconciliation"
          ? "reconciliationActive"
          : "inferenceActive",
        this.turnReservations.get(conversationId) === "reconciliation"
          ? "Hay una reconciliación del histórico en curso en esta conversación."
          : "Ya hay una operación en curso en esta conversación.",
      );
    }
    this.turnReservations.set(conversationId, owner);
  }

  private releaseTurn(conversationId: string, owner: TurnReservationOwner): void {
    if (this.turnReservations.get(conversationId) === owner) {
      this.turnReservations.delete(conversationId);
    }
  }

  /**
   * Admite una conversación del almacén ya mapeada y admitida
   * (`admitHydratedConversation`, decisión 40) en la historia viva. Es la
   * ÚNICA puerta de entrada de datos del almacén a la memoria; el que la
   * llama (`ConversationHydrator`) es quien decide además seleccionar.
   *
   * Garantías:
   * - NO toca el almacén: la hidratación es de solo lectura.
   * - `expectedEpoch` distinto del actual ⇒ `stale`: la vida local del id
   *   cambió durante la lectura (p. ej. borrado); la respuesta tardía se
   *   descarta, jamás resucita ni reordena.
   * - Un id local propio (`issuedIds`: conversación o cualquier mensaje) ya
   *   ocupado ⇒ `conflict`: nunca se sobrescribe un registro local, puede
   *   ser más reciente que la fila leída.
   * - Un asistente con estado ausente o no terminal ⇒ `invalid`: esos
   *   registros son candidatos de reconciliación (T4); presentarlos sería
   *   fingir una inferencia viva o inventar un estado terminal.
   * - Convertida la lista, la conversación se AÑADE al final del orden local
   *   (el orden del listado es otra cosa, y los turnos activos del usuario no
   *   se desplazan). El título no se re-derive: es el leído, tal cual.
   * - Tras `dispose()` devuelve `disposed` y no publica.
   */
  adoptHydratedConversation(
    conversation: HydratedConversationDto,
    expectedEpoch: number,
  ): HydrationAdoptionOutcome {
    if (this.isDisposed) return "disposed";
    if (this.conversationEpoch(conversation.id) !== expectedEpoch) return "stale";
    const existing = this.findConversation(conversation.id);
    if (existing !== null) {
      if (this.hydratedIds.has(conversation.id)) return "alreadyAdopted";
      return "conflict";
    }
    if (this.isLocallyIssuedId(conversation.id) || this.conversationCreates.has(conversation.id)) {
      return "conflict";
    }
    const liveMessages: ChatMessageDto[] = [];
    for (const message of conversation.messages) {
      // Un id de mensaje es ajeno si es propio de esta instancia o si lo
      // reservó OTRA conversación del almacén; los que esta MISMA conversación
      // reservó en una lectura anterior son suyos y no son colisión
      // (2.1E.3B.6.4-B.1: la relectura de una fila retenida puede admitirse).
      const owner = this.hydratedIds.get(message.id);
      if (
        this.isLocallyIssuedId(message.id) ||
        (owner !== undefined && owner !== conversation.id)
      ) {
        return "conflict";
      }
      if (message.role === "user") {
        liveMessages.push({ ...message });
        continue;
      }
      const phase = message.phase;
      if (phase === null || !isTerminalPhase(phase)) return "invalid";
      liveMessages.push({
        ...message,
        phase,
        // Perfil no registrado en la fila: se conserva `null` (declarado),
        // nunca un id inventado ni el perfil que esté activo ahora.
      });
    }
    this.hydratedIds.set(conversation.id, conversation.id);
    for (const message of conversation.messages) {
      this.hydratedIds.set(message.id, conversation.id);
    }
    this.conversationsValue = [
      ...this.conversationsValue,
      {
        id: conversation.id,
        title: conversation.title,
        system: conversation.system,
        messages: liveMessages,
        createdAtMs: conversation.createdAtMs,
        updatedAtMs: conversation.updatedAtMs,
        // Confirmado POR LECTURA: la fila existe en el almacén (decisión 39),
        // no por un `create` de esta instancia.
        persisted: true,
        ...(conversation.hiddenMessages === undefined
          ? {}
          : { hiddenMessages: conversation.hiddenMessages }),
        ...(conversation.summaries === undefined ? {} : { summaries: conversation.summaries }),
      },
    ];
    // El título leído está CONFIRMADO por lectura: es el que tiene la fila.
    // Registrarlo evita que pedir el MISMO título provoque un `rename`
    // redundante (2.1E.3B.6.4-B.1); la divergencia se mide contra el título
    // confirmado, no contra el estado de memoria.
    this.persistedTitles.set(conversation.id, conversation.title);
    this.bumpConversationEpoch(conversation.id);
    this.emit();
    return "adopted";
  }

  /* ─────────────── Envío ─────────────── */

  /**
   * Añade el mensaje del usuario, abre el turno asistente (fase
   * `submitting`) y lanza `basalt_chat_send`. No espera al caller para
   * procesar eventos: el turno vive en el estado desde el primer instante.
   * Rechaza `inferenceActive` si ya hay un arranque reservado o una inferencia en vuelo.
   */
  async sendMessage(input: {
    conversationId?: string;
    text: string;
    /** Título que toma la conversación con su PRIMER mensaje (T6, fase 5: lo
     *  decide quien envía, para no pisar uno puesto a mano). Sin él, el
     *  comienzo del mensaje. */
    title?: string;
    /** Cuánto se le pide que piense; sin él, lo normal. */
    thinking?: ThinkingDto | null;
    /** Las habilidades que se llaman en esta pregunta, y las que se encendieron
     *  antes de que existiera la conversación (T9, fase 1b). */
    skills?: TurnSkillsDto;
    /** La aplicación que se elige para esta pregunta, y las que se encendieron antes de
     *  que existiera la conversación (T9, fase 2c). */
    apps?: TurnAppsDto;
    /** Los archivos que ya ha leído Rust (T13). Con alguno, el texto puede faltar. */
    files?: readonly AttachmentDto[];
    /** Es otra versión de esta pregunta (T8, fase 1c): nace del mismo punto, y
     *  lo que había desde ahí se queda en la suya. Si el envío se rechaza, la
     *  conversación sigue como estaba y el motivo se lanza. */
    replaces?: string;
  }): Promise<void> {
    this.assertUsable();
    const text = input.text.trim();
    const files = input.files ?? [];
    if (text.length === 0 && files.length === 0) {
      throw new ConversationControllerError("invalidRequest", "El mensaje está vacío.");
    }
    if (this.active !== null || this.pendingStartConversationId !== null) {
      throw new ConversationControllerError(
        "inferenceActive",
        "Ya hay una inferencia en curso; espera a que termine o cancélela.",
      );
    }
    if (this.profileIdValue === null) {
      throw new ConversationControllerError(
        "invalidProfile",
        "No hay perfil gestionado seleccionado para enviar.",
      );
    }
    // Perfil del turno, capturado tras la comprobación: un turno vivo NUNCA
    // tiene perfil desconocido (el `null` del tipo es de los mensajes
    // hidratados, 2.1E.3B.6.4-B/T3).
    const profileId = this.profileIdValue;
    const conversationId = input.conversationId ?? this.activeConversationIdValue;
    // Exclusividad de la conversación objetivo (2.1E.3B.6.4-C, T4): si el
    // histórico de esta conversación se está cerrando contra el almacén, el
    // turno NO se inicia. Se comprueba aquí, antes de generar ids, para no
    // quemar identificadores de un turno que nunca llega a existir.
    if (conversationId !== null && this.turnReservations.get(conversationId) === "reconciliation") {
      throw new ConversationControllerError(
        "reconciliationActive",
        "Hay una reconciliación del histórico en curso en esta conversación.",
      );
    }
    // Puerta de la historia (2.1E.3B.6.4-B, T3): si el id tiene estado de
    // recuperación declarado y NO es utilizable (no hidratada, lectura en
    // curso, registro ausente, admisión rechazada, candidatos de
    // reconciliación o lectura fallida), el turno NO se inicia y se declara
    // el motivo EXACTO. Se comprueba antes de tocar nada: ni ids nuevos, ni
    // mensajes, ni el almacén, ni el motor.
    if (conversationId !== null && this.historyGate !== null) {
      const verdict = this.historyGate(conversationId);
      if (verdict !== null) {
        throw new ConversationControllerError(verdict.code, verdict.message);
      }
    }
    const conversation =
      conversationId !== null ? this.findConversation(conversationId) : null;
    if (conversation === null) {
      throw new ConversationControllerError(
        "invalidConversation",
        "No hay una conversación válida para el envío.",
      );
    }

    const previous = conversation;
    const at =
      input.replaces === undefined
        ? conversation.messages.length
        : conversation.messages.findIndex(({ id }) => id === input.replaces);
    const replaced = conversation.messages[at];
    if (at === -1 || (replaced !== undefined && replaced.role !== "user")) {
      throw new ConversationControllerError(
        "invalidRequest",
        "La pregunta que se quiere repetir no está a la vista.",
      );
    }
    const kept = conversation.messages.slice(0, at);
    const saved = (message: ChatMessageDto): boolean => !this.unsavedIds.has(message.id);
    const hiddenMessages =
      (conversation.hiddenMessages ?? 0) + conversation.messages.slice(at).filter(saved).length;

    const now = this.now();
    const userId = this.newId();
    const userMessage: UserMessageDto = {
      id: userId,
      role: "user",
      content: text,
      createdAtMs: now,
      ...(replaced?.role === "user" && saved(replaced)
        ? { versions: [...(replaced.versions ?? [replaced.id]), userId] }
        : {}),
      ...(files.length === 0 ? {} : { files }),
    };
    const assistantMessage: AssistantMessageDto = {
      id: this.newId(),
      role: "assistant",
      content: "",
      reasoningContent: null,
      createdAtMs: now,
      requestId: null,
      profileId,
      phase: "submitting",
      meta: null,
      finishReason: null,
      usage: null,
      timings: null,
      error: null,
      thinking: input.thinking ?? null,
      ...(input.apps?.call == null ? {} : { calledApp: input.apps.call }),
      clientStartedAtMs: now,
      clientEndedAtMs: null,
      cancelUncertain: false,
      eventsDropped: false,
      deltaCount: 0,
    };

    // Reservar ANTES de cualquier await. No se publica un turno falso
    // ni se permite otro envío mientras el almacenamiento confirma el inicio.
    // Misma exclusividad que usa la reconciliación del histórico (2.1E.3B.6.4-C):
    // ninguna de las dos escribe sobre la conversación de la otra.
    let turn: ActiveTurn;
    this.reserveTurn(conversation.id, "inference");
    if (this.storage !== null) this.pendingStartConversationId = conversation.id;
    try {
      if (this.storage !== null) {
        // Título provisional aplicado ANTES de persistir para que el `create`
        // nazca con él si la conversación todavía no existe en el almacén
        // (metadato: el fracaso posterior del gate deja un título local sobre
        // una conversación no persistida, que es exactamente el estado real).
        if (conversation.messages.length === 0) {
          const derivedTitle = input.title ?? titleFromQuestion(text, files);
          this.replaceConversation(conversation.id, (c) => ({ ...c, title: derivedTitle }));
        }
        // ── Bloque B: la persistencia REQUIRED va antes de añadir mensajes a
        // la memoria y antes de llamar al motor. Cualquier fallo deja los
        // mensajes fuera de la memoria y rechaza con `storageFailed` (el
        // detalle tipado está en snapshot.persistence.lastFailure). El orden
        // fijo es: conversación (si falta) → append usuario → append
        // asistente. Sin este orden el store rechazaría el append por FK o
        // aceptaría un turno huérfano. Las operaciones separadas NO son una
        // transacción: si el append del asistente falla, el usuario puede
        // quedar persistido sin turno; se declara y 3B.6.4 reconcilia (aquí no
        // hay hidratación).
        try {
          await this.persistTurnStart(conversation.id, userMessage, assistantMessage);
        } catch (rejection) {
          const error = asStorageError(rejection);
          // Un conflicto de identidad se declara como tal: no es algo que un
          // reintento pueda arreglar. Cada conflicto nombra su clave real: el
          // de MENSAJE es un conflicto de ESE mensaje, no de la conversación,
          // y no puede presentar la fila propia como ajena (2.1E.3B.6.4-A.1, C).
          if (isIdentityConflictCode(error.code)) {
            throw new ConversationControllerError(
              "storageIdConflict",
              isConversationConflictCode(error.code)
                ? `El identificador de la conversación ya existe en el almacén ` +
                    `(${error.code}): ${error.message}`
                : `El identificador de un mensaje ya existe en el almacén ` +
                    `(${error.code}): ${error.message}. La conversación propia no se ` +
                    "adopta como ajena y el envío no se inició.",
            );
          }
          throw new ConversationControllerError(
            "storageFailed",
            `La persistencia inicial falló y el envío no se inició: ${error.message}`,
          );
        }
        // La conversación ya está en el almacén (gate superado): si el título
        // local divergió del persistido (creación previa con título antiguo, o
        // rename anterior), la cola de la conversación propaga el cambio.
        // Una liberación del controlador durante el gate no inicia el motor.
        // Las escrituras ya realizadas siguen sujetas a la reconciliación.
        this.assertUsable();
        this.persistTitleIfDiverged(conversation.id);
      }

      this.replaceConversation(conversation.id, (c) => ({
        ...c,
        // Título provisional: el primer mensaje, si la conversación estaba vacía.
        title: c.messages.length === 0 ? (input.title ?? titleFromQuestion(text, files)) : c.title,
        messages: [...kept, userMessage, assistantMessage],
        updatedAtMs: now,
        ...(hiddenMessages === 0 ? {} : { hiddenMessages }),
      }));

      turn = {
        conversationId: conversation.id,
        messageId: assistantMessage.id,
        requestId: null,
        profileId,
        generationAtSend: this.supervisorGenerationValue,
        phase: "submitting",
        lastAppliedIndex: 0,
        preAckBuffer: [],
        bufferOverflow: false,
        cancelRequested: false,
        cancelSent: false,
        terminalApplied: false,
      };
      // Costura T0.I4: el observador opcional recibe el contexto EXACTO del
      // turno antes de activarlo y de enviarlo al transporte. Si lanza, el
      // `finally` libera la reserva y el envío rechaza sin turno activo
      // (el observador debe ser total: ver `TurnStartContext`).
      if (this.turnStartObserver !== null) {
        this.turnStartObserver({
          conversationId: conversation.id,
          userMessage,
          assistantMessage,
          follows: kept.filter(saved).pop()?.id ?? null,
        });
      }
      this.active = turn;
    } finally {
      // Éxito: `active` ya protege el turno. Fallo: se permite un nuevo envío.
      this.pendingStartConversationId = null;
      this.releaseTurn(conversation.id, "inference");
    }
    this.emit();

    // Historial del contrato nuevo (3B.4.1): `buildRequestHistory` se calcula
    // tras añadir el turno actual, así que YA termina en el `user` recién
    // escrito (exactamente una vez). El `system` de la conversación, si la
    // hay, encabeza la lista. Aquí no se recorta nada: lo que no quepa en el
    // contexto lo quita Rust, que contesta desde qué mensaje ha enviado.
    const messages: ChatMessageInputDto[] = [];
    const system = conversation.system?.trim();
    if (system !== undefined && system.length > 0) {
      messages.push({ role: "system", content: system });
    }
    messages.push(...this.requestMessages(conversation.id, userMessage.id));

    let settled = false;
    try {
      const rawAck = await this.transport.send({
        profileId: turn.profileId,
        messages,
        stream: true,
        model: this.selectedModelValue,
        ...(input.thinking == null ? {} : { thinking: input.thinking }),
        ...(input.skills === undefined ? {} : { skills: input.skills }),
        ...(input.apps === undefined ? {} : { apps: input.apps }),
        ...(files.length === 0 ? {} : { attachments: files.map(({ id }) => id) }),
      });
      const context = contextReportOf(rawAck);
      if (context !== null) this.patchMessage(turn, (message) => ({ ...message, context }));
      if (this.active !== turn || turn.terminalApplied) {
        // El turno ya fue cerrado o reemplazado por eventos pre-ack u otra
        // vía: el ack se descarta, no hay doble estado.
        if (this.active === turn && turn.terminalApplied) this.discardUnattributed();
        settled = true;
        if (this.active === turn) this.active = null;
        this.emit();
        return;
      }
      if (!isChatSendAck(rawAck)) {
        this.failTurn(turn, {
          code: "ipcRejected",
          message: "Respuesta de envío no reconocida (sin requestId).",
        });
        settled = true;
        return;
      }
      this.confirmRequestId(turn, rawAck.requestId);
      settled = true;
    } catch (rejection) {
      // Se rechaza antes de guardar nada.
      this.unsavedIds.add(userMessage.id).add(assistantMessage.id);
      const error = asChatIpcError(rejection) ?? {
        code: "ipcRejected",
        message: "El envío fue rechazado por el puente IPC.",
      };
      /** No llegó a empezar y se puede arreglar antes de volver a enviarla. */
      const unstarted =
        input.replaces !== undefined ||
        isSkillProblem(error.code) ||
        isAppProblem(error.code) ||
        isAttachmentProblem(error.code);
      const giveBack = (): never => {
        // Vuelve lo que se veía.
        this.replaceConversation(previous.id, () => previous);
        this.emit();
        throw new ConversationControllerError(error.code, error.message);
      };
      if (this.active !== turn) {
        settled = true;
        if (unstarted) giveBack();
        return;
      }
      // El turno puede haber recibido eventos útiles antes del rechazo
      // (p. ej. started+delta y luego un fallo de lectura): el buffer pre-ack
      // se aplica primero para NO perder el parcial; luego se cierra de forma
      // defensiva. Nunca se descarta el turno.
      this.flushAttributedBuffer(turn);
      this.failTurn(turn, error);
      if (unstarted) giveBack();
    } finally {
      if (!settled && !turn.terminalApplied && this.active === turn) {
        this.flushAttributedBuffer(turn);
        this.failTurn(turn, {
          code: "ipcRejected",
          message: "El envío terminó sin ack ni eventos.",
        });
      }
    }
  }

  /* ─────────────── Cancelación ─────────────── */

  /**
   * Cancelación LOCAL de la única petición en vuelo. No toca el motor ni el
   * supervisor. El turno NO se libera: solo el evento terminal del canal lo
   * cierra. Repetida = idempotente (un solo invoke).
   */
  cancelActive(): void {
    this.assertUsable();
    const turn = this.active;
    if (turn === null || turn.terminalApplied) return;
    if (turn.phase !== "cancelling") {
      turn.phase = "cancelling";
      this.patchMessage(turn, (message) => ({ ...message, phase: "cancelling" }));
    }
    turn.cancelRequested = true;
    // Cierre de la ventana de progreso: el parcial acumulado hasta aquí se
    // encola AHORA (la escritura terminal llegará con el evento del canal,
    // quizá tarde o nunca si el motor calla). Así no se pierde contenido al
    // cancelar aunque el terminal tarde en producirse.
    this.flushProgress(turn, true);
    this.emit();
    if (turn.requestId !== null) {
      void this.performCancel(turn);
    }
    // Sin requestId aún: performCancel se lanzará al confirmar el ack.
  }

  /** `requestUnknown` deja la situación incierta: no se libera el turno. */
  private async performCancel(turn: ActiveTurn): Promise<void> {
    const requestId = turn.requestId;
    if (requestId === null || turn.cancelSent || turn.terminalApplied) return;
    turn.cancelSent = true;
    try {
      const raw = await this.transport.cancel(requestId);
      if (!isChatCancelResult(raw) || raw.requestId !== requestId) {
        // Respuesta ajena o de forma inesperada: situación incierta, el turno
        // queda a merced del evento terminal (o de la desconexión).
        if (this.active === turn) {
          this.patchMessage(turn, (message) => ({ ...message, cancelUncertain: true }));
          this.emit();
        }
        return;
      }
      // `cancelled` = cierre local ordenado (el motor no confirma).
      // `alreadyCompleted` = el terminal llegará (o ya se aplicó): no se
      // inventa «completado» aquí.
    } catch (rejection) {
      if (this.active !== turn || turn.terminalApplied) return;
      const error = asChatIpcError(rejection);
      if (error?.code === "requestUnknown") {
        this.patchMessage(turn, (message) => ({ ...message, cancelUncertain: true }));
        this.emit();
      } else if (error !== null) {
        this.patchMessage(turn, (message) => ({ ...message, error: message.error ?? error }));
        this.emit();
      }
    }
  }

  /* ─────────────── Ciclo de vida del motor ─────────────── */

  /**
   * Reacciona al estado del supervisor: motor parado o cambio de generación
   * cierran el turno en vuelo como `disconnected` (el contenido parcial se
   * conserva). Un motor disponible no significa inferencia activa: aquí solo
   * se observa, nunca se lanza nada.
   */
  handleSupervisorStatus(status: SupervisorStatusDto): void {
    if (this.isDisposed) return;
    const generationChanged = this.supervisorGenerationValue !== status.generation;
    this.supervisorGenerationValue = status.generation;
    if (generationChanged) {
      // Otra generación puede servir otra lista de modelos: la elección
      // anterior deja de estar justificada (2.1E.3B.5.1).
      this.selectedModelValue = null;
    } else if (!status.active) {
      // Motor parado sin cambio observable de generación: tampoco hay ya
      // servicio donde enviar esa elección.
      this.selectedModelValue = null;
    }
    const turn = this.active;
    if (turn !== null && !turn.terminalApplied) {
      if (!status.active) {
        this.applyTerminal(turn, "disconnected", {
          code: "engineStopped",
          message: "El servicio gestionado se detuvo con la inferencia en curso.",
        });
      } else if (
        turn.generationAtSend !== null &&
        status.generation !== turn.generationAtSend
      ) {
        this.applyTerminal(turn, "disconnected", {
          code: "generationChanged",
          message:
            "El servicio gestionado cambió de generación con la inferencia en curso.",
        });
      } else if (generationChanged) {
        this.emit();
      }
    } else if (generationChanged) {
      this.emit();
    }
  }

  /* ─────────────── Correlación de eventos ─────────────── */

  private handleRawEvent(raw: unknown): void {
    if (this.isDisposed) return;
    if (!isInferenceEvent(raw)) {
      // Forma inesperada: se declara y descarta, nunca se interpreta.
      this.discardUnattributed();
      this.emit();
      return;
    }
    const event = raw;
    const turn = this.active;
    if (turn === null || turn.terminalApplied) {
      // Sin turno en vuelo (o ya cerrado): evento tardío o ajeno.
      this.discardUnattributed();
      this.emit();
      return;
    }

    if (turn.requestId === null) {
      // PRE-ACK: `started` puede emitirse antes de que `basalt_chat_send`
      // resuelva. El backend sostiene UNA sola inferencia, así que el único
      // origen posible es el turno en vuelo; se atribuye y se bufferiza para
      // conservarlo todo aunque el ack llegara tarde.
      if (this.isKnownFinished(event.requestId)) {
        this.discardUnattributed();
        this.emit();
        return;
      }
      if (isTerminalEventType(event.type)) {
        // Un terminal pre-ack se aplica YA (con lo bufferizado delante, en
        // orden): ningún evento terminal se pierde esperando al ack.
        turn.requestId = event.requestId;
        this.flushPreAckBuffer(turn);
        this.applyEvent(turn, event);
        return;
      }
      if (turn.preAckBuffer.length >= MAX_PRE_ACK_EVENTS) {
        // Memoria acotada: se descarta el exceso y se declara en el mensaje.
        turn.bufferOverflow = true;
        this.discardUnattributed();
        this.emit();
        return;
      }
      turn.preAckBuffer.push(event);
      return; // Bufferizar no cambia el snapshot observable.
    }

    if (event.requestId !== turn.requestId) {
      // requestId ajeno (de otra petición o de una conversación nueva): se
      // rechaza sin tocar nada.
      this.discardUnattributed();
      this.emit();
      return;
    }
    this.applyEvent(turn, event);
  }

  /** Aplica el buffer pre-ack en orden, solo si pertenece al turno. */
  private flushPreAckBuffer(turn: ActiveTurn): void {
    const buffered = turn.preAckBuffer;
    turn.preAckBuffer = [];
    for (const event of buffered) {
      if (turn.terminalApplied) {
        this.discardUnattributed();
        continue;
      }
      if (event.requestId !== turn.requestId) {
        this.discardUnattributed();
        continue;
      }
      this.applyEvent(turn, event);
    }
  }

  /**
   * Cierre defensivo (rechazo IPC tras eventos previos): antes de fallar el
   * turno se aplica el buffer atribuyéndolo por la regla de «única petición
   * en vuelo», para conservar el parcial recibido.
   */
  private flushAttributedBuffer(turn: ActiveTurn): void {
    if (turn.requestId === null && turn.preAckBuffer.length > 0) {
      turn.requestId = turn.preAckBuffer[0].requestId;
    }
    this.flushPreAckBuffer(turn);
  }

  private confirmRequestId(turn: ActiveTurn, requestId: string): void {
    if (turn.terminalApplied) {
      // El canal ya cerró el turno (terminal pre-ack). Si el ack trae otro
      // id, el terminal se atribuyó a otra petición: imposible con el
      // backend actual (una sola activa); se declara como anomalía.
      if (turn.requestId !== null && turn.requestId !== requestId) {
        this.discardUnattributed();
      }
      this.emit();
      return;
    }
    if (turn.requestId !== null && turn.requestId !== requestId) {
      // Ack con id distinto del atribuido por un evento previo: anomalía.
      this.discardUnattributed();
      this.emit();
      return;
    }
    turn.requestId = requestId;
    this.flushPreAckBuffer(turn);
    if (turn.phase === "submitting") {
      turn.phase = "streaming";
      this.patchMessage(turn, (message) => ({ ...message, requestId, phase: "streaming" }));
    } else {
      this.patchMessage(turn, (message) => ({ ...message, requestId }));
    }
    this.emit();
    if (turn.cancelRequested) {
      // Cancelación pedida antes de conocer el requestId.
      void this.performCancel(turn);
    }
  }

  /* ─────────────── Aplicación de eventos ─────────────── */

  private applyEvent(turn: ActiveTurn, event: InferenceEventDto): void {
    switch (event.type) {
      case "started":
        if (turn.phase === "submitting") {
          turn.phase = "streaming";
          this.patchMessage(turn, (message) => ({ ...message, phase: "streaming" }));
        }
        this.emit();
        return;
      case "meta": {
        if (!this.acceptIndex(turn, event.index)) return;
        this.patchMessage(turn, (message) => ({
          ...message,
          meta: { chatId: event.chatId, model: event.model, created: event.created },
        }));
        this.emit();
        return;
      }
      case "delta": {
        if (!this.acceptIndex(turn, event.index)) return;
        const phase = turn.phase === "submitting" ? "streaming" : turn.phase;
        if (turn.phase === "submitting") turn.phase = phase;
        this.patchMessage(turn, (message) => ({
          ...message,
          phase,
          ...(message.reading == null ? {} : { reading: null }),
          content: message.content + (event.text ?? ""),
          // El razonamiento viaja SIEMPRE aparte; nunca alimenta `content` ni
          // el historial. Si el fragmento no lo trae, se conserva lo previo.
          reasoningContent:
            event.reasoningContent !== undefined
              ? (message.reasoningContent ?? "") + event.reasoningContent
              : message.reasoningContent,
          deltaCount: (message.deltaCount ?? 0) + 1,
        }));
        this.emit();
        // Persistencia: el delta cuenta para el progreso AGRUPADO; no hay
        // escritura IPC por fragmento. Si el grupo se completa, se encola.
        this.recordDirtyProgress(turn);
        return;
      }
      case "step": {
        if (!this.acceptIndex(turn, event.index)) return;
        const { step } = event;
        this.patchMessage(turn, (message) => ({
          ...message,
          reading: null,
          ...(message.writing == null ? {} : { writing: null }),
          ...(message.working == null ? {} : { working: null }),
          // Ya se ha contestado.
          ...this.answered(message),
          steps: [
            ...(message.steps ?? []).filter(({ position }) => position !== step.position),
            step,
          ].sort((a, b) => a.position - b.position),
        }));
        this.emit();
        return;
      }
      case "permission": {
        if (!this.acceptIndex(turn, event.index)) return;
        const { permission } = event;
        const askedAtMs = this.now();
        this.patchMessage(turn, (message) => ({ ...message, permission, askedAtMs }));
        this.emit();
        return;
      }
      case "writing": {
        if (!this.acceptIndex(turn, event.index)) return;
        const { tool, target, lines, tail } = event;
        this.patchMessage(turn, (message) => ({
          ...message,
          ...(message.reading == null ? {} : { reading: null }),
          writing: { tool, target, lines, tail },
        }));
        this.emit();
        return;
      }
      case "working": {
        if (!this.acceptIndex(turn, event.index)) return;
        const { working } = event;
        this.patchMessage(turn, (message) => ({ ...message, working }));
        this.emit();
        return;
      }
      case "summary":
        if (!this.acceptIndex(turn, event.index)) return;
        this.setSummary(turn.conversationId, event.summary.messageId, event.summary);
        return;
      case "change": {
        if (!this.acceptIndex(turn, event.index)) return;
        const { change } = event;
        this.patchMessage(turn, (message) => ({
          ...message,
          changes: [
            ...(message.changes ?? []).filter(({ position }) => position !== change.position),
            // Sin líneas: ha dejado el archivo como estaba.
            ...(change.hunks.length === 0 ? [] : [change]),
          ].sort((a, b) => a.position - b.position),
        }));
        this.emit();
        return;
      }
      case "reading": {
        if (!this.acceptIndex(turn, event.index)) return;
        const { processed, total } = event;
        this.patchMessage(turn, (message) => ({
          ...message,
          reading: processed < total ? { processed, total } : null,
        }));
        this.emit();
        return;
      }
      case "metrics": {
        if (!this.acceptIndex(turn, event.index)) return;
        this.patchMessage(turn, (message) => ({
          ...message,
          usage: event.usage ?? message.usage,
          timings: event.timings ?? message.timings,
        }));
        this.emit();
        return;
      }
      case "finish": {
        if (!this.acceptIndex(turn, event.index)) return;
        this.patchMessage(turn, (message) => ({ ...message, finishReason: event.reason }));
        this.emit();
        return;
      }
      case "result":
        // Modo no-streaming: el contenido completo sustituye (llega vacío en
        // streaming, así que en la práctica no ocurre). El razonamiento se
        // registra separado; `null` = el motor no lo informó.
        this.patchMessage(turn, (message) => ({
          ...message,
          content: event.content,
          reasoningContent: event.reasoningContent,
          usage: event.usage ?? message.usage,
        }));
        this.emit();
        return;
      case "completed":
        this.applyTerminal(turn, "completed");
        return;
      case "cancelled":
        this.applyTerminal(turn, "cancelled");
        return;
      case "failed":
        this.applyTerminal(turn, "failed", { code: event.code, message: event.message });
        return;
      case "disconnected":
        this.applyTerminal(turn, "disconnected", {
          code: "engineDisconnected",
          message: "La conexión con el motor se perdió durante la generación.",
        });
        return;
    }
  }

  /** Deja de esperar permiso, y apunta lo que se ha esperado. */
  private answered(message: AssistantMessageDto): Partial<AssistantMessageDto> {
    if (message.permission == null) return {};
    const waited = this.now() - (message.askedAtMs ?? this.now());
    return { permission: null, waitedMs: (message.waitedMs ?? 0) + waited };
  }

  /** Índices monótonos: duplicados y desordenados se descartan (declarado). */
  private acceptIndex(turn: ActiveTurn, index: number): boolean {
    if (index <= turn.lastAppliedIndex) {
      turn.bufferOverflow = true; // mismo flag: «se perdieron/descartaron eventos»
      this.discardUnattributed();
      this.emit();
      return false;
    }
    turn.lastAppliedIndex = index;
    return true;
  }

  /**
   * Cierra el turno: exactamente una vez. Conserva el parcial, registra el
   * tiempo del cliente y recuerda el `requestId` para descartar tardíos.
   */
  private applyTerminal(
    turn: ActiveTurn,
    phase: "completed" | "cancelled" | "failed" | "disconnected",
    error: ChatIpcErrorDto | null = null,
  ): void {
    if (turn.terminalApplied) {
      // Segundo terminal para la misma petición: se ignora (terminal único).
      this.discardUnattributed();
      return;
    }
    turn.terminalApplied = true;
    turn.phase = phase;
    this.patchMessage(turn, (message) => ({
      ...message,
      phase,
      // Si el terminal llegó pre-ack, el id atribuido queda registrado aquí.
      requestId: message.requestId ?? turn.requestId,
      error: message.error ?? error,
      clientEndedAtMs: this.now(),
      eventsDropped: message.eventsDropped || turn.bufferOverflow,
      ...(message.writing == null ? {} : { writing: null }),
      ...(message.working == null ? {} : { working: null }),
      ...this.answered(message),
      ...(message.steps === undefined
        ? {}
        : {
            reading: null,
            // El paso que estaba a medias se corta con la respuesta.
            steps: message.steps.map((step) =>
              step.status === "running" || step.status === "waiting"
                ? { ...step, status: "cancelled" as const }
                : step,
            ),
          }),
    }));
    if (turn.requestId !== null) {
      this.knownFinished.push(turn.requestId);
      if (this.knownFinished.length > MAX_KNOWN_FINISHED) this.knownFinished.shift();
    }
    if (this.active === turn) this.active = null;
    // ── Bloque B: el terminal se persiste UNA sola vez (este método ya
    // garantiza terminal único). La escritura se encola DESPUÉS de los
    // progresos previos de este mensaje (cola FIFO) y marca la puerta:
    // cualquier progreso encolado más tarde se omite. Los datos que viajan
    // son los del mensaje en memoria en este instante: contenido y
    // razonamiento parciales conservados, métricas reales del motor (nunca
    // inventadas: `null` = no llegaron), motivo de cierre y cliente timings
    // NO viajan (no existen en el esquema). Si el almacén nunca vio este
    // mensaje (el append inicial falló), no hay fila que finalizar: la
    // divergencia ya se declaró al fallar el append, y no se finge un finish.
    this.enqueueTerminalWrite(turn, phase);
    this.emit();
    if (phase === "failed" || phase === "disconnected") {
      for (const listener of [...this.failureListeners]) listener();
    }
  }

  private failTurn(turn: ActiveTurn, error: ChatIpcErrorDto): void {
    this.applyTerminal(turn, "failed", error);
  }

  /* ─────────────── Persistencia (2.1E.3B.6.3-B) ─────────────── */

  /** Cola FIFO por conversación: crear/renombrar/borrar de una misma
   *  conversación jamás se solapan. */
  private conversationQueue(conversationId: string): WriteQueue {
    let queue = this.conversationQueues.get(conversationId);
    if (queue === undefined) {
      queue = { chain: Promise.resolve() };
      this.conversationQueues.set(conversationId, queue);
    }
    return queue;
  }

  /** Estado de persistencia por mensaje (crea la cola si no existe). */
  private messageState(messageId: string): MessageStorageState {
    let state = this.messageStates.get(messageId);
    if (state === undefined) {
      state = {
        queue: { chain: Promise.resolve() },
        appendAttempted: false,
        appended: false,
        dirtyDeltas: 0,
        terminalEnqueued: false,
      };
      this.messageStates.set(messageId, state);
    }
    return state;
  }

  /** Encola una escritura en la cadena FIFO de una clave. La cadena NO se
   *  rompe ante un fallo: la tarea declara su propio error por
   *  `reportStorageFailure`; si la excepción escapara, las escrituras
   *  siguientes de esa clave quedarían huérfanas. No es un reintento. */
  private scheduleStorage(queue: WriteQueue, task: () => Promise<void>): void {
    const step = (): Promise<void> =>
      task().catch(() => {
        /* declarado por la propia tarea; la cadena sigue viva */
      });
    queue.chain = queue.chain.then(step, step);
  }

  /** Declara el último fallo de persistencia en el snapshot (observable y
   *  separado de los errores de inferencia, que viven en el mensaje). */
  private reportStorageFailure(failure: StorageFailureDto): void {
    this.lastStorageFailure = failure;
    this.emit();
  }

  /** Encola (serial) una escritura de nivel conversación; conserva el
   *  booleano real devuelto por el almacén. El rechazo queda declarado. */
  private enqueueConversationWrite(
    conversationId: string,
    operation: StorageOperation,
    run: () => Promise<boolean>,
  ): Promise<boolean> {
    const queue = this.conversationQueue(conversationId);
    return new Promise<boolean>((resolve) => {
      this.scheduleStorage(queue, async () => {
        if (this.storage === null) {
          resolve(false);
          return;
        }
        try {
          resolve(await run());
        } catch (rejection: unknown) {
          this.reportStorageFailure({
            operation,
            conversationId,
            messageId: null,
            error: asStorageError(rejection),
          });
          resolve(false);
        }
      });
    });
  }

  /**
   * Garante de que la conversación existe en el almacén. Una sola llamada
   * real por conversación (`conversationCreates`): el intento anticipado de
   * `createConversation` y el gate de `sendMessage` comparten la misma
   * promesa en curso, así nunca se duplica el `create` (el store no es
   * idempotente: un `create` repetido sería un conflicto declarado).
   * Confirma `persisted` SOLO con el registro devuelto por el almacén.
   *
   * Si el rechazo es un conflicto de identidad (`conversationIdAlreadyExists`),
   * la conversación queda marcada en `idConflicts`: los intentos posteriores se
   * rechazan localmente, con el rechazo original re-declarado, sin volver a
   * tocar el almacén ni escribir en la fila ajena.
   */
  private ensureConversationPersisted(conversationId: string): Promise<void> {
    const port = this.storage;
    if (port === null) return Promise.resolve(); // modo memoria: declarado
    const conversation = this.findConversation(conversationId);
    if (conversation === null) {
      // Carrera con un borrado: no hay nada que persistir (rechazo tipado,
      // nunca se crea una conversación sustituta).
      return Promise.reject({
        code: "conversationNotFound",
        message: "La conversación ya no existe; no hay nada que persistir.",
      });
    }
    if (conversation.persisted) return Promise.resolve();
    // Conflicto de identidad ya declarado: el id pertenece a otra fila del
    // almacén. No se reintenta (sería escribir sobre lo ajeno) y se re-declara
    // el rechazo original para que la capa superior siga viéndolo.
    const conflict = this.idConflicts.get(conversationId);
    if (conflict !== undefined) {
      this.reportStorageFailure({
        operation: "createConversation",
        conversationId,
        messageId: null,
        error: conflict,
      });
      return Promise.reject(conflict);
    }
    const inflight = this.conversationCreates.get(conversationId);
    if (inflight !== undefined) return inflight;
    const attempt: Promise<void> = port
      .createConversation({
        id: conversation.id,
        title: conversation.title,
        systemPrompt: conversation.system,
        profileId: this.profileIdValue,
        modelId: null,
        createdAtMs: conversation.createdAtMs,
        updatedAtMs: conversation.updatedAtMs,
      })
      .then((record) => {
        if (record.id !== conversation.id) {
          // Respuesta AMBIGUA: el almacén devolvió el registro de otro id.
          // No hay confirmación de que esta fila sea nuestra: el rechazo se
          // declara (no es conflicto conocido, tampoco) y la conversación
          // sigue sin confirmar, prohibida de borrar o renombrar en el almacén.
          throw {
            code: "ipcRejected",
            message:
              `El almacén respondió a la creación de ${conversation.id} con el ` +
              `registro ${record.id}: la identidad no está confirmada.`,
          } satisfies StorageCommandErrorDto;
        }
        // Confirmación leída del almacén (el registro devuelto), no supuesta.
        this.persistedTitles.set(record.id, record.title);
        if (this.findConversation(record.id) !== null) {
          this.replaceConversation(record.id, (c) => ({ ...c, persisted: true }));
          this.emit();
        }
      })
      .catch((rejection: unknown) => {
        const error = asStorageError(rejection);
        if (isConversationConflictCode(error.code)) {
          // El id YA existe en el almacén: es otra sesión (u otra instancia)
          // dueña de esa fila. Nunca se adopta la conversación ajena y nunca
          // se reintenta el `create`: queda marcada en conflicto. Solo este
          // código ensucia la conversación: un conflicto de id de MENSAJE no
          // convierte la fila propia en ajena.
          this.idConflicts.set(conversationId, error);
        }
        this.reportStorageFailure({
          operation: "createConversation",
          conversationId,
          messageId: null,
          error,
        });
        throw rejection;
      })
      .finally(() => {
        this.conversationCreates.delete(conversationId);
      });
    this.conversationCreates.set(conversationId, attempt);
    return attempt;
  }

  /**
   * Comprueba si la identidad de la conversación quedó CONFIRMADA por el
   * almacén antes de una operación destructiva (ahora mismo, el borrado).
   * Si había un `create` en vuelo se espera SU desenlace (el capturado al
   * pedir la operación, no otro: no es un reintento), y sobre el desenlace
   * real se decide:
   * - `confirmed` → el `create` resolvió con el id exacto enviado: la fila es
   *   nuestra y puede operarse con ella (el borrado llega exactamente una vez).
   * - `error` con código de conflicto → la fila pertenece a otra sesión: se
   *   re-declara el rechazo original y no se toca.
   * - `error` `identityUnconfirmed` → transitorio, ambiguo o nunca confirmado:
   *   no se sabe de quién es la fila, y mientras no se sepa no se toca.
   * El llamante debe ejecutar la operación SOLO con `confirmed === true`.
   */
  private async confirmConversationIdentity(
    conversationId: string,
    create: Promise<void> | undefined,
    wasPersisted: boolean,
  ): Promise<{ confirmed: boolean; error: StorageCommandErrorDto | null }> {
    let conflict = this.idConflicts.get(conversationId);
    if (conflict !== undefined) return { confirmed: false, error: conflict };
    if (create !== undefined) {
      // El rechazo ya quedó declarado por `ensureConversationPersisted`; aquí
      // solo se lee el desenlace, nunca se reintenta.
      let rejected = false;
      try {
        await create;
      } catch {
        rejected = true;
      }
      conflict = this.idConflicts.get(conversationId);
      if (conflict !== undefined) return { confirmed: false, error: conflict };
      // `ensureConversationPersisted` solo resuelve cuando el almacén aceptó la
      // fila con el id EXACTO que se envió (rechaza si responde con otro id).
      if (!rejected) return { confirmed: true, error: null };
      return { confirmed: false, error: identityUnconfirmedError(conversationId) };
    }
    if (wasPersisted) return { confirmed: true, error: null };
    return { confirmed: false, error: identityUnconfirmedError(conversationId) };
  }

  /**
   * Persistencia REQUIRED del arranque de un turno, en orden estricto:
   * conversación → append usuario → append asistente (nace no terminal,
   * regla del store). Cualquier rechazo se propaga al llamante: el turno NO
   * arranca y los fallos quedan declarados. Nunca duplica un append.
   */
  private async persistTurnStart(
    conversationId: string,
    userMessage: UserMessageDto,
    assistantMessage: AssistantMessageDto,
  ): Promise<void> {
    const port = this.storage;
    if (port === null) return;
    await this.ensureConversationPersisted(conversationId);
    await this.appendMessageOnce(conversationId, userMessage.id, {
      id: userMessage.id,
      role: "user",
      content: userMessage.content,
      reasoningContent: null,
      status: null, // el rol usuario no tiene fase (regla del store)
      requestId: null,
      profileId: null,
      modelId: null,
      createdAtMs: userMessage.createdAtMs,
    });
    await this.appendMessageOnce(conversationId, assistantMessage.id, {
      id: assistantMessage.id,
      role: "assistant",
      content: "",
      reasoningContent: null,
      status: "submitting", // no terminal obligatorio al nacer el turno
      requestId: null,
      profileId: assistantMessage.profileId,
      modelId: null,
      createdAtMs: assistantMessage.createdAtMs,
    });
    // Turno en marcha con la base persistida: el contador de fallos vuelve a
    // cero para que `lastFailure` describa el estado actual, no el histórico.
    this.lastStorageFailure = null;
  }

  /** Un solo `appendMessage` por id, siempre. El fracaso se declara y se
   *  relanza al llamante (sin reintento): el id nunca se reescribe. */
  private async appendMessageOnce(
    conversationId: string,
    messageId: string,
    input: NewMessageInputDto,
  ): Promise<void> {
    const port = this.storage;
    if (port === null) return;
    const state = this.messageState(messageId);
    if (state.appendAttempted) return; // defensa: jamás un segundo append
    // Defensa extra: si la conversación está en conflicto de identidad, este
    // append iría a una fila ajena (el store lo aceptaría). Ni se intenta.
    const conflict = this.idConflicts.get(conversationId);
    if (conflict !== undefined) {
      this.reportStorageFailure({
        operation: "appendMessage",
        conversationId,
        messageId,
        error: conflict,
      });
      throw conflict;
    }
    state.appendAttempted = true;
    try {
      await port.appendMessage(conversationId, input);
      state.appended = true;
    } catch (rejection) {
      this.reportStorageFailure({
        operation: "appendMessage",
        conversationId,
        messageId,
        error: asStorageError(rejection),
      });
      throw rejection;
    }
  }

  /** Propaga el título manual o automático mediante una sola ruta FIFO.
   *  Compara al EJECUTAR, no al encolar: dos renombres iguales pendientes
   *  no se duplican y una secuencia A → B → A conserva su orden. */
  private persistTitleIfDiverged(conversationId: string): void {
    const port = this.storage;
    const conversation = this.findConversation(conversationId);
    if (port === null || conversation === null) return;
    const creation = this.conversationCreates.get(conversationId);
    if (!conversation.persisted && creation === undefined) return;
    // Conflicto de identidad: el título del almacén pertenece a la fila ajena,
    // renombrarlo sería reescribir lo de otra sesión.
    if (this.idConflicts.has(conversationId)) return;
    const title = conversation.title;
    void this.enqueueConversationWrite(conversationId, "renameConversation", async () => {
      // El create anticipado no usa esta cola. Esperar su confirmación
      // evita escribir un título sobre una conversación todavía inexistente.
      if (creation !== undefined) {
        try {
          await creation;
        } catch {
          return false; // fallo de creación ya declarado; no reintentar aquí
        }
        // Al ejecutar (no al encolar): si el desenlace resultó un conflicto
        // de identidad, el título del almacén pertenece a la fila ajena.
        if (this.idConflicts.has(conversationId)) return false;
      }
      const current = this.findConversation(conversationId);
      if (current === null || !current.persisted) return false;
      if (this.persistedTitles.get(conversationId) === title) return true;
      const ok = await port.renameConversation(conversationId, title);
      // Actualizar DENTRO de la tarea, antes de que avance la cola FIFO.
      // Una respuesta false no confirma el nuevo título.
      if (ok === true && !this.isDisposed && this.findConversation(conversationId) !== null) {
        this.persistedTitles.set(conversationId, title);
      }
      return ok;
    });
  }

  /** Contador de progreso agrupado: un delta NUNCA escribe por sí solo. */
  private recordDirtyProgress(turn: ActiveTurn): void {
    if (this.storage === null) return;
    const state = this.messageStates.get(turn.messageId);
    if (state === undefined || state.terminalEnqueued) return;
    state.dirtyDeltas += 1;
    if (state.dirtyDeltas >= PROGRESS_FLUSH_EVERY) {
      this.flushProgress(turn, false);
    }
  }

  /**
   * Escritura de progreso AGRUPADA (la única durante el streaming): lleva el
   * estado completo observado hasta ahora (contenido + razonamiento +
   * métricas reales + requestId si existe). Serializada con el resto de
   * escrituras del mensaje y OMITIDA si el terminal ya quedó encolado: un
   * progreso tardío jamás puede sobrescribir un estado terminal.
   */
  private flushProgress(turn: ActiveTurn, force: boolean): void {
    if (this.storage === null) return;
    const state = this.messageStates.get(turn.messageId);
    if (state === undefined || state.terminalEnqueued) return;
    // Sin fila PROPIA no hay progreso que escribir: `appended` solo es `true`
    // tras un `appendMessage` aceptado por el almacén sobre una conversación
    // cuya identidad estaba confirmada, así que esta puerta también prohíbe
    // escribir sobre una fila ajena (2.1E.3B.6.4-A.1).
    if (!state.appended) return;
    if (!force && state.dirtyDeltas < PROGRESS_FLUSH_EVERY) return;
    state.dirtyDeltas = 0;
    const messageId = turn.messageId;
    const conversationId = turn.conversationId;
    this.scheduleStorage(state.queue, () => {
      // Doble guarda tardía: el terminal pudo encolarse entre la cola y aquí.
      if (state.terminalEnqueued) return Promise.resolve();
      const message = this.findAssistantMessage(messageId);
      if (message === null) return Promise.resolve(); // conversación borrada
      if (
        message.phase === "completed" ||
        message.phase === "cancelled" ||
        message.phase === "failed" ||
        message.phase === "disconnected"
      ) {
        return Promise.resolve(); // fase terminal: solo `finishMessage`
      }
      return this
        .storage!.saveProgress(messageId, {
          content: message.content,
          reasoningContent: message.reasoningContent,
          status: message.phase, // no terminal por el guard anterior
          requestId: message.requestId,
          profileId: message.profileId,
          modelId: message.meta?.model ?? null,
          usage: message.usage,
          timings: message.timings,
        })
        .then(
          () => undefined,
          (rejection: unknown) => {
            // Declarado; el stream sigue en memoria y el próximo grupo o el
            // terminal reintroducirán los datos (sin reintento inmediato).
            this.reportStorageFailure({
              operation: "saveProgress",
              conversationId,
              messageId,
              error: asStorageError(rejection),
            });
          },
        );
    });
  }

  /** Escritura terminal, exactamente una (la llamada vive en `applyTerminal`,
   *  que ya garantiza terminal único). Lee el estado final de memoria en el
   *  instante de la ejecución: parcial, razonamiento, métricas, motivo y
   *  metadatos reales, nada inventado. */
  private enqueueTerminalWrite(
    turn: ActiveTurn,
    phase: "completed" | "cancelled" | "failed" | "disconnected",
  ): void {
    if (this.storage === null) return;
    const state = this.messageStates.get(turn.messageId);
    if (state === undefined) return; // el almacén nunca vio este mensaje
    // Puerta terminal ANTES de encolarla: cualquier progreso posterior se
    // omite desde este instante.
    state.terminalEnqueued = true;
    // Sin fila PROPIA que cerrar (fallo declarado): `appended` implica
    // identidad confirmada (ver `flushProgress`).
    if (!state.appended) return;
    const messageId = turn.messageId;
    const conversationId = turn.conversationId;
    // Cuenta la escritura EN VUELO: `applyTerminal` liberó el turno en memoria
    // en cuanto el terminal se aplicó, pero el `finishMessage` encolado todavía
    // no ha vuelto del puerto. Hasta que vuelva, ese mensaje sigue siendo de
    // ESTA instancia y la reconciliación del histórico no existe para él
    // (2.1E.3B.6.4B.6.4B.6.4-C.1, A).
    this.pendingTerminalWrites.set(
      conversationId,
      (this.pendingTerminalWrites.get(conversationId) ?? 0) + 1,
    );
    let released = false;
    const releasePendingWrite = (): void => {
      if (released) return;
      released = true;
      const remaining = (this.pendingTerminalWrites.get(conversationId) ?? 0) - 1;
      if (remaining > 0) this.pendingTerminalWrites.set(conversationId, remaining);
      else this.pendingTerminalWrites.delete(conversationId);
    };
    this.scheduleStorage(state.queue, () => {
      const message = this.findAssistantMessage(messageId);
      if (message === null) {
        // Borrada antes de ejecutarse: no hay fila propia que cerrar, y la
        // exclusividad se libera igual (jamás queda un contador huérfano).
        releasePendingWrite();
        return Promise.resolve();
      }
      return this
        .storage!.finishMessage(messageId, {
          status: phase,
          content: message.content,
          reasoningContent: message.reasoningContent,
          requestId: message.requestId,
          profileId: message.profileId,
          modelId: message.meta?.model ?? null,
          finishReason: message.finishReason,
          error: message.error,
          usage: message.usage,
          timings: message.timings,
        })
        .then(
          () => {
            releasePendingWrite();
          },
          (rejection: unknown) => {
            releasePendingWrite();
            // Estado parcial DECLARADO: terminal en memoria, posiblemente no
            // terminal en el almacén. Su recuperación es la 2.1E.3B.6.4.
            this.reportStorageFailure({
              operation: "finishMessage",
              conversationId,
              messageId,
              error: asStorageError(rejection),
            });
          },
        );
    });
  }

  private findAssistantMessage(messageId: string): AssistantMessageDto | null {
    for (const conversation of this.conversationsValue) {
      for (const message of conversation.messages) {
        if (message.id === messageId && message.role === "assistant") {
          return message;
        }
      }
    }
    return null;
  }

  /* ─────────────── Auxiliares ─────────────── */

  private isKnownFinished(requestId: string): boolean {
    return this.knownFinished.includes(requestId);
  }

  private discardUnattributed(): void {
    this.droppedEventsValue += 1;
  }

  /** Fábrica de ids, resuelta la primera vez que se necesita (no en el
   *  constructor: si el entorno no tiene fuente criptográfica se declara al
   *  pedir el id, no al cargar el módulo, que es donde nace el singleton). */
  private resolveIdFactory(): IdFactory {
    if (this.injectedIdFactory !== null) return this.injectedIdFactory;
    if (this.lazyIdFactory === null) {
      this.lazyIdFactory = createSecureIdFactory();
    }
    return this.lazyIdFactory;
  }

  /** Identificador de identidad de esta instancia (conversación o mensaje). */
  private newId(): string {
    const candidate = this.resolveIdFactory()();
    // Protecciones de identidad (decisiones 39 y 2.1E.3B.6.4-B/T3): ids
    // emitidos por esta instancia e ids registrados por la hidratación. El
    // histórico jamás se regenera ni se reemite: si el generador propone uno,
    // se declara en vez de corromper la fila o la historia.
    if (this.issuedIds.has(candidate) || this.hydratedIds.has(candidate)) {
      throw new ConversationControllerError(
        "idCollision",
        `El generador de identificadores devolvió uno ya en uso (${candidate}); ` +
          "no se crean dos entidades con el mismo id.",
      );
    }
    this.issuedIds.add(candidate);
    return candidate;
  }

  private assertUsable(): void {
    if (this.isDisposed) {
      throw new ConversationControllerError(
        "disposed",
        "El controlador está liberado; no admite operaciones.",
      );
    }
  }

  private findConversation(conversationId: string): ConversationDto | null {
    return this.conversationsValue.find((c) => c.id === conversationId) ?? null;
  }

  /** +1 al ciclo de vida de un id (nace local, se adopta o se borra). */
  private bumpConversationEpoch(conversationId: string): void {
    this.conversationEpochs.set(
      conversationId,
      (this.conversationEpochs.get(conversationId) ?? 0) + 1,
    );
  }

  private replaceConversation(
    conversationId: string,
    updater: (conversation: ConversationDto) => ConversationDto,
  ): void {
    this.conversationsValue = this.conversationsValue.map((conversation) =>
      conversation.id === conversationId ? updater(conversation) : conversation,
    );
  }

  /** El resumen de una conversación hasta un mensaje, ya guardado; `null` = se ha quitado. */
  setSummary(conversationId: string, messageId: string, summary: SummaryDto | null): void {
    this.replaceConversation(conversationId, (conversation) => {
      const at = (id: string) => conversation.messages.findIndex((message) => message.id === id);
      const others = (conversation.summaries ?? []).filter((one) => one.messageId !== messageId);
      const summaries = summary === null ? others : [...others, summary];
      return {
        ...conversation,
        summaries: summaries.sort((a, b) => at(a.messageId) - at(b.messageId)),
      };
    });
    this.emit();
  }

  /** La conversación como se enviaría ahora, sin ninguna pregunta nueva. */
  messagesToSend(conversationId: string): ChatMessageInputDto[] {
    const system = this.findConversation(conversationId)?.system?.trim() ?? "";
    return [
      ...(system === "" ? [] : [{ role: "system" as const, content: system }]),
      ...this.requestMessages(conversationId, null),
    ];
  }

  /** Pone al día los cambios de unas respuestas: Rust los acaba de comparar con el
   *  disco, o se ha decidido uno (T8, fase 3). */
  updateChanges(conversationId: string, changes: ChangesByMessage): void {
    this.replaceConversation(conversationId, (conversation) => ({
      ...conversation,
      messages: conversation.messages.map((message) => {
        const fresh = message.role === "assistant" ? changes[message.id] : undefined;
        if (fresh === undefined || message.role !== "assistant") return message;
        const others = (message.changes ?? []).filter(
          ({ position }) => !fresh.some((change) => change.position === position),
        );
        return {
          ...message,
          changes: [...others, ...fresh].sort((a, b) => a.position - b.position),
        };
      }),
    }));
    this.emit();
  }

  /** Sustituye el objeto del mensaje asistente (inmutabilidad hacia fuera). */
  private patchMessage(
    turn: ActiveTurn,
    updater: (message: AssistantMessageDto) => AssistantMessageDto,
  ): void {
    const apply = (message: AssistantMessageDto): AssistantMessageDto => {
      const patched = updater(message);
      // El descarte declarado (buffer desbordado, índices obsoletos) queda
      // visible en cualquier actualización, no solo al cerrar el turno.
      return turn.bufferOverflow
        ? { ...patched, eventsDropped: true }
        : patched;
    };
    this.replaceConversation(turn.conversationId, (conversation) => ({
      ...conversation,
      messages: conversation.messages.map((message) =>
        message.id === turn.messageId && message.role === "assistant"
          ? apply(message)
          : message,
      ),
      updatedAtMs: this.now(),
    }));
  }

  private buildSnapshot(): ConversationSnapshot {
    return {
      conversations: this.conversationsValue,
      activeConversationId: this.activeConversationIdValue,
      activeRequestId: this.activeRequestId,
      supervisorGeneration: this.supervisorGenerationValue,
      droppedEvents: this.droppedEventsValue,
      persistence: {
        enabled: this.storage !== null,
        lastFailure: this.lastStorageFailure,
      },
    };
  }

  private emit(): void {
    if (this.isDisposed) return;
    this.snapshot = this.buildSnapshot();
    for (const listener of [...this.listeners]) listener();
  }
}
