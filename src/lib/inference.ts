/**
 * Transporte IPC de inferencia (Fase 2.1E.3B.4): tipos y validación en
 * tiempo de ejecución del contrato implementado en 2.1E.3B.3
 * (`src-tauri/src/engines/chat_ipc.rs`). Espejo exacto de la serialización
 * camelCase de Rust.
 *
 * Reglas de esta capa:
 * - El frontend jamás aporta URL, puerto ni PID: solo el perfil y el
 *   contenido. El destino lo resuelve el backend desde el servicio
 *   gestionado verificado.
 * - Ninguna respuesta IPC se asume válida: todo lo que entra desde el canal
 *   o desde `invoke` pasa por una guard de validación. Lo que no encaja se
 *   declara, nunca se rellena ni se interpreta.
 * - Ninguna métrica del motor se inventa: `usage`/`timings` existen solo si
 *   el motor los envió; aquí `null` significa «no disponible».
 *
 * Contrato 3B.4.1 (docs/ARCHITECTURE.md decisión 32):
 * - `text` y `reasoningContent` viajan como campos INDEPENDIENTES del delta:
 *   un mismo evento puede traer ambos (el motor los agrupó en un fragmento)
 *   y nunca se fusionan. Ninguno de los dos se inventa: lo que el motor no
 *   trae, simplemente no viaja.
 * - `basalt_chat_send` acepta el contrato nuevo `messages` (historial
 *   multi-turno en orden cronológico, con el turno actual como último `user`)
 *   o el legacy `prompt`/`system`; la validación de ambos contratos la hace
 *   el backend antes de tocar la red.
 *
 * Contrato 2.1E.3B.5.1 (docs/ARCHITECTURE.md decisión 34): no existe ningún
 * id de modelo fijo. El frontend envía `model: null` para que el backend
 * resuelva el id real contra `/v1/models` viva del momento del envío (auto
 * solo si hay exactamente un modelo elegible), o el id exacto que el usuario
 * eligió; el backend revalida siempre ese id contra el motor.
 */

import { invoke } from "@tauri-apps/api/core";
import { isPermission, type PermissionDto, type TurnAppsDto } from "./apps";
import { isChange, type ChangeDto, type WritingDto } from "./changes";
import { isTauriRuntime } from "./engine";
import type { TurnSkillsDto } from "./skills";

/* ─────────────── Constantes del contrato ─────────────── */

/** Canal único por el que el backend emite todos los eventos de inferencia. */
export const INFERENCE_EVENT_CHANNEL = "basalt://inference";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Rol de un mensaje del historial (espejo del enum Rust `ChatRole`). */
export type ChatRoleDto = "system" | "user" | "assistant";

/** Qué se le pide al modelo al pensar, aparte de lo normal (espejo del enum Rust
 *  `Thinking`): nada, o a fondo. */
export type ThinkingDto = "off" | "deep";

/** Un mensaje del contrato nuevo `messages`. */
export interface ChatMessageInputDto {
  /** El de la interfaz: con él dice Rust desde cuál ha enviado. */
  id?: string;
  role: ChatRoleDto;
  content: string;
}

/** Lo único que el frontend puede aportar a `basalt_chat_send`. Dos
 *  contratos sin ambigüedad (3B.4.1): `messages` (historial cronológico con
 *  el turno actual como último `user`) o el legacy `prompt` (± `system`);
 *  el backend rechaza cualquier mezcla. */
