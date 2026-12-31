/**
 * Kit compartido de pruebas del runtime del AI Workspace con la ruta
 * protegida oficial (T0.I6). No es una suite: lo consumen
 * `src/lib/__tests__/protectedWorkspace.test.ts`.
 *
 * Proporciona el DOBLE del IPC protegido —el ÚNICO sustituto del backend
 * real— que replica el comportamiento OBSERVABLE de la ruta protegida
 * (comandos `protected_*`, perfil gestionado EXIGIDO en la admisión del turno,
 * par de mensajes, exclusión, rastreo del par, vínculo terminal↔desenlace
 * real, abandono con re-lectura, reconciliación preservante, persister de
 * progreso del backend durante el streaming).
 *
 * DIFERENCIAS con el doble experimental (lo que hace específico a este kit):
 * - Los comandos son `protected_*` (no `experimental_*`).
 * - El estado declarado es `ProtectedStatusDto`: `active`, ventana de
 *   producción, almacenamiento `production`, SIN `turnProfileId` (la ruta
 *   protegida NO estampa perfil propio: lo alimenta el supervisor).
 * - `protected_turn_begin` EXIGE un `profileId` gestionado no vacío (el destino
 *   lo resuelve Rust contra el supervisor verificado): el doble lo rechaza si
 *   falta y lo acepta si está (la verificación real del triángulo
 *   perfil↔store↔vinculación viva vive en Rust, no aquí).
 * - La credencial de sesión (`sessionId`) y los campos de harness
 *   (`engineId`/`generation`) NUNCA llegan al doble: el adaptador los elimina
 *   antes de IPC (las pruebas lo verifican).
 *
 * Las GARANTÍAS de dominio (autoridad, admisión, destino verificado, terminal,
 * persistencia incremental real, reconciliación preservante) viven en Rust y
 * se demuestran con SQLite real y el motor HTTP/SSE de pruebas en
 * `src-tauri/src/protected/tests.rs`. Aquí se fija el CONTRATO DE LA
 * INTEGRACIÓN del frontend con la ruta protegida.
 */

import { expect } from "vitest";

import type { ProtectedIpc, ProtectedStatusDto } from "../protectedIpc";
import type { AttachmentDto } from "../attachments";
import type { SummaryDto } from "../inference";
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
import type { ContextReportDto } from "../inference";
import { ProtectedWorkspaceRuntime } from "../protectedWorkspace";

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

/* ─────────────── Formas del doble ─────────────── */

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
  /** Los de todas las ramas. */
  messages: MessageRecordDto[];
  /** A cuál sigue cada mensaje; ausente = al anterior de la lista. */
  parents?: Map<string, string | null>;
  /** El último de la rama que se ve; ausente = el último de la lista. */
  visible?: string;
  /** Los resúmenes de lo que ya no cabe (T10, fase 2). */
  summaries?: SummaryDto[];
  /** Los archivos de cada pregunta (T13). */
  attachments?: Map<string, AttachmentDto[]>;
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
  follows?: { after: string | null };
}

/** Turno admitido por el gateway falso (exclusión + rastreo del par). */
export interface FakeActiveTurn {
  requestId: string;
  conversationId: string;
  assistantMessageId: string;
  channelIndex: number;
  index: number;
  cancelRequested: boolean;
  /** Manda razonamiento. */
  thinks: boolean;
  outcome: "completed" | "cancelled" | "failed" | null;
  terminalEmitted: boolean;
  content: string;
  reasoning: string;
  usage: { promptTokens: number; completionTokens: number; totalTokens: number } | null;
  finishReason: string | null;
}

export interface FakeProtectedBackendOptions {
  confirmReject?: { code: string; message: string } | null;
  confirmRejectOnce?: boolean;
  confirmScript?: Array<{ code: string; message: string } | null>;
  abandonReject?: { code: string; message: string } | null;
  reconcileReject?: { code: string; message: string } | null;
  statusReject?: { code: string; message: string } | null;
  createReject?: { code: string; message: string } | null;
  listReject?: { code: string; message: string } | null;
  renameReject?: { code: string; message: string } | null;
  deleteReject?: { code: string; message: string } | null;
  engineError?: boolean;
  persistProgress?: boolean;
  interFragmentTicks?: number;
  manualWorker?: boolean;
  statusOverrides?: Partial<ProtectedStatusDto>;
  /** El modelo piensa aunque se le pida que no. */
  thinksAnyway?: boolean;
  /** Qué dice Rust que ha enviado de la conversación (T8, fase 1a). */
  context?: (sent: { id?: string; role: string; content: string }[]) => ContextReportDto;
}

