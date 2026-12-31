/**
 * Kit compartido de pruebas del runtime experimental del AI Workspace
 * (T0.I4). No es una suite: lo consumen
 * `src/lib/__tests__/experimentalWorkspace.test.ts` (integración del
 * runtime con reloj e ids deterministas) y
 * `src/features/experimental/__tests__/experimentalWorkspace.test.tsx`
 * (comportamiento React/StrictMode con worker manual controlado por la
 * prueba). Proporciona el DOBLE del IPC experimental —el ÚNICO sustituto
 * del backend real— que replica el comportamiento OBSERVABLE de la ruta
 * (par de mensajes del turno, exclusión de admisión, rastreo del par,
 * vínculo terminal↔desenlace real, abandono con re-lectura,
 * reconciliación preservante, persister de progreso del backend,
 * retención determinista de lecturas para las pruebas de concurrencia).
 *
 * Las GARANTÍAS de dominio (autoridad, admisión, terminal, persistencia
 * incremental real, reconciliación preservante) viven en Rust y se
 * demuestran con SQLite real y el motor HTTP/SSE de pruebas en
 * `src-tauri/src/experimental/tests.rs`.
 */

import { expect } from "vitest";

import type {
  ExperimentalIpc,
  ExperimentalStatusDto,
} from "../experimentalIpc";
import {
  isTerminalStoredStatus,
  type MessageRecordDto,
  type StoredMessageStatusDto,
} from "../storage";
import {
  completed as completedEvent,
  cancelled as cancelledEvent,
  delta,
  deltaWithReasoning,
  failed as failedEvent,
  finish,
  meta,
  metrics,
  started,
} from "./inferenceTestKit";
import { ExperimentalWorkspaceRuntime } from "../experimentalWorkspace";

/* ─────────────── Ayudantes async ─────────────── */

/* ─────────────── Ayudantes async ─────────────── */

/** Drena microtareas y timers de un tick (cadenas `await` internas). */
export const flush = (): Promise<void> =>
  new Promise((resolve) => setTimeout(resolve, 0));

/** Espera activa hasta que el predicado se cumpla (límite de seguridad). */
export async function until(
  predicate: () => boolean,
  what: string,
  timeoutMs = 5_000,
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (!predicate()) {
    if (Date.now() > deadline) throw new Error(`timeout esperando «${what}»`);
    await flush();
  }
}

/* ─────────────── Backend experimental falso (frontera IPC simulada) ─────────────── */

/* ─────────────── Backend experimental falso (frontera IPC simulada) ─────────────── */

export interface FakeConversation {
  record: {
    id: string;
    title: string;
    systemPrompt: string | null;
    profileId: string | null;
    modelId: string | null;
    createdAtMs: number;
    updatedAtMs: number;
  };
  messages: MessageRecordDto[];
}

/** Input de mensaje del contrato del gateway (forma que viaja en
 *  `turn.begin`; el store la valida al nacer). */
export interface FakeMessageInput {
  id: string;
  role: "user" | "assistant";
  content: string;
  reasoningContent: string | null;
  status: StoredMessageStatusDto | null;
  requestId: string | null;
  profileId: string | null;
  modelId: string | null;
  createdAtMs: number;
}

/** Turno admitido por el gateway falso (exclusión + rastreo del par). */
export interface FakeActiveTurn {
  requestId: string;
  conversationId: string;
  assistantMessageId: string;
  channelIndex: number;
  /** Próximo índice de evento (monótono desde 1 en los eventos con índice). */
  index: number;
  /** La cancelación fue solicitada (el worker la observa entre fragmentos). */
  cancelRequested: boolean;
  /** Desenlace REAL que el worker emitirá (vínculo E2 de la confirmación). */
  outcome: "completed" | "cancelled" | "failed" | null;
  /** Terminal ya emitido por el worker. */
  terminalEmitted: boolean;
  content: string;
  reasoning: string;
  usage: { promptTokens: number; completionTokens: number; totalTokens: number } | null;
  finishReason: string | null;
}

