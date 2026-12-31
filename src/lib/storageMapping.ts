/**
 * Mapeo del almacén al modelo de conversaciones (Fase 2.1E.3B.6.4-A, T2).
 *
 * Son funciones PURAS: sin IPC, sin SQLite, sin estado, sin mutación de la
 * entrada y sin efectos observables aparte del valor devuelto. Es la capa que
 * la hidratación de 2.1E.3B.6.4 necesitará, aislada para poder fijarla con
 * pruebas deterministas antes de conectar nada al controlador.
 *
 * Principios (declarados, no inventados):
 * - `null` en el almacén significa «no ocurrió / no se informó», nunca «se
 *   perdió». Aquí se conserva tal cual.
 * - El contrato de almacenamiento NO transporta observaciones del cliente
 *   (tiempos del cliente, número de deltas, cancelación incierta, eventos
 *   descartados). El modelo leído las deja en `null`: un dato ausente no se
 *   rellena con un `0` que parecería una medida.
 * - El orden visible es el `seq` que asignó el almacén. Si la lista llega
 *   desordenada, se ORDENA aquí y se DECLARA (`messagesOutOfOrder`); nunca se
 *   confía en el orden de llegada.
 * - Toda anomalía (estado ausente en un asistente, mensaje de otra
 *   conversación, `seq` repetido, id repetido) se enumera en `anomalies`. El
 *   mapeo NO corrige en silencio ni descarta filas: la información se
 *   conserva y el defecto se declara.
 * - Un estado NO terminal en el almacén es un turno que se interrumpió: se
 *   lista en `needsReconciliation`. No se afirma que el turno siguiera vivo ni
 *   que el contenido esté completo.
 */

import { fromStored } from "./attachments";
import type { ChatIpcErrorDto, ChatTimingsDto, ChatUsageDto } from "./inference";
import type {
  AssistantMessageDto,
  ConversationDto,
  TurnPhase,
  UserMessageDto,
} from "./inferenceController";
import {
  isTerminalStoredStatus,
  type ConversationWithMessagesDto,
  type MessageRecordDto,
  type StoredMessageStatusDto,
} from "./storage";

/* ─────────────── Modelo leído (read model) ─────────────── */

/** Los usuario persistidos caben exactos en `UserMessageDto`: el almacén
 *  guarda id, rol, contenido y fecha. No hay nada que inventar ni perder. */
export type HydratedUserMessageDto = UserMessageDto;

/** Mensaje asistente reconstruido desde una fila del almacén. Difiere del
 *  mensaje vivo deliberadamente en los campos que el almacén no transporta. */
export interface HydratedAssistantMessageDto
  extends Omit<
    AssistantMessageDto,
    | "profileId"
    | "phase"
    | "clientStartedAtMs"
    | "clientEndedAtMs"
    | "deltaCount"
    | "cancelUncertain"
    | "eventsDropped"
  > {
  /** La columna `profile_id` es nullable: `null` = no se registró. */
  profileId: string | null;
  /** Estado persistido. `null` = fila sin estado, lo cual CONTRADICE la
   *  regla del store (el asistente siempre nace con estado): se declara en
   *  `anomalies` y el mensaje queda candidato de reconciliación. */
  phase: TurnPhase | null;
  /** Observaciones del cliente: el almacén no las guarda. `null` = no
   *  conocidas, jamás `0` (un cero parecería una medición). */
  clientStartedAtMs: null;
  clientEndedAtMs: null;
  deltaCount: null;
  cancelUncertain: null;
  eventsDropped: null;
}

export type HydratedMessageDto = HydratedUserMessageDto | HydratedAssistantMessageDto;

/** Discriminador de rol del modelo leído: el llamante que necesita campos de
 *  asistente los pide así, en vez de afirmar el rol desde fuera. */
export function isHydratedAssistant(
  message: HydratedMessageDto,
): message is HydratedAssistantMessageDto {
  return message.role === "assistant";
}

/** Asistente en la posición indicada. No devuelve `undefined` ni hace un
 *  `cast`: si el rol no cuadra, la posición es un error del llamante y se
 *  declara como tal. */
export function assistantOf(
  messages: readonly HydratedMessageDto[],
  index: number,
): HydratedAssistantMessageDto {
  const message = messages[index];
  if (message === undefined || !isHydratedAssistant(message)) {
    throw new Error(
      `la posición ${index} no es un mensaje de asistente (${String(message?.role)})`,
    );
  }
  return message;
}

