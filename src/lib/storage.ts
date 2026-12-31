/**
 * Transporte IPC del almacenamiento de conversaciones (Fase 2.1E.3B.6.3).
 *
 * Espejo EXACTO de la serialización camelCase de
 * `src-tauri/src/storage/ipc.rs` (decisión 37). Reglas de esta capa:
 * - Ninguna respuesta IPC se asume válida: todo lo que devuelve `invoke`
 *   pasa por una guard de validación en tiempo de ejecución. Lo que no
 *   cuadra se declara (`storageShapeRejected`), nunca se rellena ni se
 *   interpreta a medias — el mismo criterio que `inference.ts` desde 3B.4.
 * - El contrato es camelCase estricto: una clave ausente es un fallo, no
 *   un `null`. Así, una regresión snake_case (la de la decisión 35) se
 *   detecta aquí y no en la UI. Las pruebas de `storage.test.ts` fijan el
 *   JSON real que produce `serde`.
 * - El frontend aporta SOLO datos: ids estables, timestamps epoch ms y
 *   contenido. Jamás rutas, SQL ni nombres de archivo (la ubicación de la
 *   base la fija Rust, decisión 37). El `seq` nunca viaja: lo asigna el
 *   store.
 * - Los rechazos `{code, message}` se conservan tipados: la UI reacciona
 *   por código estable (`asStorageError`), no por el texto.
 * - El almacenamiento es local y NO cifrado; esta capa no afirma lo
 *   contrario en ningún mensaje.
 * - La exclusividad entre instancias la impone el sistema operativo en el
 *   backend (decisión 45): `storageOccupied` y `storageLockUnavailable`
 *   declaran que esta ventana NO abrió la base —ni la creó ni la tocó—, no
 *   que los datos se perdieran.
 */

import { invoke } from "@tauri-apps/api/core";
import { isStoredAttachment, type StoredAttachmentDto } from "./attachments";
import { isChange, type ChangesByMessage } from "./changes";
import {
  isStep,
  isSummary,
  type StepDto,
  type SummaryDto,
  type ThinkingDto,
} from "./inference";
import { isTauriRuntime } from "./engine";

/* ─────────────── Códigos estables del dominio (StorageError::code) ─────────────── */

/** Códigos de error que devuelve el dominio de almacenamiento (Rust
 *  `StorageError::code` + los dos propios del puente IPC). */
export type StorageErrorCode =
  | "invalidInput"
  | "conversationNotFound"
  | "messageNotFound"
  | "conversationIdAlreadyExists"
  | "messageIdAlreadyExists"
  | "terminalConflict"
  | "tooLarge"
  | "incompatibleSchema"
  | "corrupted"
  | "storageUnavailable"
  /** Otra instancia tiene la base en exclusiva (bloqueo real del SO, decisión
   *  45): esta aplicación no la abrió ni la tocó. */
  | "storageOccupied"
  /** No se pudo garantizar la exclusividad antes de abrir la base: sin
   *  autoridad de escritura, la base no se abrió (decisión 45). */
  | "storageLockUnavailable"
  /** El rechazo IPC no traía forma `{code,message}` reconocible. */
  | "ipcRejected"
  /** La respuesta IPC trajo una forma que la guard rechazó. */
  | "storageShapeRejected";

/** Error devuelto por todos los comandos `storage_*` (`StorageCommandError`). */
export interface StorageCommandErrorDto {
  code: string;
  message: string;
}

/* ─────────────── DTOs de salida (espejo de `storage/types.rs`) ─────────────── */

/** Rol persistido (`MessageRole`, `rename_all = "lowercase"`). */
export type StoredMessageRoleDto = "user" | "assistant";

export const STORED_MESSAGE_ROLES: readonly StoredMessageRoleDto[] = [
  "user",
  "assistant",
];

/** Estado de inferencia persistido (`MessageStatus`): los nombres coinciden
 *  campo a campo con `TurnPhase` del controlador (decisión 36). */
export type StoredMessageStatusDto =
  | "submitting"
  | "streaming"
  | "cancelling"
  | "completed"
  | "cancelled"
  | "failed"
  | "disconnected";

export const STORED_MESSAGE_STATUSES: readonly StoredMessageStatusDto[] = [
  "submitting",
  "streaming",
  "cancelling",
  "completed",
  "cancelled",
  "failed",
  "disconnected",
];