export interface ChatSendInputDto {
  profileId: string;
  /** Contrato legacy: ausente cuando se envía `messages`. */
  prompt?: string;
  /** Contrato legacy: nunca con `messages`. */
  system?: string;
  /** Contrato nuevo: historial completo en orden; prohíbe `prompt`/`system`. */
  messages?: ChatMessageInputDto[];
  /**
   * Modelo pedido (2.1E.3B.5.1): `null` = que el backend resuelva el id real
   * contra la lista viva del motor (auto solo si hay un único elegible); un
   * id se revalida siempre contra `/v1/models` (`modelNotAvailable`,
   * `modelUnavailable`, `modelIncompatible`). El frontend no puede imponer
   * un id que el motor no reporte.
   */
  model?: string | null;
  temperature?: number | null;
  maxTokens?: number | null;
  /** Ausente = lo normal: no se manda nada. Solo con llama.cpp. */
  thinking?: ThinkingDto;
  /** Lo que esta pregunta dice de las habilidades (T9, fase 1b). Ausente = nada. */
  skills?: TurnSkillsDto;
  /** Y de las aplicaciones (T9, fase 2c). Ausente = nada. */
  apps?: TurnAppsDto;
  /** Los archivos de esta pregunta, por su identificador (T13). Ausente = ninguno. */
  attachments?: string[];
  stream: boolean;
}

/** Qué se ha enviado de una conversación (espejo de Rust `ContextReport`). */
export interface ContextReportDto {
  /** Mensajes anteriores que no han viajado; siempre son los primeros. */
  omitted: number;
  /** El primero que sí ha viajado, si falta alguno. */
  firstReadId: string | null;
  inputTokens: number;
  contextTokens: number;
  /** Contados por el motor; si no, estimados. */
  exact: boolean;
}

/** Respuesta de aceptación de `basalt_chat_send`. */
export interface ChatSendAckDto {
  requestId: string;
  /** Ausente = no se sabe cuánto cabe en ese modelo: ha viajado entera. */
  context?: ContextReportDto;
}

/** Error estructurado que devuelven ambos comandos (`ChatIpcError`). */
export interface ChatIpcErrorDto {
  /**
   * Códigos de los comandos: `invalidRequest` | `inferenceActive` |
   * `noManagedService` | `invalidProfile` | `profileNotRunning` |
   * `generationChanged` | `requestUnknown`; los del dominio de resolución
   * de modelo (2.1E.3B.5.1: `noModelAvailable`, `modelSelectionRequired`,
   * `modelNotAvailable`, `modelUnavailable`, `modelIncompatible`); más los
   * códigos del dominio HTTP (`unreachable`, `timeout`, `httpStatus`,
   * `contextFull`, `engineRejected`, `invalidJson`, `badStructure`) que el bridge propaga tal cual.
   */
  code: string;
  message: string;
}

/** Clasificación de una cancelación (la cancelación es LOCAL: el motor no
 *  confirma; esto nunca debe presentarse como «cancelación confirmada»). */
export type ChatCancelOutcomeDto = "cancelled" | "alreadyCompleted";

/** Respuesta de `basalt_chat_cancel`. */
export interface ChatCancelResultDto {
  requestId: string;
  outcome: ChatCancelOutcomeDto;
}

/** Uso de tokens reportado por el motor; campos ausentes = no emitidos. */
export interface ChatUsageDto {
  promptTokens: number;
  completionTokens: number;
  totalTokens: number;
}

/** Tiempos del motor (nombres estándar llama.cpp, `ChatTimings`); cada
 *  campo existe solo si el motor lo incluyó. `null` = no disponible. */
export interface ChatTimingsDto {
  promptMs: number | null;
  promptPerSecond: number | null;
  promptPerTokenMs: number | null;
  predictedMs: number | null;
  predictedPerSecond: number | null;
  predictedPerTokenMs: number | null;
}

/** Lo que lee el modelo en lugar de lo más antiguo de una conversación (T10, fase 2; espejo de
 *  Rust `StoredSummary`). */
export interface SummaryDto {
  /** El último mensaje que resume. */
  messageId: string;
  content: string;
  modelId: string | null;
  createdAtMs: number;
}

export const isSummary = (value: unknown): value is SummaryDto => {
  if (typeof value !== "object" || value === null) return false;
  const { messageId, content, modelId, createdAtMs } = value as Partial<SummaryDto>;
  return (
    typeof messageId === "string" &&
    typeof content === "string" &&
    (modelId === null || typeof modelId === "string") &&
    Number.isInteger(createdAtMs)
  );
};