/** Anomalías declaradas durante el mapeo. Ninguna se corrige en silencio. */
export type MappingAnomaly =
  /** Fila de asistente sin `status`: contraviene la regla del store. */
  | { code: "assistantStatusMissing"; conversationId: string; messageId: string }
  /** Fila de usuario CON `status`: la regla del store prohíbe estado en usuario. */
  | {
      code: "userWithStatus";
      conversationId: string;
      messageId: string;
      status: StoredMessageStatusDto;
    }
  /** La fila apunta a otra conversación (FK rota o lectura mezclada). */
  | {
      code: "messageFromOtherConversation";
      conversationId: string;
      messageId: string;
      recordConversationId: string;
    }
  /** Dos filas con el mismo id: imposible con la clave primaria real. */
  | { code: "duplicateMessageId"; conversationId: string; messageId: string }
  /** Dos filas con el mismo `seq`: el orden entre ellas no está definido. */
  | { code: "duplicateSeq"; conversationId: string; seq: number; messageIds: string[] }
  /** La lista llegó fuera del orden `seq`: se ordenó aquí. */
  | { code: "messagesOutOfOrder"; conversationId: string };

/**
 * Conversación leída del almacén. `persisted: true` porque la fuente ES el
 * almacén: la fila existe, así que la creación está confirmada por lectura, no
 * por suposición. No afirma nada de los mensajes aparte de que el store devolvió
 * esas filas para esa conversación.
 */
export interface HydratedConversationDto
  extends Omit<ConversationDto, "messages" | "persisted"> {
  messages: HydratedMessageDto[];
  persisted: true;
  /** `profile_id` y `model_id` de la conversación: el modelo interno no los
   *  tiene; se conservan porque el almacén sí los guarda y la hidratación los
   *  necesitará para no cambiar de perfil al reabrir. */
  profileId: string | null;
  modelId: string | null;
  /** ids de mensajes de asistente cuyo estado persistido NO es terminal:
   *  turnos interrumpidos. Pendientes de reconciliación (2.1E.3B.6.4). */
  needsReconciliation: string[];
  anomalies: MappingAnomaly[];
}

/* ─────────────── Mapeo de una fila de mensaje ─────────────── */

/** Copia superficial de métricas: el modelo leído jamás comparte referencias
 *  con las filas de entrada (ningún llamante puede mutar el almacén por
 *  accidente tocando el resultado). */
function copyUsage(usage: ChatUsageDto | null): ChatUsageDto | null {
  if (usage === null) return null;
  return {
    promptTokens: usage.promptTokens,
    completionTokens: usage.completionTokens,
    totalTokens: usage.totalTokens,
  };
}

function copyTimings(timings: ChatTimingsDto | null): ChatTimingsDto | null {
  if (timings === null) return null;
  return {
    promptMs: timings.promptMs,
    promptPerSecond: timings.promptPerSecond,
    promptPerTokenMs: timings.promptPerTokenMs,
    predictedMs: timings.predictedMs,
    predictedPerSecond: timings.predictedPerSecond,
    predictedPerTokenMs: timings.predictedPerTokenMs,
  };
}

function copyError(error: ChatIpcErrorDto | null): ChatIpcErrorDto | null {
  if (error === null) return null;
  return { code: error.code, message: error.message };
}

/** Fila de usuario → `UserMessageDto` (campos exactos; el `status` de una fila
 *  de usuario no existe en el modelo: si lo trae, lo declara el llamante). */
export function mapStoredUserMessage(record: MessageRecordDto): HydratedUserMessageDto {
  return {
    id: record.id,
    role: "user",
    content: record.content,
    createdAtMs: record.createdAtMs,
  };
}

/**
 * Fila de asistente → mensaje asistente reconstruido.
 *
 * `meta` se reconstruye a partir de `model_id` porque el escritor lo deriva de
 * `meta.model` (`message.meta?.model ?? null`): el viaje de ida y vuelta es
 * exacto para ese campo. `chatId` y `created` no se almacenan, así que quedan
 * en `null`; si no hay modelo, `meta` completo es `null` (nada conocido).
 */
export function mapStoredAssistantMessage(record: MessageRecordDto): HydratedAssistantMessageDto {
  return {
    id: record.id,
    role: "assistant",
    content: record.content,
    reasoningContent: record.reasoningContent,
    createdAtMs: record.createdAtMs,
    requestId: record.requestId,
    profileId: record.profileId,
    phase: record.status,
    meta: record.modelId === null ? null : { chatId: null, model: record.modelId, created: null },
    finishReason: record.finishReason,
    usage: copyUsage(record.usage),
    timings: copyTimings(record.timings),
    error: copyError(record.error),
    thinking: record.thinking ?? null,
    clientStartedAtMs: null,
    clientEndedAtMs: null,
    deltaCount: null,
    cancelUncertain: null,
    eventsDropped: null,
  };
}

/** Dispatch por rol. Un rol desconocido es una violación del contrato de
 *  tipos: se lanza en vez de mapear a un mensaje inventado. */
