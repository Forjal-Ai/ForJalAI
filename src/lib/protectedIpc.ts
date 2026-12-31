/**
 * Transporte IPC de la ruta protegida oficial (T0.I6): tipos, guardas y el
 * adaptador que reutiliza el cliente fino del gateway de turnos
 * (`SessionTurnGateway`) sobre el IPC real de Tauri de la ventana de
 * producción.
 *
 * **Ruta de producción como comportamiento predeterminado** (T0.I6-C: el
 * arranque normal no requiere variables de entorno; el modo se DECLARA en
 * el estado de la ruta: `active`). La superficie Rust vive en
 * `src-tauri/src/protected/` (solo compilación normal). Con la reversión
 * temporal explícita (`LAWA_PROTECTED_WORKSPACE=0`) sus comandos se
 * rechazan con `protectedModeInactive` y la aplicación conserva el
 * comportamiento anterior de compatibilidad y diagnóstico.
 *
 * Reglas de esta capa (espejo de las de la superficie experimental, sobre el
 * mismo contrato de backend):
 *
 * - **La credencial de sesión nunca viaja por IPC.** El cliente fino del
 *   gateway incluye `sessionId` en cada operación (lo exige el contrato del
 *   harness); este adaptador lo ELIMINA antes de invocar Tauri. La autoridad
 *   la sostiene Rust internamente (fail-closed).
 * - **El frontend jamás aporta destino.** `engineId`/`generation` (conceptos
 *   del harness) se eliminan; el destino lo resuelve Rust contra el
 *   supervisor verificado y el almacén de perfiles. `profileId` (el perfil
 *   gestionado que debe atender) SÍ se conserva: es el perfil del servicio
 *   en ejecución que el puente del supervisor alimenta al controlador (la
 *   resolución lo verifica contra el store y la vinculación viva; el frontend
 *   nunca aporta puerto, PID ni URL).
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
import type { WorkspaceStartupRecovery } from "./workspaceIntegration";

/* ─────────────── DTO de estado (espejo de Rust) ─────────────── */

/** Estado declarado de la ruta protegida (`ProtectedStatusDto`). */
export interface ProtectedStatusDto {
  /** Identificador de la ruta protegida. */
  route: string;
  /** ¿El modo protegido está activo en esta ejecución? Desde T0.I6-C es el
   *  comportamiento predeterminado (el arranque normal no requiere
   *  variables de entorno); la reversión temporal explícita
   *  (`LAWA_PROTECTED_WORKSPACE=0`) lo declara inactivo. */
  active: boolean;
  /** Etiqueta de la ventana de producción. */
  windowLabel: string;
  /** Mecanismo de entrega de eventos: `ipc-channel`. */
  eventDelivery: string;
  /** Estado del documento: `inactive`/`active`/`invalidated`. */
  document: string;
  /** La destrucción de la ventana invalida la autoridad. */
  webviewDestroyedInvalidates: boolean;
  /** ¿Una recarga del documento invalida la autoridad? T0.I6-B: `true`
   *  (DECLARADO por el backend): el hook global de carga de página de Tauri
   *  (`Builder::on_page_load`, canales `ContentLoading`/`NavigationCompleted`
   *  de WebView2) observa las cargas de la ventana de producción y toda
   *  carga posterior a la generación inicial legítima invalida la autoridad
   *  terminalmente (sin re-adquisición: exige reiniciar la aplicación). */
  reloadInvalidatesAuthority: boolean;
  /** Disponibilidad de la base de producción. */
  storageAvailable: boolean;
  storageSchemaVersion: number | null;
  storageError: StorageCommandErrorDto | null;
  /** Camino de la base de producción (lo fija el backend). */
  dbPath: string;
  /** Modo de almacenamiento declarado: `production`. */
  storageMode: string;
  /** Estado de la recuperación de arranque. */
  startupRecovery: WorkspaceStartupRecovery;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/** Reconoce el estado declarado de la ruta protegida; cualquier desviación
 *  se declara (no se rellena ni se interpreta a medias). */
export function isProtectedStatusDto(
  value: unknown,
): value is ProtectedStatusDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.route === "string" &&
    typeof value.active === "boolean" &&
    typeof value.windowLabel === "string" &&
    typeof value.eventDelivery === "string" &&
    typeof value.document === "string" &&
    typeof value.webviewDestroyedInvalidates === "boolean" &&
    typeof value.reloadInvalidatesAuthority === "boolean" &&
    typeof value.storageAvailable === "boolean" &&
    (value.storageSchemaVersion === null ||
      typeof value.storageSchemaVersion === "number") &&
    (value.storageError === null || isStorageCommandError(value.storageError)) &&
    typeof value.dbPath === "string" &&
    typeof value.storageMode === "string" &&
    isStartupRecoveryDto(value.startupRecovery)
  );
}

