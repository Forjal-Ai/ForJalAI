/**
 * Kit compartido de pruebas de inferencia (Fase 2.1E.3B.4).
 * No es una suite: lo consumen `inferenceController.test.ts` y
 * `conversationProvider.test.tsx`. Proporciona un transporte falso
 * guionizado —el ÚNICO sustituto del IPC real— y fábricas de eventos que
 * replican exactamente el contrato de `src-tauri/src/engines/chat_ipc.rs`.
 */

import type {
  ChatCancelResultDto,
  ChatSendAckDto,
  ChatSendInputDto,
  InferenceEventDto,
  InferenceEventSource,
} from "../inference";
import type { AssistantMessageDto, InferenceTransport } from "../inferenceController";
import type { SupervisorStatusDto } from "../supervisor";

export interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason: unknown) => void;
}

export function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/**
 * Transporte IPC falso con control manual de cada promesa: las pruebas
 * deciden CUÁNDO se resuelve `send`/`cancel`, que es justo la carrera que
 * hay que poder reproducir (eventos antes o después del ack).
 */
export class FakeTransport implements InferenceTransport {
  readonly sendInputs: ChatSendInputDto[] = [];
  readonly cancelCalls: string[] = [];
  subscribeCount = 0;
  unsubscribeCount = 0;

  private readonly sendQueue: Deferred<ChatSendAckDto>[] = [];
  private readonly cancelQueue: Deferred<ChatCancelResultDto>[] = [];
  private readonly listeners = new Set<(event: unknown) => void>();

  readonly events: InferenceEventSource = {
    subscribe: (onEvent: (event: unknown) => void): (() => void) => {
      this.subscribeCount += 1;
      this.listeners.add(onEvent);
      return () => {
        this.unsubscribeCount += 1;
        this.listeners.delete(onEvent);
      };
    },
  };

  send(input: ChatSendInputDto): Promise<ChatSendAckDto> {
    this.sendInputs.push(input);
    const call = deferred<ChatSendAckDto>();
    this.sendQueue.push(call);
    return call.promise;
  }

  cancel(requestId: string): Promise<ChatCancelResultDto> {
    this.cancelCalls.push(requestId);
    const call = deferred<ChatCancelResultDto>();
    this.cancelQueue.push(call);
    return call.promise;
  }

  /** Publica por el canal como haría Tauri (forma cruda incluida). */
  emit(event: unknown): void {
    for (const listener of [...this.listeners]) listener(event);
  }

  resolveSend(requestId: string): void {
    this.sendQueue.shift()?.resolve({ requestId });
  }

  rejectSend(reason: unknown): void {
    this.sendQueue.shift()?.reject(reason);
  }

  resolveCancel(requestId: string, outcome: ChatCancelResultDto["outcome"]): void {
    this.cancelQueue.shift()?.resolve({ requestId, outcome });
  }

  rejectCancel(reason: unknown): void {
    this.cancelQueue.shift()?.reject(reason);
  }

  get pendingSends(): number {
    return this.sendQueue.length;
  }
}

/* ─────────────── Fábricas de eventos (contrato 3B.3) ─────────────── */

/**
 * Identificador real reportado por Basalt 0.5.7 en `/v1/models` (evidencia
 * de la 2.1E.3B.5.1). Las fábricas lo usan en lugar del antiguo `"default"`
 * fijo: el frontend debe presentar el id del motor tal cual, sin inventarlo.
 */
export const TEST_MODEL_ID = "Qwen3.8-Flash-Next UD-IQ2_XS";

export const started = (requestId: string, profileId = "profile-a"): InferenceEventDto => ({
  type: "started",
  requestId,
  profileId,
});

export const meta = (
  requestId: string,
  index: number,
  overrides: Partial<Extract<InferenceEventDto, { type: "meta" }>> = {},
): InferenceEventDto => ({
  type: "meta",
  requestId,
  index,
  chatId: "chat-1",
  model: TEST_MODEL_ID,
  created: 1000,
  ...overrides,
});

export const delta = (requestId: string, index: number, text: string): InferenceEventDto => ({
  type: "delta",
  requestId,
  index,
  text,
});

export const deltaWithReasoning = (
  requestId: string,
  index: number,
  text: string,
  reasoningContent: string,
): InferenceEventDto => ({
  type: "delta",
  requestId,
  index,
  text,
  reasoningContent,
});

/** Delta de SOLO razonamiento (3B.4.1): el campo `text` no viaja. */
export const deltaReasoningOnly = (
  requestId: string,
  index: number,
  reasoningContent: string,
): InferenceEventDto => ({
  type: "delta",
  requestId,
  index,
  reasoningContent,
});

/** Resultado no-streaming (3B.4.1): contenido y razonamiento viajan separados.
 *  `reasoningContent` siempre presente: `null` = el motor no lo informó. */
export const result = (
  requestId: string,
  content: string,
  overrides: Partial<Extract<InferenceEventDto, { type: "result" }>> = {},
): InferenceEventDto => ({
  type: "result",
  requestId,
  content,
  reasoningContent: null,
  model: TEST_MODEL_ID,
  finishReason: "stop",
  usage: null,
  ...overrides,
});

export const metrics = (
  requestId: string,
  index: number,
  overrides: Partial<Extract<InferenceEventDto, { type: "metrics" }>> = {},
): InferenceEventDto => ({
  type: "metrics",
  requestId,
  index,
  usage: null,
  timings: null,
  ...overrides,
});

export const finish = (requestId: string, index: number, reason = "stop"): InferenceEventDto => ({
  type: "finish",
  requestId,
  index,
  reason,
});

export const completed = (requestId: string): InferenceEventDto => ({
  type: "completed",
  requestId,
});

export const cancelled = (requestId: string): InferenceEventDto => ({
  type: "cancelled",
  requestId,
});

export const failed = (
  requestId: string,
  code = "streamAborted",
  message = "el flujo se abortó",
): InferenceEventDto => ({ type: "failed", requestId, code, message });

export const disconnected = (requestId: string): InferenceEventDto => ({
  type: "disconnected",
  requestId,
});

/* ─────────────── Ayudantes de aserción ─────────────── */

export function lastAssistant(
  messages: { role: string }[],
): AssistantMessageDto | null {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const message = messages[i];
    if (message.role === "assistant") {
      return message as AssistantMessageDto;
    }
  }
  return null;
}

export function supervisorStatus(
  overrides: Partial<SupervisorStatusDto> = {},
): SupervisorStatusDto {
  return {
    state: "ready",
    generation: 1,
    pid: 1234,
    exitCode: null,
    uptimeMs: 1000,
    lastError: null,
    profileId: "profile-a",
    startRequests: 1,
    stopRequests: 0,
    restartRequests: 0,
    readyCount: 1,
    unexpectedTerminations: 0,
    active: true,
    ...overrides,
  };
}

/** Drena microtareas/timers pendientes (cadenas `await` internas). */
export const flush = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));