export const TERMINAL_STORED_STATUSES: readonly StoredMessageStatusDto[] = [
  "completed",
  "cancelled",
  "failed",
  "disconnected",
];

export function isStoredMessageStatus(value: unknown): value is StoredMessageStatusDto {
  return (
    typeof value === "string" &&
    (STORED_MESSAGE_STATUSES as readonly string[]).includes(value)
  );
}

export function isTerminalStoredStatus(status: StoredMessageStatusDto): boolean {
  return TERMINAL_STORED_STATUSES.includes(status);
}

/** Métricas de tokens (`StoredUsage`: los tres campos viajan siempre). */
export interface StoredUsageDto {
  promptTokens: number;
  completionTokens: number;
  totalTokens: number;
}

/** Métricas de tiempo (`StoredTimings`): los seis campos viajan siempre,
 *  `null` = el motor no lo informó. `null` en el objeto completo = ninguna. */
export interface StoredTimingsDto {
  promptMs: number | null;
  promptPerSecond: number | null;
  promptPerTokenMs: number | null;
  predictedMs: number | null;
  predictedPerSecond: number | null;
  predictedPerTokenMs: number | null;
}

/** Error terminal persistido (`StoredError`). */
export interface StoredErrorDto {
  code: string;
  message: string;
}

/** Conversación leída del almacén (`ConversationRecord`). */
export interface ConversationRecordDto {
  id: string;
  title: string;
  systemPrompt: string | null;
  profileId: string | null;
  modelId: string | null;
  createdAtMs: number;
  updatedAtMs: number;
}

/** Resumen de listado (`ConversationSummary`; orden del store:
 *  `updatedAtMs` desc, `id` asc). */
export interface ConversationSummaryDto {
  id: string;
  title: string;
  createdAtMs: number;
  updatedAtMs: number;
  messageCount: number;
}

/** Mensaje persistido (`MessageRecord`). `null` = columna `NULL` = «no
 *  ocurrió / no se informó», nunca «se perdió». */
export interface MessageRecordDto {
  id: string;
  conversationId: string;
  seq: number;
  role: StoredMessageRoleDto;
  content: string;
  reasoningContent: string | null;
  status: StoredMessageStatusDto | null;
  requestId: string | null;
  profileId: string | null;
  modelId: string | null;
  finishReason: string | null;
  error: StoredErrorDto | null;
  usage: StoredUsageDto | null;
  timings: StoredTimingsDto | null;
  createdAtMs: number;
  /** Mensajes anteriores que el modelo ya no leyó al contestar (T8, fase 1c).
   *  Ausente = no se sabe. */
  unreadMessages?: number;
  /** Cuánto se le pidió que pensara; ausente = lo normal. */
  thinking?: ThinkingDto;
}

/** Conversación + los mensajes de la rama que se ve, en orden `seq`
 *  (`ConversationWithMessages`; `#[serde(flatten)]`: los campos de la
 *  conversación van en el mismo nivel). */
export interface ConversationWithMessagesDto extends ConversationRecordDto {
  messages: MessageRecordDto[];
  /** Las versiones de cada pregunta visible que tiene más de una, contándola a
   *  ella (T8, fase 1c). Ausente = ninguna. */
  versions?: Record<string, string[]>;
  /** Mensajes en las ramas que no se ven. Ausente = ninguno. */
  hiddenMessages?: number;
  /** Los pasos de cada respuesta, por su identificador (T8, fase 2c). Ausente =
   *  ninguno. */
  steps?: Record<string, StepDto[]>;
  /** Los cambios que propuso cada respuesta, por su identificador (T8, fase 3c).
   *  Ausente = ninguno. */
  changes?: ChangesByMessage;
  /** Los resúmenes que valen en lo que se ve, por orden: manda el último (T10, fase 2).
   *  Ausente = ninguno. */
  summaries?: SummaryDto[];
  /** Los archivos de cada pregunta, por su identificador (T13). Ausente = ninguno. */
  attachments?: Record<string, StoredAttachmentDto[]>;
}

/** Estado del almacenamiento (`StorageStatusDto`). */
export interface StorageStatusDto {
  available: boolean;
  schemaVersion: number | null;
  error: StorageCommandErrorDto | null;
}

/* ─────────────── DTOs de entrada (espejo de `storage/ipc.rs`) ─────────────── */