export interface FakeBackendOptions {
  /** Guiones de rechazo por operación (null = éxito). */
  confirmReject?: { code: string; message: string } | null;
  /** Si `true`, `confirmReject` sólo rechaza la PRIMERA confirmación
   *  (fallo transitorio): las siguientes se resuelven con éxito. */
  confirmRejectOnce?: boolean;
  /** Guion del desenlace de las confirmaciones EN ORDEN DE LLAMADA
   *  (`null` = éxito). Agotado el guion aplica `confirmReject`/
   *  `confirmRejectOnce` como hasta ahora. Permite guiar flujos
   *  «primer turno confirma, segundo falla» de forma determinista. */
  confirmScript?: Array<{ code: string; message: string } | null>;
  abandonReject?: { code: string; message: string } | null;
  reconcileReject?: { code: string; message: string } | null;
  statusReject?: { code: string; message: string } | null;
  createReject?: { code: string; message: string } | null;
  /** Guiones de rechazo del listado / renombrado / borrado (T0.I5). */
  listReject?: { code: string; message: string } | null;
  renameReject?: { code: string; message: string } | null;
  deleteReject?: { code: string; message: string } | null;
  /** El worker falla en mitad del flujo (terminal `failed`). */
  engineError?: boolean;
  /** El persister del backend simula la escritura de progreso durante el
   *  streaming (efecto observable de `TurnProgressPersister` en Rust). */
  persistProgress?: boolean;
  /** Cuántas cesiones del bucle ocurre entre fragmentos del worker (las
   *  pruebas de streaming las usan para hacer observable el estado
   *  intermedio sin carrera contra la finalización). Por defecto 1. */
  interFragmentTicks?: number;
  /** El worker del turno NO corre automáticamente: `turn.begin` registra el
   *  turno pero no lanza el bucle de eventos. La prueba emite los eventos a
   *  su ritmo (envuelta en `act`, patrón de las pruebas React) y cierra el
   *  turno con `emitTerminalForActiveTurn()`. */
  manualWorker?: boolean;
  /** Sobrescrituras del estado declarado. */
  statusOverrides?: Partial<ExperimentalStatusDto>;
}

export const FAKE_PROFILE_ID = "experimental-test-engine";

export function fakeStatus(overrides?: Partial<ExperimentalStatusDto>): ExperimentalStatusDto {
  return {
    route: "experimental-ipc",
    windowLabel: "experimental",
    eventDelivery: "ipc-channel",
    document: "active",
    legitimateUrl: "http://localhost:1420/",
    webviewDestroyedInvalidates: true,
    storageAvailable: true,
    storageSchemaVersion: 1,
    storageError: null,
    dbPath: "C:\\temp\\lawa-experimental-ipc\\run-fake\\conversations.sqlite3",
    dbIsTemporary: true,
    // T0.I5: modo de almacenamiento y recuperación de arranque (contrato del
    // estado declarado desde T0.I5).
    storageMode: "temporary",
    startupRecovery: { state: "done", reconciledCount: 0, error: null },
    productionPersistenceDisabled: true,
    turnProfileId: FAKE_PROFILE_ID,
    testEngine: { port: 43100, scenario: "stream" },
    ...overrides,
  };
}

/** Doble del IPC de Tauri con el backend experimental en memoria: replica el
 *  comportamiento OBSERVABLE de la ruta (no sus garantías: esas viven en Rust). */
export class FakeExperimentalIpc implements ExperimentalIpc {
  readonly calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  private readonly channelCallbacks: Array<(message: unknown) => void> = [];
  /** Índice del último canal creado (las pruebas re-emiten por él para
   *  simular eventos duplicados/tardíos del turno). */
  lastChannelIndex = -1;
  private readonly options: FakeBackendOptions;
  readonly conversations = new Map<string, FakeConversation>();
  /** Exclusión de admisión del manager falso: un solo turno activo. */
  private activeTurn: FakeActiveTurn | null = null;
  /** Worker por `requestId` (estado del motor de pruebas simulado). */
  private readonly workers = new Map<string, FakeActiveTurn>();
  /** Pares rastreados por el gateway falso (`requestId:messageId`). */
  private readonly trackedPairs = new Set<string>();
  /** Peticiones finalizadas (ventana de clasificación de cancels tardíos). */
  private readonly finishedRequests = new Set<string>();
  private requestSeq = 0;
  /** Confirmaciones intentadas (guion `confirmRejectOnce`). */
  private confirmCalls = 0;
  /** Cantidad de próximas llamadas a `experimental_conversation_get` cuya
   *  respuesta RETIENE la prueba: la lectura toma su snapshot en el
   *  despacho (como una lectura SQL real) y sólo devuelve la respuesta al
   *  llamarse a `releaseHeldGets()`. Sirve para las pruebas
   *  deterministas de concurrencia (lecturas obsoletas, T0.I4). */
  holdNextGets = 0;
  private readonly heldGets: Array<() => void> = [];

  constructor(options: FakeBackendOptions = {}) {
    this.options = options;
  }

  /* ─── Primitivas IPC ─── */

  async invoke(command: string, args: Record<string, unknown>): Promise<unknown> {
    this.calls.push({ command, args });
    // El IPC real nunca resuelve de forma síncrona.
    await flush();
    return this.dispatch(command, args);
  }