/** Reconoce el estado declarado de la recuperación de arranque. */
export function isStartupRecoveryDto(
  value: unknown,
): value is WorkspaceStartupRecovery {
  if (!isRecord(value)) return false;
  return (
    typeof value.state === "string" &&
    typeof value.reconciledCount === "number" &&
    Number.isInteger(value.reconciledCount) &&
    (value.error === null || isStorageCommandError(value.error))
  );
}

/* ─────────────── Primitivas IPC inyectables (testeabilidad) ─────────────── */

/** Un canal de eventos serializable para IPC (el `Channel` de Tauri produce
 *  `__CHANNEL__:<id>` vía `toJSON`). */
export interface ProtectedChannel {
  toJSON(): string;
}

/** Primitivas IPC de las que depende el adaptador. La producción las
 *  implementa sobre `@tauri-apps/api/core`; las pruebas inyectan dobles. */
export interface ProtectedIpc {
  invoke(command: string, args: Record<string, unknown>): Promise<unknown>;
  createChannel(onMessage: (message: unknown) => void): ProtectedChannel;
}

/** Cableado de producción sobre el IPC real de Tauri. */
export function createTauriProtectedIpc(): ProtectedIpc {
  return {
    invoke: (command, args) => invoke(command, args),
    createChannel: (onMessage) => new Channel(onMessage),
  };
}

/* ─────────────── Mapeo puro de argumentos (testeable sin Tauri) ─────────────── */

/** Error de mapeo: las entradas del contrato llegaron con forma inesperada. */
export class ProtectedMappingError extends Error {
  readonly code = "invalidRequest";
  constructor(message: string) {
    super(message);
    this.name = "ProtectedMappingError";
  }
}

function asObject(value: unknown, field: string): Record<string, unknown> {
  if (!isRecord(value)) {
    throw new ProtectedMappingError(
      `El campo «${field}» del contrato del gateway no tiene forma de objeto.`,
    );
  }
  return value;
}

function requireString(value: unknown, field: string): string {
  if (typeof value !== "string") {
    throw new ProtectedMappingError(
      `El campo «${field}» del contrato del gateway debe ser una cadena.`,
    );
  }
  return value;
}

/**
 * Mapea los parámetros del `turn.begin` del gateway a los argumentos planos
 * de `protected_turn_begin`.
 *
 * Elimina `sessionId` (credencial) y `engineId`/`generation` (conceptos del
 * harness) y aplana `sendInput`. El destino (puerto, generación) lo resuelve
 * Rust contra el supervisor verificado: `sendInput.profileId` (el perfil
 * gestionado que debe atender) SÍ se conserva —la resolución lo verifica
 * contra el store y la vinculación viva del supervisor—.
 */
export function mapProtectedTurnBeginArgs(
  params: unknown,
): Record<string, unknown> {
  const p = asObject(params, "params");
  const conversationId = requireString(p.conversationId, "conversationId");
  const userMessage = asObject(p.userMessage, "userMessage");
  const assistantMessage = asObject(p.assistantMessage, "assistantMessage");
  const sendInput = asObject(p.sendInput ?? {}, "sendInput");

  const input: Record<string, unknown> = {
    conversationId,
    userMessage,
    assistantMessage,
    profileId:
      typeof sendInput.profileId === "string" ? sendInput.profileId : "",
  };
  if (sendInput.messages !== undefined) input.messages = sendInput.messages;
  if (sendInput.prompt !== undefined) input.prompt = sendInput.prompt;
  if (sendInput.system !== undefined) input.system = sendInput.system;
  if (sendInput.model !== undefined) input.model = sendInput.model;
  if (sendInput.temperature !== undefined) {
    input.temperature = sendInput.temperature;
  }
  if (sendInput.maxTokens !== undefined) input.maxTokens = sendInput.maxTokens;
  if (sendInput.thinking !== undefined) input.thinking = sendInput.thinking;
  if (sendInput.skills !== undefined) input.skills = sendInput.skills;
  if (sendInput.apps !== undefined) input.apps = sendInput.apps;
  if (sendInput.attachments !== undefined) input.attachments = sendInput.attachments;
  input.stream = sendInput.stream === true;
  return input;
}