/** Perfil gestionado de prueba (el que el supervisor verificaría contra su
 *  vinculación viva en producción). */
export const FAKE_MANAGED_PROFILE_ID = "basalt-managed";

export function fakeProtectedStatus(
  overrides?: Partial<ProtectedStatusDto>,
): ProtectedStatusDto {
  return {
    route: "protected-workspace",
    active: true,
    windowLabel: "main",
    eventDelivery: "ipc-channel",
    document: "active",
    webviewDestroyedInvalidates: true,
    // T0.I6-B: la recarga SÍ invalida la autoridad (declarado por Rust:
    // hook global de carga de página de Tauri sobre la ventana de
    // producción; sin re-adquisición tras la invalidación).
    reloadInvalidatesAuthority: true,
    storageAvailable: true,
    storageSchemaVersion: 1,
    storageError: null,
    dbPath: "C:\\Users\\fake\\AppData\\Roaming\\lawa\\conversations.sqlite3",
    storageMode: "production",
    startupRecovery: { state: "done", reconciledCount: 0, error: null },
    ...overrides,
  };
}

/* ─────────────── Doble del IPC protegido ─────────────── */

/** Doble del IPC de Tauri con el backend protegido en memoria: replica el
 *  comportamiento OBSERVABLE de la ruta (no sus garantías: esas viven en Rust,
 *  incluidas la verificación del triángulo perfil↔store↔vinculación viva y la
 *  autoridad de sesión). */
export class FakeProtectedIpc implements ProtectedIpc {
  readonly calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  private readonly channelCallbacks: Array<(message: unknown) => void> = [];
  /** Índice del último canal creado (las pruebas re-emiten por él para
   *  simular eventos duplicados/tardíos del turno). */
  lastChannelIndex = -1;
  private readonly options: FakeProtectedBackendOptions;
  readonly conversations = new Map<string, FakeConversation>();
  /** Qué archivo es cada identificador, como en Rust: lo dice quien los lee. */
  attachmentOf: (id: string) => AttachmentDto | undefined = () => undefined;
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

  constructor(options: FakeProtectedBackendOptions = {}) {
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
    const pool =
      command === undefined
        ? this.calls
        : this.calls.filter((c) => c.command === command);
    const call = pool[pool.length - 1];
    expect(
      call,
      `se invocó algún comando${command === undefined ? "" : ` «${command}»`}`,
    ).toBeDefined();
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

  /** El `requestId` del turno en curso (`null` si no hay): lo usan las
   *  pruebas en modo `manualWorker` para emitir sus eventos. */
  get activeTurnRequestId(): string | null {
    return this.activeTurn?.requestId ?? null;
  }

  /** Cierra el turno en curso con el desenlace REAL: emite el terminal por
   *  su canal (como lo haría el worker al desmontarse) y libera la exclusión
   *  de admisión. */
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
      case "protected_status":
        if (this.options.statusReject !== undefined && this.options.statusReject !== null) {
          throw { ...this.options.statusReject };
        }
        return fakeProtectedStatus(this.options.statusOverrides);
      case "protected_conversation_create":
        if (this.options.createReject !== undefined && this.options.createReject !== null) {
          throw { ...this.options.createReject };
        }
        return this.handleConversationCreate(args);
      case "protected_conversations_list":
        if (this.options.listReject !== undefined && this.options.listReject !== null) {
          throw { ...this.options.listReject };
        }
        return this.handleConversationsList();
      case "protected_conversation_rename":
        if (this.options.renameReject !== undefined && this.options.renameReject !== null) {
          throw { ...this.options.renameReject };
        }
        return this.handleConversationRename(args);
      case "protected_conversation_instructions":
        return this.handleConversationInstructions(args);
      case "protected_conversation_show_version":
        return this.handleShowVersion(args);
      case "protected_conversation_delete":
        if (this.options.deleteReject !== undefined && this.options.deleteReject !== null) {
          throw { ...this.options.deleteReject };
        }
        return this.handleConversationDelete(args);
      case "protected_conversation_get":
        return this.handleConversationGet(args);
      case "protected_turn_begin":
        return this.handleTurnBegin(args);
      case "protected_turn_confirm":
        return this.handleTurnConfirm(args);
      case "protected_turn_abandon":
        return this.handleTurnAbandon(args);
      case "protected_turn_reconcile":
        return this.handleTurnReconcile(args);
      case "protected_turn_cancel":
        return this.handleTurnCancel(args);
      default:
        // Un comando no guionizado es un fallo RUIDOSO: la integración no
        // puede inventar operaciones (p. ej. progreso desde el frontend: no
        // existe ningún comando de progreso en ninguna ruta).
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

  /** Listado de conversaciones almacenadas: resúmenes en el orden del store
   *  (`updated_at_ms` desc, `id` asc como desempate). */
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

  /** Renombrado persistente: muta el registro; una conversación inexistente
   *  se rechaza con `conversationNotFound`. */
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
    return true;
  }