  createChannel(onMessage: (message: unknown) => void): { toJSON(): string } {
    this.channelCallbacks.push(onMessage);
    const index = this.channelCallbacks.length - 1;
    this.lastChannelIndex = index;
    return { toJSON: () => `__CHANNEL__:${index}` };
  }

  /** Entrega un evento por el canal `index` (como haría Rust por el Channel). */
  emit(index: number, message: unknown): void {
    this.channelCallbacks[index]?.(message);
  }

  /* ─── Consultas de estado del doble (aserciones de las pruebas) ─── */

  callCount(command: string): number {
    return this.calls.filter((call) => call.command === command).length;
  }

  lastCall(command?: string): { command: string; args: Record<string, unknown> } {
    const pool = command === undefined ? this.calls : this.calls.filter((c) => c.command === command);
    const call = pool[pool.length - 1];
    expect(call, `se invocó algún comando${command === undefined ? "" : ` «${command}»`}`).toBeDefined();
    return call!;
  }

  /** Fila del almacén falso (verificación de lo persistido). */
  row(conversationId: string, messageId: string): MessageRecordDto {
    const conversation = this.conversations.get(conversationId);
    const message = conversation?.messages.find((m) => m.id === messageId);
    expect(message, `la fila ${messageId} existe`).toBeDefined();
    return message!;
  }

  get hasActiveTurn(): boolean {
    return this.activeTurn !== null;
  }

  /** Lecturas de conversación retenidas en este momento. */
  get heldGetCount(): number {
    return this.heldGets.length;
  }

  /** Libera las lecturas retenidas (en orden de despacho): la respuesta
   *  devuelta es el snapshot tomado EN SU DESPACHO, no el estado actual de
   *  la base (esa es justo la carrera que reproducen). */
  releaseHeldGets(): void {
    const pending = [...this.heldGets];
    this.heldGets.length = 0;
    for (const release of pending) release();
  }

  /** El `requestId` del turno en curso (`null` si no hay): lo usan las
   *  pruebas en modo `manualWorker` para emitir sus eventos. */
  get activeTurnRequestId(): string | null {
    return this.activeTurn?.requestId ?? null;
  }

  /** Cierra el turno en curso con el desenlace REAL: emite el terminal por
   *  su canal (como lo haría el worker al desmontarse, T0.I3.3-C) y libera
   *  la exclusión de admisión. Lo llama la prueba dentro de `act` en modo
   *  `manualWorker`; en modo automático el worker lo emite solo. */
  emitTerminalForActiveTurn(
    outcome: "completed" | "cancelled" | "failed",
    error?: { code: string; message: string },
  ): void {
    const turn = this.activeTurn;
    expect(turn, "hay un turno en curso que cerrar").not.toBeNull();
    this.emitTerminal(turn!, outcome, error);
  }

  /* ─── Despacho de comandos (contrato observable de la ruta) ─── */

  private dispatch(command: string, args: Record<string, unknown>): unknown {
    switch (command) {
      case "experimental_status":
        if (this.options.statusReject !== undefined && this.options.statusReject !== null) {
          throw { ...this.options.statusReject };
        }
        return fakeStatus(this.options.statusOverrides);
      case "experimental_conversation_create":
        if (this.options.createReject !== undefined && this.options.createReject !== null) {
          throw { ...this.options.createReject };
        }
        return this.handleConversationCreate(args);
      case "experimental_conversations_list":
        if (this.options.listReject !== undefined && this.options.listReject !== null) {
          throw { ...this.options.listReject };
        }
        return this.handleConversationsList();
      case "experimental_conversation_rename":
        if (this.options.renameReject !== undefined && this.options.renameReject !== null) {
          throw { ...this.options.renameReject };
        }
        return this.handleConversationRename(args);
      case "experimental_conversation_delete":
        if (this.options.deleteReject !== undefined && this.options.deleteReject !== null) {
          throw { ...this.options.deleteReject };
        }
        return this.handleConversationDelete(args);
      case "experimental_conversation_get":
        return this.handleConversationGet(args);
      case "experimental_turn_begin":
        return this.handleTurnBegin(args);
      case "experimental_turn_confirm":
        return this.handleTurnConfirm(args);
      case "experimental_turn_abandon":
        return this.handleTurnAbandon(args);
      case "experimental_turn_reconcile":
        return this.handleTurnReconcile(args);
      case "experimental_turn_cancel":
        return this.handleTurnCancel(args);
      default:
        // Un comando no guionizado es un fallo RUIDOSO: la integración no
        // puede inventar operaciones (p. ej. progreso desde el frontend, que
        // T0.I4 eliminó del contrato).
        throw {
          code: "unknownCommand",
          message: `comando no guionizado en el doble: ${command}`,
        };
    }
  }