/** Mapea `turn.confirm` → argumentos de `protected_turn_confirm` (elimina
 *  `sessionId`). */
export function mapProtectedTurnConfirmArgs(
  params: unknown,
): Record<string, unknown> {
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

/** Mapea `turn.abandon` → argumentos de `protected_turn_abandon` (elimina
 *  `sessionId`). */
export function mapProtectedTurnAbandonArgs(
  params: unknown,
): Record<string, unknown> {
  const p = asObject(params, "params");
  return {
    input: {
      conversationId: requireString(p.conversationId, "conversationId"),
      requestId: requireString(p.requestId, "requestId"),
      messageId: requireString(p.messageId, "messageId"),
    },
  };
}

/** Mapea `turn.reconcile` → argumentos de `protected_turn_reconcile`
 *  (elimina `sessionId`; `outcome` ya es compatible camelCase). */
export function mapProtectedTurnReconcileArgs(
  params: unknown,
): Record<string, unknown> {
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

/** Rechazo del adaptador protegido (misma forma `{code, message}` que
 *  traduce el cliente fino del gateway sin pérdida). */
export class ProtectedIpcError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "ProtectedIpcError";
    this.code = code;
  }
}

/**
 * Adaptador del contrato del gateway sobre el IPC protegido de Tauri:
 * implementa `SessionGatewayTransport` mapeando cada operación a su comando
 * `protected_*` y eliminando `sessionId`/`engineId`/`generation`.
 *
 * Los eventos de inferencia NO pasan por este puerto: cada `turn.begin` crea
 * un `Channel` propio que se entrega al comando como `onEvent`; Rust lo
 * resuelve sobre el webview invocante y entrega los eventos a `onEvent` (en
 * orden). Un evento con forma no reconocida se descarta (se cuenta), nunca
 * se interpreta.
 */
export class ProtectedIpcTransport implements SessionGatewayTransport {
  private readonly ipc: ProtectedIpc;
  private readonly onEvent: (event: InferenceEventDto) => void;
  /** Contador de eventos de forma no reconocida (se declara, no se oculta). */
  private discardedEvents = 0;

  constructor(
    ipc: ProtectedIpc,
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
          "protected_turn_confirm",
          mapProtectedTurnConfirmArgs(params),
        );
      case "turn.abandon":
        return this.ipc.invoke(
          "protected_turn_abandon",
          mapProtectedTurnAbandonArgs(params),
        );
      case "turn.reconcile":
        return this.ipc.invoke(
          "protected_turn_reconcile",
          mapProtectedTurnReconcileArgs(params),
        );
      case "turn.cancel": {
        const p = asObject(params, "params");
        return this.ipc.invoke("protected_turn_cancel", {
          requestId: requireString(p.requestId, "requestId"),
        });
      }
      default:
        throw new ProtectedIpcError(
          "invalidRequest",
          `La operación «${op}» no existe en la ruta protegida.`,
        );
    }
  }

  private async beginTurn(params: unknown): Promise<unknown> {
    const input = mapProtectedTurnBeginArgs(params);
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
    return this.ipc.invoke("protected_turn_begin", {
      input,
      onEvent: channel,
    });
  }
}

/* ─────────────── Operaciones directas (estado / conversaciones) ─────────────── */

/** Estado declarado de la ruta protegida (nunca falla por el estado de la
 *  ruta: declara la situación entera, incluido el modo activo). */