export function mapStoredMessage(record: MessageRecordDto): HydratedMessageDto {
  if (record.role === "user") return mapStoredUserMessage(record);
  if (record.role === "assistant") return mapStoredAssistantMessage(record);
  throw new Error(
    `rol de mensaje no reconocido en el almacén: ${String(record.role)} (fila ${record.id})`,
  );
}

/* ─────────────── Mapeo de una conversación completa ─────────────── */

/** Copia ordenada por `seq` sin tocar la lista de entrada. `Array#sort` es
 *  estable en las implementaciones actuales: los empates conservan el orden
 *  recibido y el empate queda declarado en `anomalies`. */
export function sortMessagesBySeq(messages: readonly MessageRecordDto[]): MessageRecordDto[] {
  return [...messages].sort((a, b) => a.seq - b.seq);
}

/** Anomalías estructurales de la lista (orden, `seq` repetidos, ids
 *  repetidos, filas ajenas, estados obligatorios por rol). */
function collectAnomalies(
  conversationId: string,
  messages: readonly MessageRecordDto[],
): MappingAnomaly[] {
  const anomalies: MappingAnomaly[] = [];

  for (let i = 1; i < messages.length; i += 1) {
    if (messages[i].seq < messages[i - 1].seq) {
      anomalies.push({ code: "messagesOutOfOrder", conversationId });
      break;
    }
  }

  const byId = new Map<string, MessageRecordDto[]>();
  const bySeq = new Map<number, MessageRecordDto[]>();
  for (const message of messages) {
    if (message.conversationId !== conversationId) {
      anomalies.push({
        code: "messageFromOtherConversation",
        conversationId,
        messageId: message.id,
        recordConversationId: message.conversationId,
      });
    }
    if (message.role === "assistant" && message.status === null) {
      anomalies.push({
        code: "assistantStatusMissing",
        conversationId,
        messageId: message.id,
      });
    }
    if (message.role === "user" && message.status !== null) {
      anomalies.push({
        code: "userWithStatus",
        conversationId,
        messageId: message.id,
        status: message.status,
      });
    }
    const ids = byId.get(message.id) ?? [];
    ids.push(message);
    byId.set(message.id, ids);
    const seqs = bySeq.get(message.seq) ?? [];
    seqs.push(message);
    bySeq.set(message.seq, seqs);
  }
  for (const [id, rows] of byId) {
    if (rows.length > 1) anomalies.push({ code: "duplicateMessageId", conversationId, messageId: id });
  }
  for (const [seq, rows] of bySeq) {
    if (rows.length > 1) {
      anomalies.push({
        code: "duplicateSeq",
        conversationId,
        seq,
        messageIds: rows.map((row) => row.id),
      });
    }
  }
  return anomalies;
}

/**
 * Conversación + mensajes del almacén → modelo de conversaciones.
 *
 * No es una hidratación: no toca el controlador ni decide qué hacer con los
 * turnos interrumpidos. Reconstruye el estado tal como el almacén lo declaró y
 * enumera lo que no puede saberse.
 */
export function mapStoredConversation(
  record: ConversationWithMessagesDto,
): HydratedConversationDto {
  const ordered = sortMessagesBySeq(record.messages);
  const branches = (message: HydratedMessageDto, index: number): HydratedMessageDto => {
    if (message.role === "user") {
      const versions = record.versions?.[message.id];
      const files = record.attachments?.[message.id]?.map(fromStored);
      return {
        ...message,
        ...(versions === undefined ? {} : { versions }),
        ...(files === undefined ? {} : { files }),
      };
    }
    const steps = record.steps?.[message.id];
    const changes = record.changes?.[message.id];
    const answer = {
      ...message,
      ...(steps === undefined ? {} : { steps }),
      ...(changes === undefined ? {} : { changes }),
    };
    // Se guarda cuántos no leyó; en esta rama, eso dice desde cuál leyó.
    const unread = ordered[index]!.unreadMessages;
    return unread === undefined
      ? answer
      : {
          ...answer,
          context: {
            firstReadId: unread > 0 ? (ordered[unread]?.id ?? null) : null,
            exact: true,
          },
        };
  };
  return {
    id: record.id,
    title: record.title,
    system: record.systemPrompt,
    messages: ordered.map(mapStoredMessage).map(branches),
    ...(record.hiddenMessages === undefined ? {} : { hiddenMessages: record.hiddenMessages }),
    ...(record.summaries === undefined ? {} : { summaries: record.summaries }),
    createdAtMs: record.createdAtMs,
    updatedAtMs: record.updatedAtMs,
    persisted: true,
    profileId: record.profileId,
    modelId: record.modelId,
    needsReconciliation: ordered
      .filter(
        (message) =>
          message.role === "assistant" &&
          (message.status === null || !isTerminalStoredStatus(message.status)),
      )
      .map((message) => message.id),
    anomalies: collectAnomalies(record.id, record.messages),
  };
}