  private handleConversationCreate(args: Record<string, unknown>): unknown {
    const input = args.input as {
      id: string;
      title: string;
      systemPrompt: string | null;
      profileId: string | null;
      modelId: string | null;
      createdAtMs: number;
      updatedAtMs: number;
    };
    if (this.conversations.has(input.id)) {
      throw {
        code: "conversationIdAlreadyExists",
        message: `la conversación ${input.id} ya existe`,
      };
    }
    const record = {
      id: input.id,
      title: input.title,
      systemPrompt: input.systemPrompt,
      profileId: input.profileId,
      modelId: input.modelId,
      createdAtMs: input.createdAtMs,
      updatedAtMs: input.updatedAtMs,
    };
    this.conversations.set(record.id, { record, messages: [] });
    return { ...record };
  }

  /** Listado de conversaciones almacenadas (T0.I5): resúmenes en el orden
   *  del store (`updated_at_ms` desc, `id` asc como desempate). */
  private handleConversationsList(): unknown {
    return [...this.conversations.values()]
      .map((conversation) => ({
        id: conversation.record.id,
        title: conversation.record.title,
        createdAtMs: conversation.record.createdAtMs,
        updatedAtMs: conversation.record.updatedAtMs,
        messageCount: conversation.messages.length,
      }))
      .sort((a, b) =>
        b.updatedAtMs !== a.updatedAtMs
          ? b.updatedAtMs - a.updatedAtMs
          : a.id.localeCompare(b.id),
      );
  }

  /** Renombrado persistente (T0.I5): muta el registro; una conversación
   *  inexistente se rechaza con `conversationNotFound` (el store real no
   *  aplana el NotFound). */
  private handleConversationRename(args: Record<string, unknown>): unknown {
    const conversationId = args.conversationId as string;
    const newTitle = args.newTitle as string;
    const conversation = this.conversations.get(conversationId);
    if (conversation === undefined) {
      throw {
        code: "conversationNotFound",
        message: `la conversación ${conversationId} no existe`,
      };
    }
    conversation.record.title = newTitle;
    // El renombrado no altera `updatedAtMs` (misma política que el store).
    return true;
  }

  /** Borrado persistente (T0.I5): idempotente a nivel de fila. */
  private handleConversationDelete(args: Record<string, unknown>): unknown {
    const conversationId = args.conversationId as string;
    return this.conversations.delete(conversationId);
  }

  /** Siembra una conversación persistida con sus mensajes (T0.I5): simula el
   *  contenido que una ejecución anterior dejó en la base (el arranque la
   *  encuentra al listar). Los `seq` se asignan en orden de inserción (el
   *  store real los asigna bajo transacción). */
  seedConversation(
    record: FakeConversation["record"],
    messages: MessageRecordDto[] = [],
  ): void {
    this.conversations.set(record.id, {
      record: { ...record },
      messages: messages.map((message, index) => ({
        ...message,
        seq: index + 1,
      })),
    });
  }

  private handleConversationGet(args: Record<string, unknown>): unknown {
    const conversationId = args.conversationId as string;
    // Snapshot EN EL DESPACHO: la lectura refleja la base en el momento en
    // que se procesa; una mutación posterior no reescribe una lectura ya en
    // vuelo (es lo que verifican las pruebas de concurrencia de T0.I4).
    const conversation = this.conversations.get(conversationId);
    const snapshot =
      conversation === undefined
        ? null
        : {
            ...conversation.record,
            messages: conversation.messages.map((message) => ({ ...message })),
          };
    if (this.holdNextGets > 0) {
      this.holdNextGets -= 1;
      // La respuesta se RETIENE hasta que la prueba la libere: el snapshot
      // ya está tomado, retener no cambia lo leído.
      return new Promise((resolve) => {
        this.heldGets.push(() => resolve(snapshot));
      });
    }
    return snapshot;
  }