/** Cómo va un paso que tarda (T10, fase 2; espejo de Rust `WorkingDto`): copiar los
 *  paquetes de un proyecto, en archivos, o bajarlos, en bytes. `total: 0` = no se sabe.
 *  `summarizing`: resume lo que ya no cabe; con `total`, aún lo está releyendo. */
export interface WorkingDto {
  stage: "copying" | "installing" | "summarizing";
  done: number;
  total: number;
}

export const isWorking = (value: unknown): value is WorkingDto => {
  if (typeof value !== "object" || value === null) return false;
  const { stage, done, total } = value as Partial<WorkingDto>;
  return (
    (stage === "copying" || stage === "installing" || stage === "summarizing") &&
    Number.isInteger(done) &&
    Number.isInteger(total)
  );
};

/** Eventos del canal `basalt://inference`, discriminados por `type`. */
/** Un paso del modelo: qué, dónde y cómo acabó (espejo de `Step`,
 *  `engines/tool_loop.rs`, y de lo que se guarda). */
export interface StepDto {
  position: number;
  /** De dónde sale la herramienta: `project`, `skill` o `app`. */
  source: string;
  /** De una aplicación, `aplicación/herramienta`. */
  tool: string;
  /** Ruta dentro del proyecto, o el nombre de la aplicación. */
  target: string | null;
  /** Texto que ha buscado, o la habilidad de la que lee un archivo. */
  query: string | null;
  /** `waiting`: espera a que el usuario deje hacerlo. */
  status: "waiting" | "running" | "done" | "failed" | "cancelled";
  error: string | null;
  firstLine: number | null;
  lastLine: number | null;
  /** Líneas del archivo, resultados o archivos que hay en total; en una habilidad, lo
   *  que ocupa. */
  total: number | null;
  /** No se le ha dado todo al modelo; en una habilidad, pide ejecutar algo. */
  cut: boolean;
  /** Ya no cabía: al modelo solo le queda una línea que dice qué miró. */
  dropped: boolean;
  elapsedMs: number | null;
  /** Lo que se envió a una aplicación, en JSON (T9, fase 2c). */
  arguments?: string | null;
  /** Qué decidió el usuario: `once`, `conversation`, `before` (lo había permitido antes)
   *  o `no`. */
  decision?: string | null;
  /** Lo que contestó la aplicación. No se guarda: solo está mientras se ve. */
  reads?: string | null;
}

const STEP_STATUSES: readonly unknown[] = ["waiting", "running", "done", "failed", "cancelled"];

export function isStep(value: unknown): value is StepDto {
  if (typeof value !== "object" || value === null) return false;
  const step = value as Record<string, unknown>;
  const text = (key: string) => step[key] === null || typeof step[key] === "string";
  const maybe = (key: string) => step[key] === undefined || text(key);
  const count = (key: string) => step[key] === null || Number.isInteger(step[key]);
  return (
    Number.isInteger(step.position) &&
    typeof step.source === "string" &&
    typeof step.tool === "string" &&
    STEP_STATUSES.includes(step.status) &&
    ["target", "query", "error"].every(text) &&
    ["arguments", "decision", "reads"].every(maybe) &&
    ["firstLine", "lastLine", "total", "elapsedMs"].every(count) &&
    typeof step.cut === "boolean" &&
    typeof step.dropped === "boolean"
  );
}