/** Entrada de `storage_conversation_create` (`NewConversationInputDto`). */
export interface NewConversationInputDto {
  id: string;
  title: string;
  systemPrompt: string | null;
  profileId: string | null;
  modelId: string | null;
  createdAtMs: number;
  updatedAtMs: number;
}

/** Entrada de `storage_message_append` (`NewMessageInputDto`). `seq` no
 *  existe aquí: lo asigna el store. */
export interface NewMessageInputDto {
  /** Detrás de qué mensaje va (T8, fase 1c); `after: null` = es el primero.
   *  Ausente = detrás del último que se ve. */
  follows?: { after: string | null };
  id: string;
  role: StoredMessageRoleDto;
  content: string;
  reasoningContent: string | null;
  status: StoredMessageStatusDto | null;
  requestId: string | null;
  profileId: string | null;
  modelId: string | null;
  createdAtMs: number;
}

/** Entrada de `storage_message_progress` (`MessageProgressInputDto`):
 *  `null` conserva lo almacenado; solo estados no terminales. */
export interface MessageProgressInputDto {
  content: string | null;
  reasoningContent: string | null;
  status: StoredMessageStatusDto | null;
  requestId: string | null;
  profileId: string | null;
  modelId: string | null;
  usage: StoredUsageDto | null;
  timings: StoredTimingsDto | null;
}

/** Entrada de `storage_message_finish` (`MessageFinishInputDto`). */
export interface MessageFinishInputDto {
  status: StoredMessageStatusDto;
  content: string;
  reasoningContent: string | null;
  requestId: string | null;
  profileId: string | null;
  modelId: string | null;
  finishReason: string | null;
  error: StoredErrorDto | null;
  usage: StoredUsageDto | null;
  timings: StoredTimingsDto | null;
}

/* ─────────────── Validación en tiempo de ejecución ─────────────── */

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/** Entero seguro de epoch ms / contador: presente, finito e íntegro. */
function isInt(value: unknown): boolean {
  return typeof value === "number" && Number.isSafeInteger(value);
}

function isString(value: unknown): value is string {
  return typeof value === "string";
}

function isStringOrNull(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

function isNumberOrNull(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isFinite(value));
}

export function isStorageCommandError(value: unknown): value is StorageCommandErrorDto {
  return isRecord(value) && isString(value.code) && isString(value.message);
}

export function isStoredUsageDto(value: unknown): value is StoredUsageDto {
  return (
    isRecord(value) && isInt(value.promptTokens) && isInt(value.completionTokens) && isInt(value.totalTokens)
  );
}

/** `StoredTimings` viaja con los seis camelCase siempre presentes. */
export function isStoredTimingsDto(value: unknown): value is StoredTimingsDto {
  return (
    isRecord(value) &&
    isNumberOrNull(value.promptMs) &&
    isNumberOrNull(value.promptPerSecond) &&
    isNumberOrNull(value.promptPerTokenMs) &&
    isNumberOrNull(value.predictedMs) &&
    isNumberOrNull(value.predictedPerSecond) &&
    isNumberOrNull(value.predictedPerTokenMs)
  );
}

export function isStoredErrorDto(value: unknown): value is StoredErrorDto {
  return isRecord(value) && isString(value.code) && isString(value.message);
}

/** `null` o valor válido. */
function optionalField<T>(
  value: unknown,
  check: (candidate: unknown) => candidate is T,
): value is T | null {
  return value === null || check(value);
}

export function isConversationRecordDto(value: unknown): value is ConversationRecordDto {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.title) &&
    isStringOrNull(value.systemPrompt) &&
    isStringOrNull(value.profileId) &&
    isStringOrNull(value.modelId) &&
    isInt(value.createdAtMs) &&
    isInt(value.updatedAtMs)
  );
}

export function isConversationSummaryDto(value: unknown): value is ConversationSummaryDto {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.title) &&
    isInt(value.createdAtMs) &&
    isInt(value.updatedAtMs) &&
    isInt(value.messageCount)
  );
}

export function isMessageRecordDto(value: unknown): value is MessageRecordDto {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.conversationId) &&
    isInt(value.seq) &&
    (value.role === "user" || value.role === "assistant") &&
    isString(value.content) &&
    isStringOrNull(value.reasoningContent) &&
    optionalField(value.status, isStoredMessageStatus) &&
    isStringOrNull(value.requestId) &&
    isStringOrNull(value.profileId) &&
    isStringOrNull(value.modelId) &&
    isStringOrNull(value.finishReason) &&
    optionalField(value.error, isStoredErrorDto) &&
    optionalField(value.usage, isStoredUsageDto) &&
    optionalField(value.timings, isStoredTimingsDto) &&
    isInt(value.createdAtMs) &&
    (value.unreadMessages === undefined || isInt(value.unreadMessages)) &&
    (value.thinking === undefined || value.thinking === "off" || value.thinking === "deep")
  );
}