  private appendMessage(
    conversation: FakeConversation,
    input: FakeMessageInput,
  ): MessageRecordDto {
    for (const existing of conversation.messages) {
      if (existing.id === input.id) {
        throw {
          code: "messageIdAlreadyExists",
          message: `el mensaje ${input.id} ya existe`,
        };
      }
    }
    if (input.role === "assistant") {
      // El store exige estado NO terminal al nacer un asistente.
      if (input.status === null || isTerminalStoredStatus(input.status)) {
        throw {
          code: "invalidInput",
          message: "el mensaje asistente debe nacer con estado NO terminal",
        };
      }
    } else if (input.status !== null) {
      throw { code: "invalidInput", message: "un mensaje de usuario no lleva estado" };
    }
    let seq = 0;
    for (const existing of conversation.messages) seq = Math.max(seq, existing.seq);
    const message: MessageRecordDto = {
      id: input.id,
      conversationId: conversation.record.id,
      seq: seq + 1,
      role: input.role,
      content: input.content,
      reasoningContent: input.reasoningContent,
      status: input.role === "assistant" ? input.status : null,
      requestId: input.requestId,
      profileId: input.profileId,
      modelId: input.modelId,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
      createdAtMs: input.createdAtMs,
    };
    conversation.messages.push(message);
    conversation.record.updatedAtMs = Math.max(
      conversation.record.updatedAtMs,
      input.createdAtMs,
    );
    return message;
  }

  private handleTurnBegin(args: Record<string, unknown>): unknown {
    const input = args.input as Record<string, unknown>;
    const onEvent = args.onEvent as { toJSON(): string };
    const match = /^__CHANNEL__:(\d+)$/.exec(onEvent.toJSON());
    expect(match, "el canal viaja en su forma serializable").not.toBeNull();
    const channelIndex = Number(match![1]);
    // Aislamiento (T0.I3.3-A): un `profileId` no vacío se rechaza de forma
    // explícita; el destino es SIEMPRE el motor de pruebas.
    const profileId = input.profileId;
    if (typeof profileId === "string" && profileId.trim() !== "") {
      throw {
        code: "invalidRequest",
        message: "la ruta experimental no resuelve perfiles de producción",
      };
    }
    // Exclusión de admisión del manager: una sola inferencia activa.
    if (this.activeTurn !== null) {
      throw {
        code: "inferenceActive",
        message: "ya hay una inferencia en curso en esta ruta",
      };
    }
    const conversationId = input.conversationId as string;
    const conversation = this.conversations.get(conversationId);
    if (conversation === undefined) {
      throw {
        code: "conversationNotFound",
        message: `la conversación ${conversationId} no existe`,
      };
    }
    const userMessage = input.userMessage as FakeMessageInput;
    const assistantMessage = input.assistantMessage as FakeMessageInput;
    this.appendMessage(conversation, { ...userMessage, role: "user", status: null });
    const assistant = this.appendMessage(conversation, {
      ...assistantMessage,
      role: "assistant",
    });
    this.requestSeq += 1;
    const requestId = `req-${this.requestSeq}`;
    const turn: FakeActiveTurn = {
      requestId,
      conversationId,
      assistantMessageId: assistant.id,
      channelIndex,
      index: 0,
      cancelRequested: false,
      outcome: null,
      terminalEmitted: false,
      content: "",
      reasoning: "",
      usage: null,
      finishReason: null,
    };
    this.activeTurn = turn;
    this.workers.set(requestId, turn);
    // El gateway rastrea el par ANTES de devolver el ack (contrato real).
    this.trackedPairs.add(`${requestId}:${assistant.id}`);
    // `started` se emite con el turno ya persistido (backend real).
    this.emit(channelIndex, started(requestId, FAKE_PROFILE_ID));
    // El worker corre de forma asíncrona (fragmentos con delays reales),
    // salvo en modo `manualWorker`: ahí la prueba emite los eventos a su
    // ritmo y cierra el turno con `emitTerminalForActiveTurn()`.
    if (!this.options.manualWorker) void this.runWorker(turn);
    return { requestId };
  }