  /** Instrucciones: vacías = las quita, como en Rust. */
  private handleConversationInstructions(args: Record<string, unknown>): unknown {
    const text = (args.instructions as string | null)?.trim() ?? "";
    this.conversation(args.conversationId as string).systemPrompt = text === "" ? null : text;
    return true;
  }

  /** Una conversación del almacén falso (sin sus mensajes). */
  conversation(conversationId: string): FakeConversation["record"] {
    const conversation = this.conversations.get(conversationId);
    if (conversation === undefined) {
      throw {
        code: "conversationNotFound",
        message: `la conversación ${conversationId} no existe`,
      };
    }
    return conversation.record;
  }

  /** Borrado persistente: idempotente a nivel de fila. */
  private handleConversationDelete(args: Record<string, unknown>): unknown {
    const conversationId = args.conversationId as string;
    return this.conversations.delete(conversationId);
  }

  /** Siembra una conversación persistida con sus mensajes: simula el contenido
   *  que una ejecución anterior dejó en la base. Los `seq` se asignan en
   *  orden de inserción. */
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
    const conversation = this.conversations.get(conversationId);
    return conversation === undefined ? null : this.branch(conversation);
  }

  private parentOf(conversation: FakeConversation, id: string): string | null {
    const known = conversation.parents?.get(id);
    if (known !== undefined) return known;
    const at = conversation.messages.findIndex((message) => message.id === id);
    return conversation.messages[at - 1]?.id ?? null;
  }

  /** La rama que se ve y las versiones de sus preguntas, como en Rust. */
  private branch(conversation: FakeConversation): Record<string, unknown> {
    const { messages } = conversation;
    const seen = new Set<string>();
    let next: string | null = conversation.visible ?? messages[messages.length - 1]?.id ?? null;
    while (next !== null) {
      seen.add(next);
      next = this.parentOf(conversation, next);
    }
    const questions = messages.filter((message) => message.role === "user");
    const versions = Object.fromEntries(
      questions
        .filter((message) => seen.has(message.id))
        .map((message) => {
          const parent = this.parentOf(conversation, message.id);
          const all = questions.filter(({ id }) => this.parentOf(conversation, id) === parent);
          return [message.id, all.map(({ id }) => id)] as const;
        })
        .filter(([, all]) => all.length > 1),
    );
    const hiddenMessages = messages.length - seen.size;
    const attached = [...(conversation.attachments ?? [])].filter(([id]) => seen.has(id));
    return {
      ...(attached.length === 0 ? {} : { attachments: Object.fromEntries(attached) }),
      ...(conversation.summaries === undefined ? {} : { summaries: conversation.summaries }),
      ...conversation.record,
      messages: messages.filter(({ id }) => seen.has(id)).map((message) => ({ ...message })),
      ...(Object.keys(versions).length === 0 ? {} : { versions }),
      ...(hiddenMessages === 0 ? {} : { hiddenMessages }),
    };
  }

  private handleShowVersion(args: Record<string, unknown>): unknown {
    const conversation = this.conversations.get(args.conversationId as string)!;
    const below = new Set<string>();
    for (const { id } of conversation.messages) {
      const parent = this.parentOf(conversation, id);
      if (id === args.messageId || (parent !== null && below.has(parent))) {
        below.add(id);
        conversation.visible = id;
      }
    }
    if (below.size === 0) throw { code: "messageNotFound", message: "no existe" };
    return this.branch(conversation);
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
    const last = conversation.visible ?? conversation.messages[conversation.messages.length - 1]?.id;
    const after = input.follows === undefined ? (last ?? null) : input.follows.after;
    if (after !== null && !conversation.messages.some(({ id }) => id === after)) {
      throw { code: "messageNotFound", message: `el mensaje ${after} no existe` };
    }
    conversation.parents ??= new Map();
    conversation.parents.set(message.id, after);
    conversation.visible = message.id;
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
    // La credencial de sesión y los campos de harness NUNCA llegan: el
    // adaptador los elimina antes de IPC (las pruebas lo verifican).
    expect(input.sessionId, "la sesión no viaja por IPC").toBeUndefined();
    expect(input.engineId, "engineId no viaja por IPC").toBeUndefined();
    expect(input.generation, "generation no viaja por IPC").toBeUndefined();
    // La ruta protegida EXIGE el perfil gestionado que debe atender el turno:
    // sin perfil no hay destino que resolver (rechazo tipado del backend).
    const profileId = input.profileId;
    if (typeof profileId !== "string" || profileId.trim() === "") {
      throw {
        code: "invalidProfile",
        message:
          "La ruta protegida exige el perfil gestionado que debe atender el turno.",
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
    expect(userMessage, "qué archivos son lo dice Rust").not.toHaveProperty("attachments");
    const attached = ((input.attachments as string[] | undefined) ?? []).map((id) => {
      const file = this.attachmentOf(id);
      if (file === undefined) throw { code: "attachmentGone", message: "ya no está" };
      return file;
    });
    if (attached.length > 0) {
      conversation.attachments ??= new Map();
      conversation.attachments.set(userMessage.id, attached);
    }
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
      thinks: input.thinking !== "off" || this.options.thinksAnyway === true,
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
    // `started` se emite con el turno ya persistido (backend real): el perfil
    // es el gestionado que el backend verificó contra el supervisor.
    this.emit(channelIndex, started(requestId, profileId));
    if (!this.options.manualWorker) void this.runWorker(turn);
    const context = this.options.context?.(
      input.messages as { id?: string; role: string; content: string }[],
    );
    return { requestId, ...(context === undefined ? {} : { context }) };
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
      this.trackedPairs.delete(key);
      return { ...message };
    }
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
      return { record: { ...message }, written: false };
    }
    if (!isTerminalStoredStatus(input.outcome.status)) {
      throw { code: "invalidInput", message: "el desenlace de reconciliación debe ser terminal" };
    }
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
   *  desmontarse). Al emitir el terminal registra el desenlace REAL (vínculo
   *  E2 que exige la confirmación) y libera la exclusión. */
  private async runWorker(turn: FakeActiveTurn): Promise<void> {
    const fragments = ["Hola", ", ", "mundo", " protegido", "."];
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
      if (turn.index === 2 && turn.thinks) {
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
   *  control. */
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
   *  autoridad (el frontend no escribe progreso). Nunca sobrescribe un estado
   *  terminal (progreso tardío impedido). */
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

/** Crea un runtime de integración protegido sobre el doble IPC con reloj e
 *  ids deterministas. */
export function makeProtectedRuntime(
  options: FakeProtectedBackendOptions = {},
): { runtime: ProtectedWorkspaceRuntime; backend: FakeProtectedIpc } {
  const backend = new FakeProtectedIpc(options);
  const runtime = new ProtectedWorkspaceRuntime({
    ipc: backend,
    now: makeClock().now,
    idFactory: makeIdFactory(),
  });
  return { runtime, backend };
}

/** Lee el mensaje asistente de una conversación desde la memoria viva del
 *  controlador (o `null`). */
export function memoryAssistant(
  runtime: ProtectedWorkspaceRuntime,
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

/** Espera la primera lectura de estado declarado. */
export async function waitForRoute(
  runtime: ProtectedWorkspaceRuntime,
): Promise<void> {
  await until(() => runtime.getSnapshot().route !== null, "lectura de estado");
}

/** Espera a que el arranque haya despachado Y asentado la carga del listado
 *  almacenado. */
export async function waitForStoredLoad(
  runtime: ProtectedWorkspaceRuntime,
  backend: FakeProtectedIpc,
): Promise<void> {
  await until(
    () => backend.callCount("protected_conversations_list") >= 1,
    "listado despachado",
  );
  await until(() => !runtime.getSnapshot().conversationsLoading, "listado asentado");
}

/** Recrea el runtime sobre un backend YA existente: simula un reinicio de la
 *  aplicación sobre la MISMA base (el backend —la fuente de verdad— sobrevive;
 *  el runtime es nuevo). */
export function restartOn(backend: FakeProtectedIpc): ProtectedWorkspaceRuntime {
  return new ProtectedWorkspaceRuntime({
    ipc: backend,
    now: makeClock().now,
    idFactory: makeIdFactory(),
  });
}
