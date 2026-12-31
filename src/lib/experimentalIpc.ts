/**
 * Transporte IPC de la ruta experimental (T0.I3.3): tipos, guardas y el
 * adaptador que reutiliza el cliente fino del gateway de turnos
 * (`SessionTurnGateway`) sobre el IPC real de Tauri de la ventana
 * experimental.
 *
 * **Infraestructura de pruebas, NO producción.** Esta ruta solo existe en la
 * compilación gateada por la feature `experimental-ipc`
 * (`src-tauri/src/experimental/`): la ventana experimental carga este mismo
 * frontend y, al detectar su etiqueta de ventana, monta el panel experimental
 * en vez de la aplicación normal. La aplicación de producción no ve ningún
 * comando, canal ni ventana experimental.
 *
 * Reglas de esta capa (espejo de las del backend):
 *
 * - **La credencial de sesión nunca viaja por IPC.** El cliente fino del
 *   gateway incluye `sessionId` en cada operación (lo exige el contrato del
 *   harness); este adaptador lo ELIMINA antes de invocar Tauri. La autoridad
 *   la sostiene Rust internamente (fail-closed).
 * - **El frontend jamás aporta destino (T0.I3.3-A: aislamiento completo).**
 *   `engineId`/`generation` (conceptos del harness) se eliminan; el destino
 *   lo resuelve Rust y es SIEMPRE el motor de pruebas local. `profileId`
 *   (contrato antiguo de resolución por supervisor) se ELIMINA en todo caso:
 *   la ruta experimental no resuelve perfiles ni motores de producción y el
 *   backend rechaza de forma explícita un `profileId` no vacío.
 * - **Ninguna respuesta se asume válida:** todo lo que entra pasa por una
 *   guarda. Lo que no encaja se declara (`malformedResponse` / descarte de
 *   evento), nunca se interpreta a ciegas.
 * - **Los eventos viajan por un `Channel` de Tauri por petición** (sin canal
 *   global, sin ACL): el adaptador crea un `Channel` por `turn.begin` y lo
 *   entrega al comando como `onEvent`. Rust lo resuelve sobre el webview que
 *   invocó; solo ese contexto recibe los eventos.
 */

import { Channel, invoke } from "@tauri-apps/api/core";

import { isInferenceEvent, type InferenceEventDto } from "./inference";
import {
  isConversationRecordDto,
  isConversationSummaryDto,
  isConversationWithMessagesDto,
  isStorageCommandError,
  type ConversationRecordDto,
  type ConversationSummaryDto,
  type ConversationWithMessagesDto,
  type NewConversationInputDto,
  type StorageCommandErrorDto,
} from "./storage";
import type { SessionGatewayTransport } from "./sessionTurnGateway";

/* ─────────────── Identidad de la ventana experimental ─────────────── */

/** Etiqueta de la ventana experimental (la fija Rust al crearla). */
export const EXPERIMENTAL_WINDOW_LABEL = "experimental";

/** Placeholder de `sessionId` para el cliente fino del gateway: el
 *  adaptador lo ELIMINA antes de invocar Tauri (la credencial nunca viaja por
 *  IPC; la autoridad la sostiene Rust). Se pasa solo para satisfacer el
 *  contrato del gateway, que exige una identidad por instancia. */
export const EXPERIMENTAL_INTERNAL_SESSION = "experimental-internal";

/**
 * `true` si este documento corre en la ventana experimental de Tauri. Lee la
 * etiqueta desde `__TAURI_INTERNALS__.metadata.currentWindow.label` —el mismo
 * origen que usa `getCurrentWindow()` de la API oficial—: no invoca ningún
 * comando de plugin, no requiere capability y funciona sin backend (en el
 * navegador puro devuelve `false`).
 */