  private handleTurnConfirm(args: Record<string, unknown>): unknown {
    const input = args.input as {
      conversationId: string;
      requestId: string;
      messageId: string;
      finish: {
        status: StoredMessageStatusDto;
        content: string;
        reasoningContent: string | null;
        requestId: string | null;
        profileId: string | null;
        modelId: string | null;
        finishReason: string | null;
        error: { code: string; message: string } | null;
        usage: { promptTokens: number; completionTokens: number; totalTokens: number } | null;
        timings: {
          promptMs: number | null;
          promptPerSecond: number | null;
          promptPerTokenMs: number | null;
          predictedMs: number | null;
          predictedPerSecond: number | null;
          predictedPerTokenMs: number | null;
        } | null;
      };
    };
    // Guion del desenlace de las confirmaciones en orden de llamada
    // (`null` = éxito); agotado el guion, los scripts antiguos
    // `confirmReject`/`confirmRejectOnce`.
    const script = this.options.confirmScript;
    let rejected: { code: string; message: string } | null = null;
    if (script !== undefined && this.confirmCalls < script.length) {
      const verdict = script[this.confirmCalls];
      this.confirmCalls += 1;
      rejected = verdict;
    } else if (
      this.options.confirmReject !== undefined &&
      this.options.confirmReject !== null
    ) {
      this.confirmCalls += 1;
      const firstOnly = this.options.confirmRejectOnce === true;
      if (!firstOnly || this.confirmCalls === 1) {
        rejected = this.options.confirmReject;
      }
    }
    if (rejected !== null) throw { ...rejected };
    const key = `${input.requestId}:${input.messageId}`;
    if (!this.trackedPairs.has(key)) {
      throw {
        code: "untrackedTurn",
        message: `el par (${input.requestId}, ${input.messageId}) no es el que el gateway registró`,
      };
    }
    const conversation = this.conversations.get(input.conversationId);
    const message = conversation?.messages.find((m) => m.id === input.messageId);
    if (conversation === undefined || message === undefined) {
      throw { code: "messageNotFound", message: `el mensaje ${input.messageId} no existe` };
    }
    // Estado del worker: el cierre solo es legítimo con el terminal REAL
    // emitido (evidencia positiva; H1/E1 del backend).
    const worker = this.workers.get(input.requestId);
    if (worker === undefined || !worker.terminalEmitted) {
      throw {
        code: "terminalWritePremature",
        message: `el worker de ${input.requestId} no ha emitido su terminal`,
      };
    }
    // Vínculo E2: el desenlace declarado no puede contradecir el real.
    if (worker.outcome !== input.finish.status) {
      throw {
        code: "terminalOutcomeMismatch",
        message: `el cierre declara «${input.finish.status}» y el worker emitió «${worker.outcome}»`,
      };
    }
    if (message.status !== null && isTerminalStoredStatus(message.status)) {
      // Reafirmación idéntica: no-op benigno del store real.
      this.trackedPairs.delete(key);
      return { ...message };
    }
    // Escritura terminal con COALESCE del store (lo `null` conserva lo
    // almacenado; el gateway sella con el id rastreado).
    message.status = input.finish.status;
    message.content = input.finish.content;
    message.reasoningContent = input.finish.reasoningContent;
    message.requestId = input.requestId;
    message.profileId = input.finish.profileId ?? message.profileId;
    message.modelId = input.finish.modelId ?? message.modelId;
    message.finishReason = input.finish.finishReason ?? message.finishReason;
    message.error = input.finish.error ?? message.error;
    message.usage = input.finish.usage ?? message.usage;
    message.timings = input.finish.timings ?? message.timings;
    this.trackedPairs.delete(key);
    return { ...message };
  }

  private handleTurnAbandon(args: Record<string, unknown>): unknown {
    const input = args.input as {
      conversationId: string;
      requestId: string;
      messageId: string;
    };
    if (this.options.abandonReject !== undefined && this.options.abandonReject !== null) {
      throw { ...this.options.abandonReject };
    }
    const key = `${input.requestId}:${input.messageId}`;
    if (!this.trackedPairs.has(key)) {
      throw {
        code: "untrackedTurn",
        message: `el par (${input.requestId}, ${input.messageId}) no está rastreado`,
      };
    }
    const conversation = this.conversations.get(input.conversationId);
    const message = conversation?.messages.find((m) => m.id === input.messageId);
    if (conversation === undefined || message === undefined) {
      throw { code: "messageNotFound", message: `el mensaje ${input.messageId} no existe` };
    }
    // Re-lectura honesta (cero escrituras): terminal → confirmada; no
    // terminal → liberada y recuperable.
    this.trackedPairs.delete(key);
    const confirmed = message.status !== null && isTerminalStoredStatus(message.status);
    return { record: { ...message }, confirmed };
  }

  private handleTurnReconcile(args: Record<string, unknown>): unknown {
    const input = args.input as {
      conversationId: string;
      messageId: string;
      interruptedRequestId: string | null;
      outcome: {
        status: StoredMessageStatusDto;
        finishReason: string | null;
        error: { code: string; message: string } | null;
      };
    };
    if (this.options.reconcileReject !== undefined && this.options.reconcileReject !== null) {
      throw { ...this.options.reconcileReject };
    }
    // Exclusión de reconciliación: incompatible con un worker activo.
    if (this.activeTurn !== null) {
      throw {
        code: "inferenceActive",
        message: "hay una inferencia activa: la reconciliación queda excluida",
      };
    }
    const conversation = this.conversations.get(input.conversationId);
    const message = conversation?.messages.find((m) => m.id === input.messageId);
    if (conversation === undefined || message === undefined) {
      throw { code: "messageNotFound", message: `el mensaje ${input.messageId} no existe` };
    }
    if (message.role !== "assistant") {
      throw { code: "invalidInput", message: "los mensajes de usuario no se reconcilian" };
    }
    if (message.status !== null && isTerminalStoredStatus(message.status)) {
      // Éxito idempotente sin escritura (el mensaje ya era terminal).
      return { record: { ...message }, written: false };
    }
    if (!isTerminalStoredStatus(input.outcome.status)) {
      throw { code: "invalidInput", message: "el desenlace de reconciliación debe ser terminal" };
    }
    // Cierre preservante: el consumidor solo aporta el desenlace; contenido,
    // razonamiento, atribución y métricas se conservan DEL REGISTRO.
    message.status = input.outcome.status;
    message.finishReason = input.outcome.finishReason ?? message.finishReason;
    message.error = input.outcome.error ?? message.error;
    return { record: { ...message }, written: true };
  }