/** `ConversationWithMessages` con `#[serde(flatten)]`: registro + `messages`
 *  en el mismo nivel, todos los mensajes válidos. */
export function isConversationWithMessagesDto(
  value: unknown,
): value is ConversationWithMessagesDto {
  if (!isConversationRecordDto(value)) return false;
  const { messages, versions, hiddenMessages, steps, changes, summaries, attachments } =
    value as unknown as Record<string, unknown>;
  if (!Array.isArray(messages)) return false;
  return (
    messages.every((message) => isMessageRecordDto(message)) &&
    (versions === undefined ||
      (isRecord(versions) &&
        Object.entries(versions).every(
          ([id, all]) => Array.isArray(all) && all.every(isString) && all.includes(id),
        ))) &&
    (hiddenMessages === undefined || isInt(hiddenMessages)) &&
    (steps === undefined ||
      (isRecord(steps) &&
        Object.values(steps).every((all) => Array.isArray(all) && all.every(isStep)))) &&
    (changes === undefined ||
      (isRecord(changes) &&
        Object.values(changes).every((all) => Array.isArray(all) && all.every(isChange)))) &&
    (summaries === undefined || (Array.isArray(summaries) && summaries.every(isSummary))) &&
    (attachments === undefined ||
      (isRecord(attachments) &&
        Object.values(attachments).every(
          (all) => Array.isArray(all) && all.every(isStoredAttachment),
        )))
  );
}

export function isStorageStatusDto(value: unknown): value is StorageStatusDto {
  return (
    isRecord(value) &&
    typeof value.available === "boolean" &&
    (value.schemaVersion === null || isInt(value.schemaVersion)) &&
    optionalField(value.error, isStorageCommandError)
  );
}

/** Extrae el error estructurado de un rechazo IPC (`StorageCommandError`
 *  serializado por Tauri); nunca se inventa un código ausente: se declara. */
export function asStorageError(rejection: unknown): StorageCommandErrorDto {
  if (isStorageCommandError(rejection)) return rejection;
  if (isString(rejection)) {
    return { code: "ipcRejected", message: rejection };
  }
  return {
    code: "ipcRejected",
    message: "El puente IPC devolvió un error sin forma reconocible.",
  };
}

/** Error propio del puente: la respuesta IPC llegó con una forma que la
 *  guard rechazó (regresión de contrato). No se maquilla la respuesta. */
export class StorageTransportError extends Error {
  readonly code: StorageErrorCode = "storageShapeRejected";
  readonly command: string;
  constructor(command: string) {
    super(
      `El comando ${command} devolvió una respuesta con una forma no reconocida; ` +
        "el almacenamiento no se ha tocado.",
    );
    this.name = "StorageTransportError";
    this.command = command;
  }
}

/* ─────────────── Puerta de validación de respuestas ─────────────── */

async function callValidated<T>(
  command: string,
  args: Record<string, unknown> | undefined,
  check: (value: unknown) => value is T,
): Promise<T> {
  const raw: unknown = await invoke(command, args);
  if (!check(raw)) throw new StorageTransportError(command);
  return raw;
}

/* ─────────────── Llamadas IPC (comandos de la decisión 37) ─────────────── */

/** Disponibilidad sin tocar el disco: siempre responde, nunca falla. */
export function storageStatus(): Promise<StorageStatusDto> {
  return callValidated("storage_status", undefined, isStorageStatusDto);
}

/** Listado en el orden del store (`updatedAtMs` desc, `id` asc). */
export function storageConversationsList(): Promise<ConversationSummaryDto[]> {
  return callValidated(
    "storage_conversations_list",
    undefined,
    (value: unknown): value is ConversationSummaryDto[] =>
      Array.isArray(value) && value.every(isConversationSummaryDto),
  );
}

/** `null` = la conversación no existe (el store no crea sustitutas). */
export function storageConversationGet(
  conversationId: string,
): Promise<ConversationWithMessagesDto | null> {
  return callValidated(
    "storage_conversation_get",
    { conversationId },
    (value: unknown): value is ConversationWithMessagesDto | null =>
      value === null || isConversationWithMessagesDto(value),
  );
}