export function isExperimentalWindow(): boolean {
  if (!("__TAURI_INTERNALS__" in window)) return false;
  const internals = window as unknown as {
    __TAURI_INTERNALS__?: {
      metadata?: { currentWindow?: { label?: unknown } };
    };
  };
  const label = internals.__TAURI_INTERNALS__?.metadata?.currentWindow?.label;
  return label === EXPERIMENTAL_WINDOW_LABEL;
}

/* ─────────────── DTO de estado (espejo de Rust) ─────────────── */

/** Estado declarado del motor de pruebas local (`ExperimentalEngineStatus`). */
export interface ExperimentalEngineStatusDto {
  port: number;
  scenario: string;
}

/** Estado declarado de la recuperación de arranque (T0.I5): lo que la ruta
 *  hizo con los turnos interrumpidos de ejecuciones anteriores. */
export interface ExperimentalStartupRecoveryDto {
  /** `pending` (la autoridad aún no se adquirió: la recuperación no ha
   *  empezado) · `running` (en curso) · `done` (terminada) · `failed`
   *  (rechazo declarado). */
  state: string;
  /** Registros procesados por la recuperación (cerrados o ya terminales). */
  reconciledCount: number;
  /** Rechazo declarado (sólo en `failed`): código + mensaje íntegros. */
  error: StorageCommandErrorDto | null;
}

/** Estado declarado de la ruta experimental (`ExperimentalStatusDto`). */
export interface ExperimentalStatusDto {
  route: string;
  windowLabel: string;
  eventDelivery: string;
  document: string;
  legitimateUrl: string;
  webviewDestroyedInvalidates: boolean;
  storageAvailable: boolean;
  storageSchemaVersion: number | null;
  storageError: StorageCommandErrorDto | null;
  dbPath: string;
  dbIsTemporary: boolean;
  /** Modo de almacenamiento (T0.I5): cadena estable declarada por Rust
   *  (`temporary` · `persistent`; la ruta de la base la fija el backend, el
   *  frontend nunca aporta rutas). La guarda verifica la forma, no el
   *  conjunto: un modo desconocido se presenta tal cual, nunca se traduce. */
  storageMode: string;
  /** Estado de la recuperación de arranque (T0.I5). */
  startupRecovery: ExperimentalStartupRecoveryDto;
  productionPersistenceDisabled: boolean;
  /** Perfil que la ruta estampa en sus turnos (T0.I4): lo declara Rust para
   *  que el frontend lo presente sin duplicar la constante del backend. */
  turnProfileId: string;
  testEngine: ExperimentalEngineStatusDto;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isEngineStatus(value: unknown): value is ExperimentalEngineStatusDto {
  return (
    isRecord(value) &&
    typeof value.port === "number" &&
    Number.isInteger(value.port) &&
    typeof value.scenario === "string"
  );
}

/** Reconoce el estado declarado de la recuperación de arranque (T0.I5). */
export function isStartupRecoveryDto(value: unknown): value is ExperimentalStartupRecoveryDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.state === "string" &&
    typeof value.reconciledCount === "number" &&
    Number.isInteger(value.reconciledCount) &&
    (value.error === null || isStorageCommandError(value.error))
  );
}

/** Reconoce el estado de la ruta experimental; cualquier desviación se
 *  declara (no se rellena ni se interpreta a medias). */
export function isExperimentalStatusDto(
  value: unknown,
): value is ExperimentalStatusDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.route === "string" &&
    typeof value.windowLabel === "string" &&
    typeof value.eventDelivery === "string" &&
    typeof value.document === "string" &&
    typeof value.legitimateUrl === "string" &&
    typeof value.webviewDestroyedInvalidates === "boolean" &&
    typeof value.storageAvailable === "boolean" &&
    (value.storageSchemaVersion === null ||
      typeof value.storageSchemaVersion === "number") &&
    (value.storageError === null || isStorageCommandError(value.storageError)) &&
    typeof value.dbPath === "string" &&
    typeof value.dbIsTemporary === "boolean" &&
    // T0.I5: modo de almacenamiento y recuperación de arranque son
    // obligatorios (una regresión snake_case o un campo omitido se declara).
    typeof value.storageMode === "string" &&
    isStartupRecoveryDto(value.startupRecovery) &&
    typeof value.productionPersistenceDisabled === "boolean" &&
    typeof value.turnProfileId === "string" &&
    isEngineStatus(value.testEngine)
  );
}