  private handleTurnCancel(args: Record<string, unknown>): unknown {
    const requestId = args.requestId as string;
    const turn = this.activeTurn;
    if (turn !== null && turn.requestId === requestId && !turn.terminalEmitted) {
      turn.cancelRequested = true;
      return { requestId, outcome: "cancelled" };
    }
    if (this.finishedRequests.has(requestId)) {
      return { requestId, outcome: "alreadyCompleted" };
    }
    throw {
      code: "requestUnknown",
      message: `la petición ${requestId} no existe en la ventana de clasificación`,
    };
  }

  /* ─── Worker del motor de pruebas simulado ─── */

  /** El worker corre de forma asíncrona (fragmentos con delays reales, como
   *  el motor local): emite `meta` → deltas → `finish` → `metrics` →
   *  terminal. Entre fragmentos observa la cancelación SOLICITADA (la
   *  cancelación no se confirma: el terminal lo emite el worker al
   *  desmontarse, T0.I3.3-C). Al emitir el terminal registra el desenlace
   *  REAL (vínculo E2 que exige la confirmación) y libera la exclusión. */
  private async runWorker(turn: FakeActiveTurn): Promise<void> {
    const fragments = ["Hola", ", ", "mundo", " experimental", "."];
    await this.workerYield();
    if (turn.cancelRequested) {
      this.emitTerminal(turn, "cancelled");
      return;
    }
    turn.index += 1;
    this.emit(turn.channelIndex, meta(turn.requestId, turn.index));
    for (const fragment of fragments) {
      await this.workerYield();
      if (turn.cancelRequested) {
        this.emitTerminal(turn, "cancelled");
        return;
      }
      turn.content += fragment;
      turn.index += 1;
      if (turn.index === 2) {
        // El razonamiento viaja SIEMPRE aparte (contrato 3B.4.1).
        turn.reasoning += "razonando paso a paso ";
        this.emit(
          turn.channelIndex,
          deltaWithReasoning(turn.requestId, turn.index, fragment, "razonando paso a paso "),
        );
      } else {
        this.emit(turn.channelIndex, delta(turn.requestId, turn.index, fragment));
      }
      if (this.options.persistProgress) this.persistFakeProgress(turn);
    }
    if (this.options.engineError) {
      await this.workerYield();
      this.emitTerminal(turn, "failed", {
        code: "streamAborted",
        message: "el flujo de pruebas se abortó",
      });
      return;
    }
    turn.index += 1;
    this.emit(turn.channelIndex, finish(turn.requestId, turn.index, "stop"));
    turn.finishReason = "stop";
    turn.usage = { promptTokens: 12, completionTokens: 34, totalTokens: 46 };
    turn.index += 1;
    this.emit(
      turn.channelIndex,
      metrics(turn.requestId, turn.index, {
        usage: turn.usage,
        timings: {
          promptMs: 5,
          promptPerSecond: 200,
          promptPerTokenMs: 0.005,
          predictedMs: 40,
          predictedPerSecond: 850,
          predictedPerTokenMs: 0.0012,
        },
      }),
    );
    this.emitTerminal(turn, "completed");
  }

  /** Cesión del bucle del worker: `interFragmentTicks` flushes por punto de
   *  control (las pruebas de streaming las usan para hacer observable el
   *  estado intermedio sin carrera contra la finalización). */
  private async workerYield(): Promise<void> {
    const ticks = this.options.interFragmentTicks ?? 1;
    for (let i = 0; i < ticks; i += 1) await flush();
  }