/** Lista de conversaciones leídas. El orden de entrada se conserva (el store
 *  ordena las listadas por `updatedAtMs` desc y `id` asc: aquí no se reordena,
 *  porque ese orden es del listado, no del contenido). */
export function mapStoredConversations(
  records: readonly ConversationWithMessagesDto[],
): HydratedConversationDto[] {
  return records.map(mapStoredConversation);
}

/** Fase terminal del modelo leído. `null` (estado ausente) nunca es terminal:
 *  un turno sin estado declarado sigue necesitando reconciliación. */
export function isHydratedPhaseTerminal(phase: TurnPhase | null): boolean {
  return phase !== null && isTerminalStoredStatus(phase);
}

/* ─────────────── Admisión de conversaciones leídas ─────────────── */

/**
 * Única anomalía que NO impide operar: el orden se corrigió aquí mismo y el
 * hecho queda declarado. El resto son violaciones de identidad o de las reglas
 * del almacén (fila ajena, `id` repetido, `seq` repetido, estado obligatorio
 * por rol), y una conversación así no puede convertirse en historial operativo:
 * si se admitiera, el historial enviado al modelo contendría filas ajenas, un
 * orden indeterminado entre mensajes empatados, o un turno cuyo estado real se
 * desconoce.
 */
type BlockingAnomalyCode = Exclude<MappingAnomaly["code"], "messagesOutOfOrder">;

/** Lo que impide admitir una conversación leída. Las anomalías bloqueantes
 *  reutilizan la forma declarada por el mapeo (misma información, sin
 *  duplicar); `conversationIdMismatch` nace aquí, porque `requestedId` es un
 *  dato del llamante, no del almacén. */
export type AdmissionDefect =
  | Extract<MappingAnomaly, { code: BlockingAnomalyCode }>
  | { code: "conversationIdMismatch"; conversationId: string; requestedId: string };

/** Conversación admitida: puede entrar en el historial operativo, en el modelo
 *  de peticiones y en la lista de reconciliación. `messages` ya viajan en orden
 *  `seq` (el mapeo ordenó) y `needsReconciliation` conserva los estados no
 *  terminales válidos: admitir no afirma que estén completos. */
export interface AdmittedConversationDto {
  admitted: true;
  conversation: HydratedConversationDto;
  /** Anomalías declaradas que NO impiden operar (hoy, el desorden corregido). */
  declared: MappingAnomaly[];
}

/** Conversación NO admitida. El veredicto NO expone la conversación a propósito:
 *  no hay forma práctica de usar sus filas por accidente. Quedan los ids y los
 *  defectos para el diagnóstico (3B.6.4 los mostrará/registrará). */
export interface RejectedConversationDto {
  admitted: false;
  /** Identificadores de las dos partes: si no coinciden, la discordancia se
   *  declara entera — no se decide en el mapeo de quién es la culpa. */
  requestedId: string;
  conversationId: string;
  /** Nunca vacío en este caso: si no hay defectos, la conversación se admitió. */
  defects: AdmissionDefect[];
  /** Anomalías no bloqueantes, igualmente declaradas. */
  declared: MappingAnomaly[];
}

export type ConversationAdmission = AdmittedConversationDto | RejectedConversationDto;

/**
 * Admisión PURA de una conversación ya mapeada (2.1E.3B.6.4-A.1, B).
 *
 * Decide si la fila leída puede mezclarse con el estado vivo del controlador.
 * No corrige nada, no inventa estados ausentes y no consulta el almacén: sobre
 * lo que el mapeo declaró, separa lo tolerable (orden corregido) de lo que
 * rompe la identidad o las reglas del store. Se aplica ANTES de insertar la
 * conversación en la historia operativa; un rechazo no es un fallo del
 * usuario ni una reparación pendiente, es una fila que no se toca.
 *
 * `requestedId` es el id con el que el llamante pidió la conversación (o el id
 * que esperaba en la lista): la discordancia se trata como defecto porque
 * admitir una fila con otro id mezclaría dos conversaciones distintas.
 */
export function admitHydratedConversation(
  conversation: HydratedConversationDto,
  requestedId: string,
): ConversationAdmission {
  const defects: AdmissionDefect[] = [];
  const declared: MappingAnomaly[] = [];

  if (conversation.id !== requestedId) {
    defects.push({
      code: "conversationIdMismatch",
      conversationId: conversation.id,
      requestedId,
    });
  }

  for (const anomaly of conversation.anomalies) {
    if (anomaly.code === "messagesOutOfOrder") {
      declared.push(anomaly);
      continue;
    }
    defects.push(anomaly);
  }

  if (defects.length > 0) {
    return {
      admitted: false,
      requestedId,
      conversationId: conversation.id,
      defects,
      declared,
    };
  }
  return { admitted: true, conversation, declared };
}