/** No idempotente: un `id` repetido es `conversationIdAlreadyExists`. */
export function storageConversationCreate(
  input: NewConversationInputDto,
): Promise<ConversationRecordDto> {
  return callValidated("storage_conversation_create", { input }, isConversationRecordDto);
}

/** `true` siempre que la conversación existía (el NotFound no se aplana). */
export function storageConversationRename(
  conversationId: string,
  newTitle: string,
): Promise<boolean> {
  return callValidated(
    "storage_conversation_rename",
    { conversationId, newTitle },
    (value: unknown): value is boolean => typeof value === "boolean",
  );
}

/** `true` si había algo que borrar; idempotente en el store. */
export function storageConversationDelete(conversationId: string): Promise<boolean> {
  return callValidated(
    "storage_conversation_delete",
    { conversationId },
    (value: unknown): value is boolean => typeof value === "boolean",
  );
}

export function storageMessageAppend(
  conversationId: string,
  input: NewMessageInputDto,
): Promise<MessageRecordDto> {
  return callValidated(
    "storage_message_append",
    { conversationId, input },
    isMessageRecordDto,
  );
}

export function storageMessageProgress(
  messageId: string,
  input: MessageProgressInputDto,
): Promise<MessageRecordDto> {
  return callValidated(
    "storage_message_progress",
    { messageId, input },
    isMessageRecordDto,
  );
}

export function storageMessageFinish(
  messageId: string,
  input: MessageFinishInputDto,
): Promise<MessageRecordDto> {
  return callValidated(
    "storage_message_finish",
    { messageId, input },
    isMessageRecordDto,
  );
}

/* ─────────────── Puerto inyectable (consumido por el controlador) ─────────────── */

/**
 * Puerto de almacenamiento del controlador de conversaciones. Cada método
 * ya devuelve DTOs validados o lanza `StorageTransportError` / el rechazo
 * IPC original (forma `{code,message}`). La producción pasa la
 * implementación real sobre `invoke`; las pruebas, un falso guionizado.
 */
export interface ConversationStoragePort {
  status(): Promise<StorageStatusDto>;
  listConversations(): Promise<ConversationSummaryDto[]>;
  getConversation(conversationId: string): Promise<ConversationWithMessagesDto | null>;
  createConversation(input: NewConversationInputDto): Promise<ConversationRecordDto>;
  renameConversation(conversationId: string, newTitle: string): Promise<boolean>;
  deleteConversation(conversationId: string): Promise<boolean>;
  appendMessage(
    conversationId: string,
    input: NewMessageInputDto,
  ): Promise<MessageRecordDto>;
  saveProgress(
    messageId: string,
    input: MessageProgressInputDto,
  ): Promise<MessageRecordDto>;
  finishMessage(messageId: string, input: MessageFinishInputDto): Promise<MessageRecordDto>;
}

/** Implementación real: la única que toca `invoke`. Fuera del runtime de
 *  escritorio falla declarado (`storageUnavailable`), sin efectos. */
export function createTauriStoragePort(): ConversationStoragePort {
  const guardUnavailable = <T>(run: () => Promise<T>): Promise<T> => {
    if (!isTauriRuntime()) {
      return Promise.reject({
        code: "storageUnavailable",
        message:
          "El almacenamiento de conversaciones solo existe en la aplicación de escritorio.",
      } satisfies StorageCommandErrorDto);
    }
    return run();
  };
  return {
    status: () => guardUnavailable(storageStatus),
    listConversations: () => guardUnavailable(storageConversationsList),
    getConversation: (conversationId) =>
      guardUnavailable(() => storageConversationGet(conversationId)),
    createConversation: (input) => guardUnavailable(() => storageConversationCreate(input)),
    renameConversation: (conversationId, newTitle) =>
      guardUnavailable(() => storageConversationRename(conversationId, newTitle)),
    deleteConversation: (conversationId) =>
      guardUnavailable(() => storageConversationDelete(conversationId)),
    appendMessage: (conversationId, input) =>
      guardUnavailable(() => storageMessageAppend(conversationId, input)),
    saveProgress: (messageId, input) =>
      guardUnavailable(() => storageMessageProgress(messageId, input)),
    finishMessage: (messageId, input) =>
      guardUnavailable(() => storageMessageFinish(messageId, input)),
  };
}