/* ─────────────── Primitivas IPC inyectables (testeabilidad) ─────────────── */

/** Un canal de eventos serializable para IPC (el `Channel` de Tauri produce
 *  `__CHANNEL__:<id>` vía `toJSON`). */
export interface ExperimentalChannel {
  toJSON(): string;
}

/** Primitivas IPC de las que depende el adaptador. La producción las
 *  implementa sobre `@tauri-apps/api/core`; las pruebas inyectan dobles. */
export interface ExperimentalIpc {
  invoke(command: string, args: Record<string, unknown>): Promise<unknown>;
  createChannel(onMessage: (message: unknown) => void): ExperimentalChannel;
}

/** Cableado de producción sobre el IPC real de Tauri. */
export function createTauriExperimentalIpc(): ExperimentalIpc {
  return {
    invoke: (command, args) => invoke(command, args),
    createChannel: (onMessage) => new Channel(onMessage),
  };
}

/* ─────────────── Mapeo puro de argumentos (testeable sin Tauri) ─────────────── */

/** Error de mapeo: las entradas del contrato llegaron con forma inesperada. */
export class ExperimentalMappingError extends Error {
  readonly code = "invalidRequest";
  constructor(message: string) {
    super(message);
    this.name = "ExperimentalMappingError";
  }
}

function asObject(value: unknown, field: string): Record<string, unknown> {
  if (!isRecord(value)) {
    throw new ExperimentalMappingError(
      `El campo «${field}» del contrato del gateway no tiene forma de objeto.`,
    );
  }
  return value;
}

function requireString(value: unknown, field: string): string {
  if (typeof value !== "string") {
    throw new ExperimentalMappingError(
      `El campo «${field}» del contrato del gateway debe ser una cadena.`,
    );
  }
  return value;
}

/**
 * Mapea los parámetros del `turn.begin` del gateway a los argumentos planos
 * de `experimental_turn_begin`.
 *
 * Elimina `sessionId` (credencial), `engineId` y `generation` (conceptos del
 * harness) y aplana `sendInput`. El destino lo resuelve Rust y es SIEMPRE el
 * motor de pruebas local (T0.I3.3-A): `sendInput.profileId` (contrato antiguo
 * de resolución por supervisor) se ELIMINA en todo caso —la ruta experimental
 * no aporta perfil alguno y el backend lo rechazaría de forma explícita—.
 */
export function mapTurnBeginArgs(params: unknown): Record<string, unknown> {
  const p = asObject(params, "params");
  const conversationId = requireString(p.conversationId, "conversationId");
  const userMessage = asObject(p.userMessage, "userMessage");
  const assistantMessage = asObject(p.assistantMessage, "assistantMessage");
  const sendInput = asObject(p.sendInput ?? {}, "sendInput");

  const input: Record<string, unknown> = {
    conversationId,
    userMessage,
    assistantMessage,
  };
  if (sendInput.messages !== undefined) input.messages = sendInput.messages;
  if (sendInput.prompt !== undefined) input.prompt = sendInput.prompt;
  if (sendInput.system !== undefined) input.system = sendInput.system;
  if (sendInput.model !== undefined) input.model = sendInput.model;
  if (sendInput.temperature !== undefined) {
    input.temperature = sendInput.temperature;
  }
  if (sendInput.maxTokens !== undefined) input.maxTokens = sendInput.maxTokens;
  input.stream = sendInput.stream === true;
  return input;
}

/** Mapea `turn.confirm` → argumentos de `experimental_turn_confirm` (elimina
 *  `sessionId`). */