export async function protectedStatus(
  ipc: ProtectedIpc,
): Promise<ProtectedStatusDto> {
  const result = await ipc.invoke("protected_status", {});
  if (!isProtectedStatusDto(result)) {
    throw new ProtectedIpcError(
      "malformedResponse",
      "El estado de la ruta protegida devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Crea una conversación en la base de producción (mutación protegida por la
 *  autoridad interna de Rust). */
export async function protectedConversationCreate(
  ipc: ProtectedIpc,
  input: NewConversationInputDto,
): Promise<ConversationRecordDto> {
  const result = await ipc.invoke("protected_conversation_create", { input });
  if (!isConversationRecordDto(result)) {
    throw new ProtectedIpcError(
      "malformedResponse",
      "La creación de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Las conversaciones de un proyecto de Programar (T8, fase 2). */
export async function projectConversationsList(
  ipc: ProtectedIpc,
  projectId: string,
): Promise<ConversationSummaryDto[]> {
  const result = await ipc.invoke("project_conversations_list", { projectId });
  if (!Array.isArray(result) || !result.every((item) => isConversationSummaryDto(item))) {
    throw new ProtectedIpcError(
      "malformedResponse",
      "El listado de conversaciones devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Crea una conversación dentro de un proyecto. */
export async function projectConversationCreate(
  ipc: ProtectedIpc,
  projectId: string,
  input: NewConversationInputDto,
): Promise<ConversationRecordDto> {
  const result = await ipc.invoke("project_conversation_create", { projectId, input });
  if (!isConversationRecordDto(result)) {
    throw new ProtectedIpcError(
      "malformedResponse",
      "La creación de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Lectura de verificación de una conversación de la base de producción (con
 *  sus mensajes en orden `seq`). */
export async function protectedConversationGet(
  ipc: ProtectedIpc,
  conversationId: string,
): Promise<ConversationWithMessagesDto | null> {
  const result = await ipc.invoke("protected_conversation_get", {
    conversationId,
  });
  if (result === null) return null;
  if (!isConversationWithMessagesDto(result)) {
    throw new ProtectedIpcError(
      "malformedResponse",
      "La lectura de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Listado de las conversaciones almacenadas: resúmenes en el orden del
 *  store (`updated_at_ms` desc, `id` asc). Solo lectura; la recuperación de
 *  arranque la lineariza el backend antes de responder. */
export async function protectedConversationsList(
  ipc: ProtectedIpc,
): Promise<ConversationSummaryDto[]> {
  const result = await ipc.invoke("protected_conversations_list", {});
  if (
    !Array.isArray(result) ||
    !result.every((item) => isConversationSummaryDto(item))
  ) {
    throw new ProtectedIpcError(
      "malformedResponse",
      "El listado de conversaciones devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Renombrado persistente de una conversación: mutación protegida por la
 *  autoridad interna de Rust. Devuelve `true` si cambió; una conversación
 *  inexistente se rechaza con el código del store. */
export async function protectedConversationRename(
  ipc: ProtectedIpc,
  conversationId: string,
  newTitle: string,
): Promise<boolean> {
  const result = await ipc.invoke("protected_conversation_rename", {
    conversationId,
    newTitle,
  });
  if (typeof result !== "boolean") {
    throw new ProtectedIpcError(
      "malformedResponse",
      "El renombrado de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Instrucciones de una conversación (T8, fase 1b); `null` = las quita. Mismas
 *  comprobaciones que renombrar. */
export async function protectedConversationInstructions(
  ipc: ProtectedIpc,
  conversationId: string,
  instructions: string | null,
): Promise<boolean> {
  const result = await ipc.invoke("protected_conversation_instructions", {
    conversationId,
    instructions,
  });
  if (typeof result !== "boolean") {
    throw new ProtectedIpcError(
      "malformedResponse",
      "El cambio de instrucciones devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Pone a la vista la rama que pasa por un mensaje, hasta lo último que se
 *  escribió en ella, y la devuelve (T8, fase 1c). */
export async function protectedConversationShowVersion(
  ipc: ProtectedIpc,
  conversationId: string,
  messageId: string,
): Promise<ConversationWithMessagesDto | null> {
  const result = await ipc.invoke("protected_conversation_show_version", {
    conversationId,
    messageId,
  });
  if (result !== null && !isConversationWithMessagesDto(result)) {
    throw new ProtectedIpcError(
      "malformedResponse",
      "El cambio de versión devolvió una forma no reconocida.",
    );
  }
  return result;
}

/** Borrado persistente de una conversación con sus mensajes: mutación
 *  protegida por la autoridad interna de Rust. Idempotente a nivel de fila.
 *  La confirmación de la UI es responsabilidad del frontend. */
export async function protectedConversationDelete(
  ipc: ProtectedIpc,
  conversationId: string,
): Promise<boolean> {
  const result = await ipc.invoke("protected_conversation_delete", {
    conversationId,
  });
  if (typeof result !== "boolean") {
    throw new ProtectedIpcError(
      "malformedResponse",
      "El borrado de conversación devolvió una forma no reconocida.",
    );
  }
  return result;
}