  /** Terminal REAL del worker: se emite UNA sola vez (exactly-once por
   *  petición), libera la exclusión de admisión y entra en la ventana de
   *  clasificación de cancels tardíos. */
  private emitTerminal(
    turn: FakeActiveTurn,
    outcome: "completed" | "cancelled" | "failed",
    error?: { code: string; message: string },
  ): void {
    if (turn.terminalEmitted) return;
    turn.terminalEmitted = true;
    turn.outcome = outcome;
    this.finishedRequests.add(turn.requestId);
    if (this.activeTurn === turn) this.activeTurn = null;
    if (outcome === "completed") {
      this.emit(turn.channelIndex, completedEvent(turn.requestId));
    } else if (outcome === "cancelled") {
      this.emit(turn.channelIndex, cancelledEvent(turn.requestId));
    } else {
      this.emit(
        turn.channelIndex,
        failedEvent(
          turn.requestId,
          error?.code ?? "streamAborted",
          error?.message ?? "el flujo se abortó",
        ),
      );
    }
  }

  /** Efecto observable del `TurnProgressPersister` del backend durante el
   *  streaming: el progreso lo escribe EXCLUSIVAMENTE el backend bajo
   *  autoridad (el frontend no escribe progreso: T0.I4 lo eliminó). Nunca
   *  sobrescribe un estado terminal (progreso tardío impedido). */
  private persistFakeProgress(turn: FakeActiveTurn): void {
    const conversation = this.conversations.get(turn.conversationId);
    const message = conversation?.messages.find(
      (candidate) => candidate.id === turn.assistantMessageId,
    );
    if (message === undefined) return;
    if (message.status !== null && isTerminalStoredStatus(message.status)) return;
    message.content = turn.content;
    if (turn.reasoning !== "") message.reasoningContent = turn.reasoning;
    message.requestId = turn.requestId;
  }
}

/* ─────────────── Ayudantes de las pruebas ─────────────── */

/** Reloj determinista: epoch base + contador (enteros seguros). */
export function makeClock(): { now: () => number } {
  let seq = 0;
  return { now: () => 1_700_000_000_000 + (seq += 1) };
}

/** Fábrica de ids determinista (el usuario nunca los aporta: los genera la
 *  integración). */
export function makeIdFactory(): () => string {
  let seq = 0;
  return () => `id-${(seq += 1)}`;
}

/** Crea un runtime de integración sobre el doble IPC con reloj e ids
 *  deterministas. */
export function makeRuntime(
  options: FakeBackendOptions = {},
): { runtime: ExperimentalWorkspaceRuntime; backend: FakeExperimentalIpc } {
  const backend = new FakeExperimentalIpc(options);
  const runtime = new ExperimentalWorkspaceRuntime({
    ipc: backend,
    now: makeClock().now,
    idFactory: makeIdFactory(),
  });
  return { runtime, backend };
}

/** Lee el mensaje asistente de una conversación desde la memoria viva del
 *  controlador (o `null`). */
export function memoryAssistant(
  runtime: ExperimentalWorkspaceRuntime,
  conversationId: string,
): { content: string; phase: string } | null {
  const conversation = runtime.controller
    .getSnapshot()
    .conversations.find((c) => c.id === conversationId);
  if (conversation === undefined) return null;
  for (let i = conversation.messages.length - 1; i >= 0; i -= 1) {
    const message = conversation.messages[i];
    if (message.role === "assistant") {
      return { content: message.content, phase: message.phase };
    }
  }
  return null;
}

/** Espera la primera lectura de estado declarado (el perfil queda fijado). */
export async function waitForRoute(
  runtime: ExperimentalWorkspaceRuntime,
): Promise<void> {
  await until(() => runtime.getSnapshot().route !== null, "lectura de estado");
}

/** Espera a que el arranque haya despachado Y asentado la carga del listado
 *  almacenado (T0.I5): el listado se despacha después de la lectura de estado
 *  y la carga hidrata cada conversación antes de asentar. */
export async function waitForStoredLoad(
  runtime: ExperimentalWorkspaceRuntime,
  backend: FakeExperimentalIpc,
): Promise<void> {
  await until(
    () => backend.callCount("experimental_conversations_list") >= 1,
    "listado despachado",
  );
  await until(
    () => !runtime.getSnapshot().conversationsLoading,
    "listado asentado",
  );
}

/** Recrea el runtime sobre un backend YA existente: simula un reinicio de la
 *  aplicación sobre la MISMA base (el backend —la fuente de verdad— sobrevive;
 *  el runtime es nuevo). Las pruebas de persistencia entre ejecuciones lo
 *  usan en la frontera IPC (la demostración entre procesos PROPIOS vive en la
 *  suite Rust de `src-tauri/src/experimental/tests.rs`). */
export function restartOn(backend: FakeExperimentalIpc): ExperimentalWorkspaceRuntime {
  return new ExperimentalWorkspaceRuntime({
    ipc: backend,
    now: makeClock().now,
    idFactory: makeIdFactory(),
  });
}