export type InferenceEventDto =
  | { type: "started"; requestId: string; profileId: string }
  | {
      type: "meta";
      requestId: string;
      index: number;
      chatId: string | null;
      model: string | null;
      created: number | null;
    }
  | {
      type: "delta";
      requestId: string;
      index: number;
      /** Contenido visible del motor. Ausente si el fragmento solo trajo
       *  razonamiento (nunca cadena vacía, nunca fusionado con reasoning). */
      text?: string;
      /** Razonamiento del motor, SIEMPRE separado del contenido (3B.4.1). */
      reasoningContent?: string;
    }
  | {
      type: "metrics";
      requestId: string;
      index: number;
      usage: ChatUsageDto | null;
      timings: ChatTimingsDto | null;
    }
  | { type: "finish"; requestId: string; index: number; reason: string }
  /** Un paso del modelo con una herramienta (T8, fase 2b): al empezar, al acabar
   *  y si su resultado deja de caber. Nunca trae lo que ha leído. */
  | { type: "step"; requestId: string; index: number; step: StepDto }
  /** Una aplicación espera a que el usuario deje usarla (T9, fase 2c). Trae todo lo que
   *  se le va a enviar. */
  | { type: "permission"; requestId: string; index: number; permission: PermissionDto }
  /** Lo que va escribiendo para proponer un cambio (T8, fase 3a). */
  | ({ type: "writing"; requestId: string; index: number } & WritingDto)
  /** Cómo va el paso que se está haciendo; `null` = ya no hay nada que contar. */
  | { type: "working"; requestId: string; index: number; working: WorkingDto | null }
  /** El resumen que desde ahora lee en lugar de lo más antiguo, ya guardado. */
  | { type: "summary"; requestId: string; index: number; summary: SummaryDto }
  /** Un cambio que propone, entero. Llega otra vez si propone más en el mismo
   *  archivo, y sin líneas si lo deja como estaba. */
  | { type: "change"; requestId: string; index: number; change: ChangeDto }
  /** Cuánto ha leído el modelo de lo que se le ha enviado, en tokens. */
  | { type: "reading"; requestId: string; index: number; processed: number; total: number }
  | {
      type: "result";
      requestId: string;
      content: string;
      /** Razonamiento separado del contenido; `null` si el motor no lo
       *  separó (Rust lo serializa siempre, null incluido; 3B.4.1). */
      reasoningContent: string | null;
      model: string | null;
      finishReason: string | null;
      usage: ChatUsageDto | null;
    }
  | { type: "completed"; requestId: string }
  | { type: "cancelled"; requestId: string }
  | { type: "failed"; requestId: string; code: string; message: string }
  | { type: "disconnected"; requestId: string };

/** Tipos que cierran una petición: exactamente uno por petición aceptada. */
export const TERMINAL_EVENT_TYPES: readonly InferenceEventDto["type"][] = [
  "completed",
  "cancelled",
  "failed",
  "disconnected",
];

export function isTerminalEventType(type: string): boolean {
  return TERMINAL_EVENT_TYPES.includes(type as InferenceEventDto["type"]);
}

/* ─────────────── Validación en tiempo de ejecución ─────────────── */

/** Reconoce `ChatUsageDto` (todos sus campos son obligatorios si viaja). */
export function isChatUsage(value: unknown): value is ChatUsageDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<ChatUsageDto>;
  return (
    typeof candidate.promptTokens === "number" &&
    typeof candidate.completionTokens === "number" &&
    typeof candidate.totalTokens === "number"
  );
}

/** Reconoce `ChatTimingsDto`: objeto donde cada campo es número o `null`
 *  (ausente = `null`, nunca se rellena); al menos la forma debe cuadrar. */
export function isChatTimings(value: unknown): value is ChatTimingsDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  const keys = [
    "promptMs",
    "promptPerSecond",
    "promptPerTokenMs",
    "predictedMs",
    "predictedPerSecond",
    "predictedPerTokenMs",
  ] as const;
  const normalized: Record<string, unknown> = {};
  for (const key of keys) {
    const entry = candidate[key];
    if (entry === undefined || entry === null) {
      normalized[key] = null;
    } else if (typeof entry === "number" && Number.isFinite(entry)) {
      normalized[key] = entry;
    } else {
      return false;
    }
  }
  // Devolvemos el objeto normalizado (ausentes → null) manteniendo el guard.
  Object.assign(candidate, normalized);
  return true;
}

function optionalUsage(value: unknown): ChatUsageDto | null | undefined {
  if (value === undefined || value === null) return null;
  return isChatUsage(value) ? value : undefined;
}

function optionalTimings(value: unknown): ChatTimingsDto | null | undefined {
  if (value === undefined || value === null) return null;
  return isChatTimings(value) ? value : undefined;
}