export function mapTurnConfirmArgs(params: unknown): Record<string, unknown> {
  const p = asObject(params, "params");
  return {
    input: {
      conversationId: requireString(p.conversationId, "conversationId"),
      requestId: requireString(p.requestId, "requestId"),
      messageId: requireString(p.messageId, "messageId"),
      finish: asObject(p.finish, "finish"),
    },
  };
}

/** Mapea `turn.abandon` → argumentos de `experimental_turn_abandon` (elimina
 *  `sessionId`). */
export function mapTurnAbandonArgs(params: unknown): Record<string, unknown> {
  const p = asObject(params, "params");
  return {
    input: {
      conversationId: requireString(p.conversationId, "conversationId"),
      requestId: requireString(p.requestId, "requestId"),
      messageId: requireString(p.messageId, "messageId"),
    },
  };
}

/** Mapea `turn.reconcile` → argumentos de `experimental_turn_reconcile`
 *  (elimina `sessionId`; `outcome` ya es compatible camelCase). */
export function mapTurnReconcileArgs(params: unknown): Record<string, unknown> {
  const p = asObject(params, "params");
  return {
    input: {
      conversationId: requireString(p.conversationId, "conversationId"),
      messageId: requireString(p.messageId, "messageId"),
      interruptedRequestId: p.interruptedRequestId ?? null,
      outcome: asObject(p.outcome, "outcome"),
    },
  };
}

/* ─────────────── Adaptador del contrato del gateway ─────────────── */

/** Rechazo del adaptador experimental (misma forma `{code, message}` que
 *  traduce el cliente fino del gateway sin pérdida). */
export class ExperimentalIpcError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "ExperimentalIpcError";
    this.code = code;
  }
}

/**
 * Adaptador del contrato del gateway sobre el IPC experimental de Tauri:
 * implementa `SessionGatewayTransport` mapeando cada operación a su comando
 * experimental y eliminando `sessionId`/`engineId`/`generation`.
 *
 * Los eventos de inferencia NO pasan por este puerto: cada `turn.begin` crea
 * un `Channel` propio que se entrega al comando como `onEvent`; Rust lo
 * resuelve sobre el webview invocante y entrega los eventos a `onEvent` (en
 * orden). Un evento con forma no reconocida se descarta (se cuenta), nunca se
 * interpreta.
 */
export class ExperimentalIpcTransport implements SessionGatewayTransport {
  private readonly ipc: ExperimentalIpc;
  private readonly onEvent: (event: InferenceEventDto) => void;
  /** Contador de eventos de forma no reconocida (se declara, no se oculta). */
  private discardedEvents = 0;

  constructor(
    ipc: ExperimentalIpc,
    onEvent: (event: InferenceEventDto) => void,
  ) {
    this.ipc = ipc;
    this.onEvent = onEvent;
  }

  /** Eventos del canal descartados por forma no reconocida. */
  get discarded(): number {
    return this.discardedEvents;
  }

  async invoke(op: string, params: unknown): Promise<unknown> {
    switch (op) {
      case "turn.begin":
        return this.beginTurn(params);
      case "turn.confirm":
        return this.ipc.invoke(
          "experimental_turn_confirm",
          mapTurnConfirmArgs(params),
        );
      case "turn.abandon":
        return this.ipc.invoke(
          "experimental_turn_abandon",
          mapTurnAbandonArgs(params),
        );
      case "turn.reconcile":
        return this.ipc.invoke(
          "experimental_turn_reconcile",
          mapTurnReconcileArgs(params),
        );
      case "turn.cancel": {
        const p = asObject(params, "params");
        return this.ipc.invoke("experimental_turn_cancel", {
          requestId: requireString(p.requestId, "requestId"),
        });
      }
      default:
        throw new ExperimentalIpcError(
          "invalidRequest",
          `La operación «${op}» no existe en la ruta experimental.`,
        );
    }
  }