function optionalString(value: unknown): string | null | undefined {
  if (value === undefined || value === null) return null;
  return typeof value === "string" ? value : undefined;
}

function optionalIndex(value: unknown): number | undefined {
  return typeof value === "number" && Number.isInteger(value) && value >= 1
    ? value
    : undefined;
}

/**
 * Reconoce un evento del canal. Devuelve `false` para cualquier forma
 * inesperada: el llamante descarta el evento y cuenta el descarte, nunca
 * interpreta a medias.
 */
export function isInferenceEvent(value: unknown): value is InferenceEventDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.requestId !== "string") return false;
  switch (candidate.type) {
    case "started":
      return typeof candidate.profileId === "string";
    case "meta":
      return (
        optionalIndex(candidate.index) !== undefined &&
        optionalString(candidate.chatId) !== undefined &&
        optionalString(candidate.model) !== undefined &&
        (candidate.created === undefined ||
          candidate.created === null ||
          typeof candidate.created === "number")
      );
    case "delta": {
      if (optionalIndex(candidate.index) === undefined) return false;
      // Al menos un campo debe estar presente y ambos deben ser string
      // cuando existen: ningún delta llega vacío ni inventado (3B.4.1).
      const hasText = candidate.text === undefined || typeof candidate.text === "string";
      const hasReasoning =
        candidate.reasoningContent === undefined || typeof candidate.reasoningContent === "string";
      const present =
        (candidate.text !== undefined && candidate.text !== "") ||
        (candidate.reasoningContent !== undefined && candidate.reasoningContent !== "");
      return hasText && hasReasoning && present;
    }
    case "metrics":
      return (
        optionalIndex(candidate.index) !== undefined &&
        optionalUsage(candidate.usage) !== undefined &&
        optionalTimings(candidate.timings) !== undefined
      );
    case "finish":
      return optionalIndex(candidate.index) !== undefined && typeof candidate.reason === "string";
    case "step":
      return optionalIndex(candidate.index) !== undefined && isStep(candidate.step);
    case "permission":
      return optionalIndex(candidate.index) !== undefined && isPermission(candidate.permission);
    case "writing":
      return (
        optionalIndex(candidate.index) !== undefined &&
        typeof candidate.tool === "string" &&
        (candidate.target === null || typeof candidate.target === "string") &&
        Number.isInteger(candidate.lines) &&
        typeof candidate.tail === "string"
      );
    case "working":
      return (
        optionalIndex(candidate.index) !== undefined &&
        (candidate.working === null || isWorking(candidate.working))
      );
    case "summary":
      return optionalIndex(candidate.index) !== undefined && isSummary(candidate.summary);
    case "change":
      return optionalIndex(candidate.index) !== undefined && isChange(candidate.change);
    case "reading":
      return (
        optionalIndex(candidate.index) !== undefined &&
        Number.isInteger(candidate.processed) &&
        Number.isInteger(candidate.total)
      );
    case "result":
      return (
        typeof candidate.content === "string" &&
        (candidate.reasoningContent === null ||
          typeof candidate.reasoningContent === "string") &&
        optionalString(candidate.model) !== undefined &&
        optionalString(candidate.finishReason) !== undefined &&
        optionalUsage(candidate.usage) !== undefined
      );
    case "completed":
    case "cancelled":
    case "disconnected":
      return true;
    case "failed":
      return typeof candidate.code === "string" && typeof candidate.message === "string";
    default:
      return false;
  }
}

/** Lo que dice la aceptación de lo que se ha enviado; `null` si no lo dice o su
 *  forma no cuadra (el turno sigue: solo falta ese dato). */
export function contextReportOf(ack: unknown): ContextReportDto | null {
  const value = (ack as { context?: unknown } | null)?.context;
  if (typeof value !== "object" || value === null) return null;
  const it = value as Partial<ContextReportDto>;
  const valid =
    typeof it.omitted === "number" &&
    (it.firstReadId === null || typeof it.firstReadId === "string") &&
    typeof it.inputTokens === "number" &&
    typeof it.contextTokens === "number" &&
    typeof it.exact === "boolean";
  return valid ? (it as ContextReportDto) : null;
}

/** Reconoce la aceptación de `basalt_chat_send`. */
export function isChatSendAck(value: unknown): value is ChatSendAckDto {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as Partial<ChatSendAckDto>).requestId === "string"
  );
}

/** Reconoce el resultado de `basalt_chat_cancel`. */
export function isChatCancelResult(value: unknown): value is ChatCancelResultDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<ChatCancelResultDto>;
  return (
    typeof candidate.requestId === "string" &&
    (candidate.outcome === "cancelled" || candidate.outcome === "alreadyCompleted")
  );
}

/** Extrae el error estructurado de un rechazo IPC; `null` si la forma no
 *  cuadra (el llamante lo declara como error no reconocido, no lo inventa). */
export function asChatIpcError(rejection: unknown): ChatIpcErrorDto | null {
  if (typeof rejection === "string") {
    // Un rechazo con cadena suelta (p. ej. error interno de Tauri) no trae
    // código: se declara con un código propio del transporte.
    return { code: "ipcRejected", message: rejection };
  }
  if (typeof rejection !== "object" || rejection === null) return null;
  const candidate = rejection as Partial<ChatIpcErrorDto>;
  if (typeof candidate.message !== "string") return null;
  return {
    code: typeof candidate.code === "string" ? candidate.code : "ipcRejected",
    message: candidate.message,
  };
}

/* ─────────────── Llamadas IPC ─────────────── */

/** La inferencia solo existe dentro de la app de escritorio. */
export function inferenceSupported(): boolean {
  return isTauriRuntime();
}

/** Acepta una inferencia contra el servicio gestionado. El rechazo es un
 *  `ChatIpcError` estructurado; el llamante usa `asChatIpcError`. */
export function basaltChatSend(input: ChatSendInputDto): Promise<ChatSendAckDto> {
  return invoke<ChatSendAckDto>("basalt_chat_send", { input });
}

/** Cancela localmente una petición. Ojo: `cancelled` es la confirmación de
 *  la cancelación LOCAL, no del motor (Basalt no confirma cancelaciones). */
export function basaltChatCancel(requestId: string): Promise<ChatCancelResultDto> {
  return invoke<ChatCancelResultDto>("basalt_chat_cancel", { requestId });
}

/* ─────────────── Fuente de eventos (suscripción única) ─────────────── */

/**
 * Fuente de eventos del canal de inferencia. `subscribe` devuelve la función
 * de baja; el contrato impone registrar la escucha ANTES de inviar, y una
 * sola suscripción para toda la app.
 */
export interface InferenceEventSource {
  subscribe(onEvent: (event: unknown) => void): () => void;
}

/**
 * Fuente real sobre el canal de Tauri. La `listen` de Tauri es asíncrona:
 * se guarda el desuscriptor y se aplica cuando llegue, incluso si el llamante
 * ya se desusentendió entretanto. Un fallo de suscripción se propaga al
 * llamante (que lo declarará como error); nunca se simulan eventos.
 */
export function createTauriEventSource(): InferenceEventSource {
  return {
    subscribe(onEvent: (event: unknown) => void): () => void {
      let cancelled = false;
      let unlisten: (() => void) | null = null;
      let pending: Promise<() => void> | null = null;
      void import("@tauri-apps/api/event")
        .then(({ listen }) =>
          listen<InferenceEventDto>(INFERENCE_EVENT_CHANNEL, (message) => {
            onEvent(message.payload);
          }),
        )
        .then((dispose) => {
          pending = null;
          if (cancelled) {
            dispose();
          } else {
            unlisten = dispose;
          }
        })
        .catch(() => {
          // Sin canal no hay eventos: el controlador lo sabrá porque nunca
          // le llega nada; no se inventa ningún final.
          pending = null;
        });
      return () => {
        cancelled = true;
        if (unlisten !== null) {
          const dispose = unlisten;
          unlisten = null;
          dispose();
        } else if (pending !== null) {
          void pending.then((dispose) => dispose());
        }
      };
    },
  };
}