  private async beginTurn(params: unknown): Promise<unknown> {
    const input = mapTurnBeginArgs(params);
    // Canal por petición: los eventos de este turno viajan DIRECTO a este
    // contexto JS (sin canal global). La guarda valida cada evento; los de
    // forma no reconocida se descartan y se cuentan.
    const channel = this.ipc.createChannel((message) => {
      if (isInferenceEvent(message)) {
        this.onEvent(message);
      } else {
        this.discardedEvents += 1;
      }
    });
    return this.ipc.invoke("experimental_turn_begin", {
      input,
      onEvent: channel,
    });
  }
}

/* ─────────────── Operaciones directas (estado / conversaciones) ─────────────── */

/** Estado declarado de la ruta experimental (nunca falla: declara la
 *  situación entera). */
export async function experimentalStatus(
  ipc: ExperimentalIpc,
): Promise<ExperimentalStatusDto> {
  const result = await ipc.invoke("experimental_status", {});
  if (!isExperimentalStatusDto(result)) {
    throw new ExperimentalIpcError(
      "malformedResponse",
      "El estado de la ruta experimental devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Crea una conversación en la base experimental (mutación protegida por la
 *  autoridad interna de Rust). */
export async function experimentalConversationCreate(
  ipc: ExperimentalIpc,
  input: NewConversationInputDto,
): Promise<ConversationRecordDto> {
  const result = await ipc.invoke("experimental_conversation_create", { input });
  if (!isConversationRecordDto(result)) {
    throw new ExperimentalIpcError(
      "malformedResponse",
      "La creación de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Lectura de verificación de una conversación experimental (con sus
 *  mensajes en orden `seq`). */
export async function experimentalConversationGet(
  ipc: ExperimentalIpc,
  conversationId: string,
): Promise<ConversationWithMessagesDto | null> {
  const result = await ipc.invoke("experimental_conversation_get", {
    conversationId,
  });
  if (result === null) return null;
  if (!isConversationWithMessagesDto(result)) {
    throw new ExperimentalIpcError(
      "malformedResponse",
      "La lectura de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Listado de las conversaciones almacenadas (T0.I5): resúmenes en el orden
 *  del store (`updated_at_ms` desc, `id` asc). Solo lectura; la recuperación
 *  de arranque la lineariza el backend antes de responder. */
export async function experimentalConversationsList(
  ipc: ExperimentalIpc,
): Promise<ConversationSummaryDto[]> {
  const result = await ipc.invoke("experimental_conversations_list", {});
  if (
    !Array.isArray(result) ||
    !result.every((item) => isConversationSummaryDto(item))
  ) {
    throw new ExperimentalIpcError(
      "malformedResponse",
      "El listado de conversaciones devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Renombrado persistente de una conversación (T0.I5): mutación protegida
 *  por la autoridad interna de Rust. Devuelve `true` si cambió; una
 *  conversación inexistente se rechaza con el código del store. */
export async function experimentalConversationRename(
  ipc: ExperimentalIpc,
  conversationId: string,
  newTitle: string,
): Promise<boolean> {
  const result = await ipc.invoke("experimental_conversation_rename", {
    conversationId,
    newTitle,
  });
  if (typeof result !== "boolean") {
    throw new ExperimentalIpcError(
      "malformedResponse",
      "El renombrado de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Borrado persistente de una conversación con sus mensajes (T0.I5):
 *  mutación protegida por la autoridad interna de Rust. Idempotente a nivel
 *  de fila. La confirmación de la UI es responsabilidad del frontend. */
export async function experimentalConversationDelete(
  ipc: ExperimentalIpc,
  conversationId: string,
): Promise<boolean> {
  const result = await ipc.invoke("experimental_conversation_delete", {
    conversationId,
  });
  if (typeof result !== "boolean") {
    throw new ExperimentalIpcError(
      "malformedResponse",
      "El borrado de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}
