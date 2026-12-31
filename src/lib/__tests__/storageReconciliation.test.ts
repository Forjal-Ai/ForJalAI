/**
 * Reconciliación asíncrona del histórico interrumpido (Fase 2.1E.3B.6.4-C, T4).
 *
 * Suite DETERMINISTA. El almacén falso es un doble del backend real: emula las
 * reglas de `finish_message` de `src-tauri/src/storage/store.rs` —terminal ya
 * cerrada con el MISMO estado y el MISMO error es un no-op benigno; una
 * terminal DISTINTA es `terminalConflict` y el estado anterior queda intacto;
 * `content` se sobrescribe SIEMPRE y el resto de campos se COALESCEN (`null`
 * conserva lo almacenado); un asistente sin estado o que no es asistente es
 * `invalidInput`. Ese doble existe para que lo que se afirme aquí sea lo que el
 * almacén real afirma, no lo que a nosotros nos conviene.
 *
 * Garantías que fija esta suite:
 * - Nada se escribe sin RELEER el registro y pasar la ADMISIÓN obligatoria.
 * - Un turno interrumpido se cierra como `failed` con el error LOCAL de
 *   recuperación; jamás como `completed`, y sin inventar `usage`, `timings` ni
 *   tiempos.
 * - El parcial de contenido y de razonamiento se conserva íntegro.
 * - Un mensaje ya terminal NO se reescribe; un cierre ajeno NO se pisa.
 * - Ningún cierre se declara confirmado sin una lectura que lo respalde.
 * - Single-flight: dos reconciliaciones de la misma conversación son una sola
 *   pasada de escrituras.
 * - El borrado, el turno vivo y la liberación detienen las escrituras; lo ya
 *   escrito queda declarado con su verificación.
 * - Tras el cierre confirmado la conversación vuelve al hidratador (readopción
 *   por la vía de siempre) y los ids reservados en T3 no producen falsos
 *   conflictos.
 */

import { describe, expect, it } from "vitest";
import type {
  ConversationRecordDto,
  ConversationStoragePort,
  ConversationSummaryDto,
  ConversationWithMessagesDto,
  MessageFinishInputDto,
  MessageProgressInputDto,
  MessageRecordDto,
  NewConversationInputDto,
  NewMessageInputDto,
  StoredMessageRoleDto,
  StoredMessageStatusDto,
  StorageCommandErrorDto,
  StorageStatusDto,
} from "../storage";
import { TERMINAL_STORED_STATUSES } from "../storage";
import {
  ConversationController,
  ConversationControllerError,
  type AssistantMessageDto,
  type ChatMessageDto,
  type ConversationDto,
  type ConversationSnapshot,
  type TurnPhase,
} from "../inferenceController";
import { ConversationHydrator } from "../storageHydration";
import {
  ConversationReconciler,
  RECOVERED_ERROR_CODE,
  RECOVERED_ERROR_MESSAGE,
  RECOVERED_FINISH_REASON,
  RECOVERED_FINISH_STATUS,
  type ReconciliationControllerTarget,
  type ReconciliationProgressSnapshot,
} from "../storageReconciliation";
import { FakeTransport, completed, deferred, flush, type Deferred } from "./inferenceTestKit";

/* ─────────────── Almacén que emula `finish_message` ─────────────── */

function storageError(code: string, message = `fallo ${code}`): StorageCommandErrorDto {
  return { code, message };
}

function copyRow(row: MessageRecordDto): MessageRecordDto {
  return {
    ...row,
    error: row.error === null ? null : { ...row.error },
    usage: row.usage === null ? null : { ...row.usage },
    timings: row.timings === null ? null : { ...row.timings },
  };
}

function copyRecord(record: ConversationWithMessagesDto): ConversationWithMessagesDto {
  return { ...record, messages: record.messages.map(copyRow) };
}

/** Comparación del error almacenado vs. el afirmado (lo que compara el backend). */
function sameStoredError(
  stored: MessageRecordDto["error"],
  attempted: MessageFinishInputDto["error"],
): boolean {
  if (stored === null && attempted === null) return true;
  if (stored === null || attempted === null) return false;
  return stored.code === attempted.code && stored.message === attempted.message;
}

/**
 * Almacén con estado que replica las reglas de cierre del backend. Las lecturas
 * devuelven COPIAS: un módulo que pretendiera modificar el almacén por su
 * referencia quedaría pillado por las pruebas.
 */
class RecoveryStore implements ConversationStoragePort {
  readonly records = new Map<string, ConversationWithMessagesDto>();
  readonly finishCalls: Array<{ messageId: string; input: MessageFinishInputDto }> = [];
  readonly getCalls: string[] = [];
  readonly writes: string[] = [];

  private readonly finishHolds = new Map<string, Deferred<void>>();
  private readonly appendHolds = new Map<string, Deferred<void>>();
  private readonly finishFailures = new Map<string, StorageCommandErrorDto>();
  /** Escritura que el almacén APLICA y luego rechaza al devolver: modela la
   *  respuesta perdida (el cierre está en SQLite, el `ACK` no llegó). */
  private readonly rejectAfterApply = new Set<string>();
  private readonly getQueue = new Map<string, Array<() => Promise<ConversationWithMessagesDto | null>>>();

  put(record: ConversationWithMessagesDto): void {
    this.records.set(record.id, copyRecord(record));
  }

  /** Fila tal como está en el almacén (copia). */
  rowOf(messageId: string): MessageRecordDto | null {
    for (const record of this.records.values()) {
      const found = record.messages.find((message) => message.id === messageId);
      if (found !== undefined) return copyRow(found);
    }
    return null;
  }

  recordOf(conversationId: string): ConversationWithMessagesDto | null {
    const found = this.records.get(conversationId);
    return found === undefined ? null : copyRecord(found);
  }

  /** Simula a OTRO escritor (otra instancia) modificando una fila. */
  mutateRow(messageId: string, patch: Partial<MessageRecordDto>): void {
    for (const record of this.records.values()) {
      const found = record.messages.find((message) => message.id === messageId);
      if (found !== undefined) Object.assign(found, patch);
    }
  }

  /** Escritura retenida: la prueba decide cuándo el almacén la ejecuta. */
  holdFinish(messageId: string): Deferred<void> {
    const held = deferred<void>();
    this.finishHolds.set(messageId, held);
    return held;
  }

  /** Primer `finishMessage` de ese mensaje rechazado con este error. */
  failNextFinish(messageId: string, error: StorageCommandErrorDto): void {
    this.finishFailures.set(messageId, error);
  }

  /** Primer `finishMessage` de ese mensaje: el almacén APLICA el cierre y
   *  después falla al responder (respuesta perdida, no fallo de escritura). */
  rejectFinishAfterApplying(messageId: string, error: StorageCommandErrorDto): void {
    this.rejectAfterApply.add(messageId);
    this.finishFailures.set(messageId, error);
  }

  /** Primer `appendMessage` de esa conversación retenido. */
  holdAppend(conversationId: string): Deferred<void> {
    const held = deferred<void>();
    this.appendHolds.set(conversationId, held);
    return held;
  }

  /** Respuesta guionizada para la PRÓXIMA lectura de la conversación. */
  queueGet(
    conversationId: string,
    thunk: () => Promise<ConversationWithMessagesDto | null>,
  ): void {
    const queue = this.getQueue.get(conversationId) ?? [];
    queue.push(thunk);
    this.getQueue.set(conversationId, queue);
  }

  /* ── Puerto de lectura ── */

  status(): Promise<StorageStatusDto> {
    return Promise.resolve({ available: true, schemaVersion: 1, error: null });
  }

  listConversations(): Promise<ConversationSummaryDto[]> {
    return Promise.resolve(
      [...this.records.values()].map((record) => ({
        id: record.id,
        title: record.title,
        createdAtMs: record.createdAtMs,
        updatedAtMs: record.updatedAtMs,
        messageCount: record.messages.length,
      })),
    );
  }

  getConversation(conversationId: string): Promise<ConversationWithMessagesDto | null> {
    this.getCalls.push(conversationId);
    const queue = this.getQueue.get(conversationId);
    if (queue !== undefined && queue.length > 0) return queue.shift()!();
    return Promise.resolve(this.recordOf(conversationId));
  }

  /* ── Puerto de escritura ── */

  createConversation(input: NewConversationInputDto): Promise<ConversationRecordDto> {
    this.writes.push(`createConversation:${input.id}`);
    if (this.records.has(input.id)) {
      return Promise.reject(storageError("conversationIdAlreadyExists"));
    }
    this.records.set(input.id, {
      id: input.id,
      title: input.title,
      systemPrompt: input.systemPrompt,
      profileId: input.profileId,
      modelId: input.modelId,
      createdAtMs: input.createdAtMs,
      updatedAtMs: input.updatedAtMs,
      messages: [],
    });
    return Promise.resolve({
      id: input.id,
      title: input.title,
      systemPrompt: input.systemPrompt,
      profileId: input.profileId,
      modelId: input.modelId,
      createdAtMs: input.createdAtMs,
      updatedAtMs: input.updatedAtMs,
    });
  }

  renameConversation(conversationId: string, newTitle: string): Promise<boolean> {
    this.writes.push(`renameConversation:${conversationId}`);
    const record = this.records.get(conversationId);
    if (record === undefined) return Promise.resolve(false);
    record.title = newTitle;
    return Promise.resolve(true);
  }

  deleteConversation(conversationId: string): Promise<boolean> {
    this.writes.push(`deleteConversation:${conversationId}`);
    return Promise.resolve(this.records.delete(conversationId));
  }

  appendMessage(conversationId: string, input: NewMessageInputDto): Promise<MessageRecordDto> {
    this.writes.push(`appendMessage:${input.id}`);
    const record = this.records.get(conversationId);
    if (record === undefined) return Promise.reject(storageError("conversationNotFound"));
    const hold = this.appendHolds.get(conversationId);
    if (hold !== undefined) {
      this.appendHolds.delete(conversationId);
      return hold.promise.then(() => {
        const row = copyRow(rowOfInput(conversationId, record.messages.length + 1, input));
        record.messages.push(row);
        return copyRow(row);
      });
    }
    const row = copyRow(rowOfInput(conversationId, record.messages.length + 1, input));
    record.messages.push(row);
    return Promise.resolve(copyRow(row));
  }

  saveProgress(messageId: string, input: MessageProgressInputDto): Promise<MessageRecordDto> {
    this.writes.push(`saveProgress:${messageId}`);
    const found = this.locate(messageId);
    if (found === null) return Promise.reject(storageError("messageNotFound"));
    if (found.message.role !== "assistant") {
      return Promise.reject(storageError("invalidInput", "solo el asistente progresa"));
    }
    if (found.message.status !== null && TERMINAL_STORED_STATUSES.includes(found.message.status)) {
      return Promise.reject(storageError("terminalConflict", "mensaje ya cerrado"));
    }
    Object.assign(found.message, {
      content: input.content ?? found.message.content,
      reasoningContent: input.reasoningContent ?? found.message.reasoningContent,
      status: input.status ?? found.message.status,
    });
    return Promise.resolve(copyRow(found.message));
  }

  /** Réplica de `finish_message` (store.rs): árbitro de la idempotencia. */
  async finishMessage(messageId: string, input: MessageFinishInputDto): Promise<MessageRecordDto> {
    this.finishCalls.push({ messageId, input: { ...input } });
    this.writes.push(`finishMessage:${messageId}:${input.status}`);
    const hold = this.finishHolds.get(messageId);
    if (hold !== undefined) {
      this.finishHolds.delete(messageId);
      await hold.promise;
    }
    const failure = this.finishFailures.get(messageId);
    const appliedThenRejected = this.rejectAfterApply.has(messageId);
    if (failure !== undefined && !appliedThenRejected) {
      this.finishFailures.delete(messageId);
      throw failure;
    }
    const found = this.locate(messageId);
    if (found === null) throw storageError("messageNotFound", `el mensaje ${messageId} no existe`);
    const message = found.message;
    if (message.role !== "assistant") {
      throw storageError("invalidInput", "solo los mensajes del asistente pueden finalizar");
    }
    if (message.status === null) {
      throw storageError("invalidInput", "un mensaje del asistente no puede carecer de estado");
    }
    if (TERMINAL_STORED_STATUSES.includes(message.status)) {
      if (message.status === input.status && sameStoredError(message.error, input.error)) {
        // Reafirmación benigna: no-op, estado intacto.
        return copyRow(message);
      }
      throw storageError(
        "terminalConflict",
        `estado actual ${message.status}, afirmado ${input.status}`,
      );
    }
    // `content` se sobrescribe siempre; el resto se COALESCEN.
    message.content = input.content;
    message.reasoningContent = input.reasoningContent ?? message.reasoningContent;
    message.status = input.status;
    message.requestId = input.requestId ?? message.requestId;
    message.profileId = input.profileId ?? message.profileId;
    message.modelId = input.modelId ?? message.modelId;
    message.finishReason = input.finishReason ?? message.finishReason;
    message.error = input.error ?? message.error;
    message.usage = input.usage ?? message.usage;
    message.timings = input.timings ?? message.timings;
    if (appliedThenRejected) {
      // El cierre está en la base; lo que falló fue la respuesta.
      this.rejectAfterApply.delete(messageId);
      this.finishFailures.delete(messageId);
      throw failure ?? storageError("storageUnavailable", "respuesta perdida tras aplicar el cierre");
    }
    return copyRow(message);
  }

  private locate(messageId: string): { record: ConversationWithMessagesDto; message: MessageRecordDto } | null {
    for (const record of this.records.values()) {
      const message = record.messages.find((candidate) => candidate.id === messageId);
      if (message !== undefined) return { record, message };
    }
    return null;
  }
}

function rowOfInput(
  conversationId: string,
  seq: number,
  input: NewMessageInputDto,
): MessageRecordDto {
  return {
    id: input.id,
    conversationId,
    seq,
    role: input.role,
    content: input.content,
    reasoningContent: input.reasoningContent,
    status: input.status ?? null,
    requestId: input.requestId ?? null,
    profileId: input.profileId ?? null,
    modelId: input.modelId ?? null,
    finishReason: null,
    error: null,
    usage: null,
    timings: null,
    createdAtMs: input.createdAtMs,
  };
}

/* ─────────────── Fijaciones de filas ─────────────── */

function row(
  id: string,
  conversationId: string,
  seq: number,
  role: StoredMessageRoleDto,
  status: StoredMessageStatusDto | null,
  overrides: Partial<MessageRecordDto> = {},
): MessageRecordDto {
  return {
    id,
    conversationId,
    seq,
    role,
    content: role === "user" ? `pregunta ${seq}` : `parcial ${seq}`,
    reasoningContent: null,
    status,
    requestId: role === "assistant" ? `req-${id}` : null,
    profileId: role === "assistant" ? "profile-a" : null,
    modelId: null,
    finishReason: role === "assistant" ? "stop" : null,
    error: null,
    usage: null,
    timings: null,
    createdAtMs: 1_000 + seq,
    ...overrides,
  };
}

function stored(
  id: string,
  messages: readonly MessageRecordDto[],
  overrides: Partial<ConversationWithMessagesDto> = {},
): ConversationWithMessagesDto {
  return {
    id,
    title: `Título persistido ${id}`,
    systemPrompt: "sistema persistido",
    profileId: "profile-a",
    modelId: null,
    createdAtMs: 1_000,
    updatedAtMs: 3_000,
    messages: [...messages],
    ...overrides,
  };
}

/** Conversación con un turno interrumpido típico: usuario + asistente no terminal. */
function interruptedRecord(
  id = "conv-a",
  assistantOverrides: Partial<MessageRecordDto> = {},
  assistantStatus: StoredMessageStatusDto | null = "streaming",
): ConversationWithMessagesDto {
  return stored(id, [
    row("u-1", id, 1, "user", null),
    row("m-1", id, 2, "assistant", assistantStatus, {
      content: "Esto es el parcial que se conserva",
      reasoningContent: "razonamiento parcial",
      finishReason: null,
      ...assistantOverrides,
    }),
  ]);
}

/* ─────────────── Montaje ─────────────── */

function ids(sequence: readonly string[]): () => string {
  let index = 0;
  return () => {
    const next = sequence[index];
    index += 1;
    return next ?? `local-${index}`;
  };
}

interface Fixture {
  controller: ConversationController;
  hydrator: ConversationHydrator;
  storage: RecoveryStore;
  transport: FakeTransport;
  reconciler: ConversationReconciler;
  hydrationStatus: (conversationId: string) => string | undefined;
}

function createFixture(
  records: readonly ConversationWithMessagesDto[],
  idSequence: readonly string[] = [],
): Fixture {
  const storage = new RecoveryStore();
  for (const record of records) storage.put(record);
  const transport = new FakeTransport();
  let hydrator: ConversationHydrator | null = null;
  const controller = new ConversationController({
    transport,
    profileId: "profile-a",
    storage,
    idFactory: ids(idSequence),
    historyGate: (conversationId) => hydrator?.sendVerdict(conversationId) ?? null,
  });
  hydrator = new ConversationHydrator({ controller, storage });
  const hydrated = hydrator;
  const reconciler = new ConversationReconciler({
    port: storage,
    controller,
    reload: (conversationId) => hydrated.reloadConversation(conversationId),
    hydrationPending: (conversationId) => hydrated.needsRehydration(conversationId),
  });
  return {
    controller,
    hydrator: hydrated,
    storage,
    transport,
    reconciler,
    hydrationStatus: (conversationId) =>
      hydrated.getSnapshot().conversations.get(conversationId)?.status,
  };
}

/**
 * Doble del controlador para probar las guardas del reconciliador con
 * transiciones que el controlador real IMPIDE (borrado o cambio de vida de un id
 * mientras la reconciliación está en vuelo). Son las guardas las que se prueban.
 */
class FakeTarget implements ReconciliationControllerTarget {
  conversations: ConversationDto[] = [];
  epoch = 5;
  deletePending = false;
  activeTurn = false;
  beginError: string | null = null;
  /** ids emitidos por "esta instancia" (C.1, B): los declara cada prueba. */
  issuedIds = new Set<string>();
  /** ids reservados desde el almacén por una conversación (C.1, B). */
  idOwners = new Map<string, string>();
  readonly events: string[] = [];

  private readonly listeners = new Set<() => void>();

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  notify(): void {
    for (const listener of [...this.listeners]) listener();
  }

  getSnapshot(): ConversationSnapshot {
    return {
      conversations: this.conversations,
      activeConversationId: null,
      activeRequestId: null,
      supervisorGeneration: null,
      droppedEvents: 0,
      persistence: { enabled: true, lastFailure: null },
    };
  }

  hasConversation(conversationId: string): boolean {
    return this.conversations.some((conversation) => conversation.id === conversationId);
  }

  conversationEpoch(): number {
    return this.epoch;
  }

  setActiveConversation(): void {}

  registerHydratedIds(): boolean {
    return true;
  }

  conversationOwnsIdentity(): boolean {
    return false;
  }

  isConversationDeletePending(): boolean {
    return this.deletePending;
  }

  /** Se registra: el reconciliador NO debe escribir en la memoria directamente,
   *  solo pedir la relectura al hidratador. */
  adoptHydratedConversation(): "adopted" {
    this.events.push("adopt");
    return "adopted";
  }

  hasActiveTurnFor(): boolean {
    return this.activeTurn;
  }

  /** Identidad reservada por otra conversación de "esta instancia" (vista que
   *  usa el reconciliador, C.1, B). Se declara por prueba. */
  identityOwnerOf(id: string): string | null {
    return this.idOwners.get(id) ?? null;
  }

  /** Id emitido por "esta instancia": sus restos no son histórico (C.1, B). */
  isIdentityLocallyIssued(id: string): boolean {
    return this.issuedIds.has(id);
  }

  beginTurn(conversationId: string): void {
    if (this.beginError !== null) throw new Error(this.beginError);
    this.events.push(`begin:${conversationId}`);
  }

  endTurn(conversationId: string): void {
    this.events.push(`end:${conversationId}`);
  }
}

function reconcilerWith(target: ReconciliationControllerTarget, storage: RecoveryStore): ConversationReconciler {
  return new ConversationReconciler({ port: storage, controller: target });
}

/** Lectura del almacén tal como está PERO sin una fila: lo que devolvería una
 *  relectura después de que otro escritor la borrara. */
function recordWithout(
  storage: RecoveryStore,
  conversationId: string,
  messageId: string,
): ConversationWithMessagesDto {
  const record = storage.recordOf(conversationId);
  if (record === null) throw new Error(`el almacén no tiene ${conversationId}`);
  return { ...record, messages: record.messages.filter((message) => message.id !== messageId) };
}

function liveConversation(
  id: string,
  persisted: boolean,
  messages: ChatMessageDto[] = [],
): ConversationDto {
  return {
    id,
    title: "local",
    system: null,
    messages,
    createdAtMs: 1_000,
    updatedAtMs: 2_000,
    persisted,
  };
}

/** Asistente en la memoria viva (el reconciliador no la escribe: solo la lee). */
function liveAssistant(id: string, phase: TurnPhase): AssistantMessageDto {
  return {
    id,
    role: "assistant",
    content: "parcial",
    reasoningContent: null,
    createdAtMs: 1_000,
    requestId: null,
    profileId: "profile-a",
    phase,
    meta: null,
    finishReason: null,
    usage: null,
    timings: null,
    error: null,
    clientStartedAtMs: 1_000,
    clientEndedAtMs: null,
    cancelUncertain: false,
    eventsDropped: false,
    deltaCount: 0,
  };
}

/** Código del error del controlador que lanza `action`; `null` si no lanza. */
function controllerErrorCode(action: () => unknown): string | null {
  try {
    action();
    return null;
  } catch (reason) {
    if (reason instanceof ConversationControllerError) return reason.code;
    throw reason;
  }
}

/* ─────────────── Relectura y admisión antes de escribir ─────────────── */

describe("verificación previa a la escritura", () => {
  it("un registro sin candidatos se declara limpio con cero escrituras", async () => {
    const record = stored("conv-a", [
      row("u-1", "conv-a", 1, "user", null),
      row("m-1", "conv-a", 2, "assistant", "completed"),
    ]);
    const fx = createFixture([record]);

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("clean");
    expect(result.candidates).toBe(0);
    expect(result.confirmed).toBe(0);
    // La relectura es obligatoria; la escritura, no.
    expect(fx.storage.getCalls).toEqual(["conv-a"]);
    expect(fx.storage.writes).toEqual([]);
    // Y el registro del almacén sigue intacto.
    expect(fx.storage.rowOf("m-1")?.status).toBe("completed");
  });

  it("siempre relee el almacén antes de afirmar un cierre, aunque la conversación ya se hubiera leído", async () => {
    const fx = createFixture([interruptedRecord()]);
    // T3: la conversación se recupera y queda RETENIDA por los candidatos.
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.hydrationStatus("conv-a")).toBe("needsReconciliation");

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.confirmed).toBe(1);
    // Cuatro lecturas y su porqué: hidratación de T3, registro inicial del
    // reconciliador, releída de verificación y relectura del hidratador.
    expect(fx.storage.getCalls).toEqual(["conv-a", "conv-a", "conv-a", "conv-a"]);
    expect(fx.storage.finishCalls.map((call) => call.messageId)).toEqual(["m-1"]);
  });

  it("un asistente sin estado declarado no es admisible: se rechaza sin escribir", async () => {
    const fx = createFixture([interruptedRecord("conv-a", {}, null)]);

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("rejected");
    expect(result.error?.code).toBe("recordRejected");
    expect(result.error?.message).toContain("assistantStatusMissing");
    // `finish_message` rechazaría esa fila (`invalidInput`): ni siquiera se intenta.
    expect(fx.storage.finishCalls).toEqual([]);
    expect(fx.storage.writes).toEqual([]);
  });

  it("una fila que pertenece a otra conversación se rechaza y no se toca", async () => {
    const record = stored("conv-a", [
      row("u-1", "conv-a", 1, "user", null),
      row("m-1", "conv-ajena", 2, "assistant", "streaming"),
    ]);
    const fx = createFixture([record]);

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("rejected");
    expect(result.error?.code).toBe("recordRejected");
    expect(result.error?.message).toContain("messageFromOtherConversation");
    expect(fx.storage.writes).toEqual([]);
    expect(fx.storage.rowOf("m-1")?.status).toBe("streaming");
  });

  it("el registro ausente en el almacén se declara: no se crea nada", async () => {
    const fx = createFixture([]);

    const result = await fx.reconciler.reconcile("conv-inexistente");

    expect(result.outcome).toBe("conversationDeleted");
    expect(fx.storage.writes).toEqual([]);
    expect(fx.storage.records.size).toBe(0);
  });

  it("un fallo de lectura se declara con el código original y no escribe", async () => {
    const fx = createFixture([interruptedRecord()]);
    fx.storage.queueGet("conv-a", () => Promise.reject(storageError("storageUnavailable", "fuera de servicio")));

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("declaredFailure");
    expect(result.error).toMatchObject({ code: "storageUnavailable", message: "fuera de servicio" });
    expect(fx.storage.writes).toEqual([]);
  });

  it("una conversación local no persistida no reconcilia la fila homónima del almacén", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    target.conversations = [liveConversation("conv-a", false)];

    const result = await reconcilerWith(target, storage).reconcile("conv-a");

    expect(result.outcome).toBe("notReconcilable");
    // El motivo primario es el ciclo de vida, no la identidad: la conversación
    // ESTÁ en la historia viva de esta instancia, así que su estado lo conoce la
    // memoria y la reconciliación del histórico no existe para ella (C.1, A).
    expect(result.error?.code).toBe("liveConversation");
    expect(storage.getCalls).toEqual([]);
    expect(storage.writes).toEqual([]);
  });

  it("una conversación de la historia viva NO se reconcilia aunque sí esté en el almacén", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    // Persistida (`persisted: true`): el id SÍ existe en el almacén y podría
    // parecer reconciliable. Pero su historia está leída en la memoria:
    // cerrar sus filas por código de error sería escribir histórico sobre
    // presente (C.1, A).
    target.conversations = [liveConversation("conv-a", true, [liveAssistant("m-1", "completed")])];

    const result = await reconcilerWith(target, storage).reconcile("conv-a");

    expect(result.outcome).toBe("notReconcilable");
    expect(result.error?.code).toBe("liveConversation");
    // Ni se lee el almacén, ni se reserva la conversación, ni se escribe.
    expect(storage.getCalls).toEqual([]);
    expect(storage.finishCalls).toEqual([]);
    expect(storage.writes).toEqual([]);
    expect(target.events).toEqual([]);
    // La fila del almacén sigue exactamente como estaba.
    expect(storage.rowOf("m-1")?.status).toBe("streaming");
  });

  it("el id emitido por esta instancia no reconcilia la fila homónima ni siquiera fuera de la memoria", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    // El id lo emitió esta instancia y su conversación ya no está en la memoria
    // (borrada, o con la escritura terminal aún pendiente): la fila homónima es
    // la sobra de lo propio, no histórico ajeno (C.1, A/B).
    target.issuedIds.add("conv-a");

    const result = await reconcilerWith(target, storage).reconcile("conv-a");

    expect(result.outcome).toBe("notReconcilable");
    expect(result.error?.code).toBe("identityConflict");
    expect(storage.getCalls).toEqual([]);
    expect(storage.writes).toEqual([]);
  });

  it("un borrado pendiente detiene todo antes de leer el registro", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    target.deletePending = true;

    const result = await reconcilerWith(target, storage).reconcile("conv-a");

    expect(result.outcome).toBe("conversationGone");
    expect(result.error?.code).toBe("deletePending");
    // Ni siquiera se lee: la conversación está muerta para el ciclo de vida.
    expect(storage.getCalls).toEqual([]);
    expect(storage.writes).toEqual([]);
    expect(target.events).toEqual([]);
  });

  it("un turno vivo en la conversación impide reconciliarla", async () => {
    const fx = createFixture([]);
    const local = fx.controller.createConversation();
    const sending = fx.controller.sendMessage({ conversationId: local.id, text: "hola" });

    const result = await fx.reconciler.reconcile(local.id);

    expect(result.outcome).toBe("turnActive");
    expect(result.error?.code).toBe("turnActive");
    // El reconciliador no escribe: lo único que hay en el almacén es lo que
    // escribió el turno vivo, que es dueño de su propio estado.
    expect(fx.storage.finishCalls).toEqual([]);
    expect(fx.storage.writes.filter((write) => write.startsWith("finishMessage"))).toEqual([]);
    // El turno aún no ha llamado al motor: primero aterriza el gate de
    // persistencia y solo después existe la petición que hay que resolver.
    await flush();
    fx.transport.resolveSend("req-vivo");
    await sending;
  });
});

/* ─────────────── Cierre declarado del turno interrumpido ─────────────── */

describe("cierre declarado del turno interrumpido", () => {
  it("afirma failed con el error LOCAL de recuperación y conserva el parcial íntegro", async () => {
    const fx = createFixture([interruptedRecord()]);
    const userBefore = fx.storage.rowOf("u-1");

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result).toMatchObject({
      conversationId: "conv-a",
      outcome: "reconciled",
      candidates: 1,
      confirmed: 1,
      declared: 0,
    });
    expect(result.results).toMatchObject([
      { messageId: "m-1", outcome: "confirmed", storedStatus: "failed", storedErrorCode: RECOVERED_ERROR_CODE },
    ]);

    const row = fx.storage.rowOf("m-1");
    // El motor no cerró este turno: el único estado honesto es `failed`.
    expect(row?.status).toBe(RECOVERED_FINISH_STATUS);
    expect(row?.status).not.toBe("completed");
    expect(row?.finishReason).toBe(RECOVERED_FINISH_REASON);
    expect(row?.error?.code).toBe(RECOVERED_ERROR_CODE);
    expect(row?.error?.message).toBe(RECOVERED_ERROR_MESSAGE);
    // Nada inventado: métricas y tiempos siguen ausentes (no 0, no una estimación).
    expect(row?.usage).toBeNull();
    expect(row?.timings).toBeNull();
    // El parcial y los datos originales, íntegros.
    expect(row?.content).toBe("Esto es el parcial que se conserva");
    expect(row?.reasoningContent).toBe("razonamiento parcial");
    expect(row?.seq).toBe(2);
    expect(row?.createdAtMs).toBe(1_002);
    // El usuario no se toca jamás.
    expect(fx.storage.rowOf("u-1")).toEqual(userBefore);
  });

  it("el código de recuperación no puede confundirse con un error del motor", () => {
    // Errores reales del contrato de inferencia/almacén ya declarados: ninguno
    // es el de recuperación, así que la UI distingue uno de otro sin dudar.
    const engineCodes = ["process_disconnected", "preflight_missing_binary", "engine_error", "cancelled"];
    expect(engineCodes).not.toContain(RECOVERED_ERROR_CODE);
    // Y el texto declara el cierre local, jamás un evento del motor.
    expect(RECOVERED_ERROR_MESSAGE).toContain("no se reanudó");
  });

  for (const status of ["submitting", "streaming", "cancelling"] as const) {
    it(`un asistente persistido en "${status}" se cierra igual: jamás como completed`, async () => {
      const fx = createFixture([interruptedRecord("conv-a", {}, status)]);

      const result = await fx.reconciler.reconcile("conv-a");

      expect(result.outcome).toBe("reconciled");
      const row = fx.storage.rowOf("m-1");
      expect(row?.status).toBe("failed");
      expect(row?.finishReason).toBe("interrupted");
      expect(row?.error?.code).toBe(RECOVERED_ERROR_CODE);
    });
  }

  it("el cierre lleva íntegros los datos de la fila: no depende del COALESCE del almacén", async () => {
    const record = interruptedRecord("conv-a", { profileId: "profile-b", modelId: "modelo-x", requestId: null });
    const fx = createFixture([record]);

    await fx.reconciler.reconcile("conv-a");

    expect(fx.storage.finishCalls).toHaveLength(1);
    // Todo lo que se conserva viaja en la propia escritura: si el almacén
    // cambiara sus reglas de COALESCE, el resultado sería el mismo.
    expect(fx.storage.finishCalls[0]?.input).toEqual({
      status: RECOVERED_FINISH_STATUS,
      content: "Esto es el parcial que se conserva",
      reasoningContent: "razonamiento parcial",
      requestId: null,
      profileId: "profile-b",
      modelId: "modelo-x",
      finishReason: RECOVERED_FINISH_REASON,
      error: { code: RECOVERED_ERROR_CODE, message: RECOVERED_ERROR_MESSAGE },
      usage: null,
      timings: null,
    });
    expect(fx.storage.rowOf("m-1")).toMatchObject({
      profileId: "profile-b",
      modelId: "modelo-x",
      requestId: null,
    });
  });

  it("no reescribe un cierre existente y cierra todos los candidatos, en su orden", async () => {
    const id = "conv-a";
    const fx = createFixture([
      stored(id, [
        row("u-1", id, 1, "user", null),
        row("m-1", id, 2, "assistant", "completed", { content: "respuesta buena", finishReason: "stop" }),
        row("u-2", id, 3, "user", null),
        row("m-2", id, 4, "assistant", "cancelling", { content: "cancelado a medias", reasoningContent: null }),
        row("u-3", id, 5, "user", null),
        row("m-3", id, 6, "assistant", "submitting", { content: "apenas empezado", reasoningContent: null }),
      ]),
    ]);
    const closedBefore = fx.storage.rowOf("m-1");

    const result = await fx.reconciler.reconcile(id);

    expect(result.candidates).toBe(2);
    expect(result.confirmed).toBe(2);
    expect(fx.storage.finishCalls.map((call) => call.messageId)).toEqual(["m-2", "m-3"]);
    // La terminal ajena no se toca: ni estado, ni error, ni contenido.
    expect(fx.storage.rowOf("m-1")).toEqual(closedBefore);
    expect(fx.storage.rowOf("m-2")).toMatchObject({ status: "failed", content: "cancelado a medias" });
    expect(fx.storage.rowOf("m-3")).toMatchObject({ status: "failed", content: "apenas empezado" });
  });
});

/* ─────────────── Idempotencia y otro escritor ─────────────── */

describe("idempotencia y otro escritor", () => {
  it("reconciliar una conversación ya leída en la memoria no vuelve a escribir", async () => {
    const fx = createFixture([interruptedRecord()]);

    const first = await fx.reconciler.reconcile("conv-a");
    const second = await fx.reconciler.reconcile("conv-a");

    expect(first.outcome).toBe("reconciled");
    // La primera pasada cerró el almacén Y releyó: la conversación ya es
    // historia viva de esta instancia. La segunda NO la reconcilia: su estado
    // lo conoce la memoria (C.1, A). Lo importante —y lo que se comprueba— es
    // que no hubo una segunda escritura.
    expect(second.outcome).toBe("notReconcilable");
    expect(second.error?.code).toBe("liveConversation");
    // Una única escritura en el total de las dos pasadas.
    expect(fx.storage.finishCalls).toHaveLength(1);
    expect(fx.storage.writes).toEqual([`finishMessage:m-1:${RECOVERED_FINISH_STATUS}`]);
    expect(fx.storage.rowOf("m-1")?.error?.code).toBe(RECOVERED_ERROR_CODE);
  });

  it("una segunda pasada sobre histórico aún no leído se declara limpia con cero escrituras", async () => {
    // Sin hidratador que readopte: el id sigue fuera de la historia viva, así
    // que la segunda pasada SÍ examina el registro y comprueba que ya no hay
    // candidatos (idempotencia de la reconciliación sobre el almacén).
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    const reconciler = reconcilerWith(target, storage);

    const first = await reconciler.reconcile("conv-a");
    const second = await reconciler.reconcile("conv-a");

    expect(first.outcome).toBe("reconciled");
    expect(second.outcome).toBe("clean");
    expect(second.candidates).toBe(0);
    expect(second.memoryState).toBe("absent");
    expect(storage.finishCalls).toHaveLength(1);
    expect(storage.writes).toEqual([`finishMessage:m-1:${RECOVERED_FINISH_STATUS}`]);
    expect(storage.rowOf("m-1")?.error?.code).toBe(RECOVERED_ERROR_CODE);
  });

  it("dos pedidos concurrentes de la misma conversación son una sola pasada", async () => {
    const fx = createFixture([interruptedRecord()]);
    const held = fx.storage.holdFinish("m-1");

    const first = fx.reconciler.reconcile("conv-a");
    const second = fx.reconciler.reconcile("conv-a");
    expect(second).toBe(first);
    expect(fx.reconciler.isReconciling("conv-a")).toBe(true);
    held.resolve();

    const [a, b] = await Promise.all([first, second]);
    expect(a).toBe(b);
    expect(a.outcome).toBe("reconciled");
    expect(fx.storage.finishCalls).toHaveLength(1);
    expect(fx.reconciler.isReconciling("conv-a")).toBe(false);
  });

  it("un cierre ajeno escrito a mitad de vuelo no se pisa: se declara terminalConflict", async () => {
    const fx = createFixture([interruptedRecord()]);
    const held = fx.storage.holdFinish("m-1");
    const running = fx.reconciler.reconcile("conv-a");
    await flush();

    // OTRO escritor (otra instancia: la limitación pre-T0) cierra el mensaje.
    fx.storage.mutateRow("m-1", { status: "cancelled", finishReason: null, error: null });
    held.resolve();

    const result = await running;

    expect(result.outcome).toBe("declaredFailure");
    expect(result.confirmed).toBe(0);
    expect(result.declared).toBe(1);
    expect(result.results[0]).toMatchObject({
      messageId: "m-1",
      outcome: "notConfirmed",
      storedStatus: "cancelled",
    });
    expect(result.results[0]?.error?.code).toBe("terminalConflict");
    expect(result.error?.code).toBe("terminalConflict");
    // La terminal ajena queda intacta: no se reescribe ni se reafirma propia.
    expect(fx.storage.rowOf("m-1")).toMatchObject({ status: "cancelled", error: null });
    expect(fx.storage.finishCalls).toHaveLength(1);
  });

  it("si el cierre quedó aplicado pero la respuesta se perdió, se confirma por lectura sin reescribir", async () => {
    const fx = createFixture([interruptedRecord()]);
    // El almacén ESCRIBE y el ACK se pierde: reescribir sería duplicar.
    fx.storage.rejectFinishAfterApplying("m-1", storageError("storageUnavailable", "respuesta perdida"));

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.confirmed).toBe(1);
    expect(result.results[0]?.outcome).toBe("confirmedIdentical");
    // Resultado ambiguo: primero se CONSULTA el estado almacenado.
    expect(fx.storage.getCalls.length).toBeGreaterThan(1);
    expect(fx.storage.finishCalls).toHaveLength(1);
  });

  it("un rechazo del almacén se declara con su código y no se reintenta a ciegas", async () => {
    const fx = createFixture([interruptedRecord()]);
    fx.storage.failNextFinish("m-1", storageError("invalidInput", "estado no reconocido en la base local"));

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("declaredFailure");
    expect(result.declared).toBe(1);
    expect(result.results[0]).toMatchObject({
      messageId: "m-1",
      outcome: "writeRejected",
      storedStatus: "streaming",
    });
    expect(result.results[0]?.error?.code).toBe("invalidInput");
    expect(fx.storage.finishCalls).toHaveLength(1);
    // El fallo se declara; la conversación sigue ahí, con su parcial intacto.
    expect(fx.storage.rowOf("m-1")?.status).toBe("streaming");
    expect(fx.storage.rowOf("m-1")?.content).toBe("Esto es el parcial que se conserva");
    expect(fx.storage.writes.filter((write) => write.startsWith("deleteConversation"))).toEqual([]);
  });

  it("si la relectura de verificación falla, el cierre no se afirma: se declara verificationFailed", async () => {
    const fx = createFixture([interruptedRecord()]);
    // Guion: la lectura inicial manda el registro; la releída de verificación falla.
    fx.storage.queueGet("conv-a", () => Promise.resolve(fx.storage.recordOf("conv-a")));
    fx.storage.queueGet("conv-a", () => Promise.reject(storageError("storageUnavailable", "bloqueo del almacén")));

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("verificationFailed");
    // El código ORIGINAL del almacén viaja íntegro; lo que califica el desenlace
    // es el campo `verificationError` y el desenlace `verificationFailed`.
    expect(result.verificationError?.code).toBe("storageUnavailable");
    expect(result.error?.code).toBe("storageUnavailable");
    // Los datos del almacén sí quedaron cerrados; lo que no hay es prueba nueva.
    expect(fx.storage.rowOf("m-1")?.status).toBe("failed");
    expect(fx.storage.finishCalls).toHaveLength(1);
    // Y el hidratador, que sí puede releer, deja la memoria coherente.
    expect(fx.hydrationStatus("conv-a")).toBe("ready");
  });
});

/* ─────────────── Ciclo de vida y liberación ─────────────── */

describe("ciclo de vida y liberación", () => {
  function twoCandidates(id: string): ConversationWithMessagesDto {
    return stored(id, [
      row("u-1", id, 1, "user", null),
      row("m-1", id, 2, "assistant", "streaming", { finishReason: null }),
      row("u-2", id, 3, "user", null),
      row("m-2", id, 4, "assistant", "submitting", { finishReason: null }),
    ]);
  }

  it("un borrado pendiente a mitad de vuelo detiene los candidatos restantes y conserva lo escrito", async () => {
    const id = "conv-a";
    const storage = new RecoveryStore();
    storage.put(twoCandidates(id));
    const target = new FakeTarget();
    const held = storage.holdFinish("m-1");
    const running = reconcilerWith(target, storage).reconcile(id);
    await flush();

    target.deletePending = true;
    held.resolve();

    const result = await running;

    expect(result.outcome).toBe("conversationGone");
    expect(result.error?.code).toBe("deletePending");
    expect(result.memoryState).toBe("absent");
    // Lo ya escrito antes de la guarda queda declarado CON su verificación...
    expect(result.results[0]).toMatchObject({ messageId: "m-1", outcome: "confirmed", storedStatus: "failed" });
    expect(storage.rowOf("m-1")?.status).toBe("failed");
    // ...y lo que no se empezó no se toca jamás.
    expect(result.results[1]).toMatchObject({ messageId: "m-2", outcome: "skippedLifecycle" });
    expect(result.results[1]?.error?.code).toBe("deletePending");
    expect(storage.rowOf("m-2")?.status).toBe("submitting");
    expect(storage.finishCalls.map((call) => call.messageId)).toEqual(["m-1"]);
    // La exclusividad local se libera siempre.
    expect(target.events).toEqual(["begin:conv-a", "end:conv-a"]);
  });

  it("si la vida local del id cambia antes de escribir, no se escribe nada", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    // La propia lectura descubre que el id cambió de vida (adoptada/borrada).
    storage.queueGet("conv-a", () => {
      target.epoch = 6;
      return Promise.resolve(storage.recordOf("conv-a"));
    });

    const result = await reconcilerWith(target, storage).reconcile("conv-a");

    expect(result.outcome).toBe("stale");
    expect(result.error?.code).toBe("staleEpoch");
    expect(result.candidates).toBe(1);
    expect(storage.writes).toEqual([]);
    expect(storage.rowOf("m-1")?.status).toBe("streaming");
    expect(target.events).toEqual(["begin:conv-a", "end:conv-a"]);
  });

  it("tras liberar el reconciliador no se inicia ninguna escritura ni lectura nueva", async () => {
    const fx = createFixture([twoCandidates("conv-a")]);
    const held = fx.storage.holdFinish("m-1");
    const seen: string[] = [];
    const unsubscribe = fx.reconciler.subscribe(() => seen.push("notify"));
    const running = fx.reconciler.reconcile("conv-a");
    await flush();

    fx.reconciler.dispose();
    held.resolve();

    const result = await running;

    expect(result.outcome).toBe("disposed");
    expect(result.memoryState).toBe("unknown");
    // La escritura ya en vuelo no se cancela: se declaró tal cual.
    expect(result.results[0]).toMatchObject({ messageId: "m-1", outcome: "confirmed", storedStatus: "failed" });
    expect(result.results[1]).toMatchObject({ messageId: "m-2", outcome: "skippedLifecycle" });
    expect(result.results[1]?.error?.code).toBe("disposed");
    // Ni releída de verificación, ni relectura del hidratador, ni nueva escritura.
    expect(fx.storage.finishCalls).toHaveLength(1);
    expect(fx.storage.getCalls).toEqual(["conv-a"]);
    expect(fx.reconciler.getProgress("conv-a")).toBeNull();

    // Y tras la liberación no se acepta nada, sin tocar el almacén.
    const after = await fx.reconciler.reconcile("conv-a");
    expect(after.outcome).toBe("disposed");
    expect(fx.storage.getCalls).toEqual(["conv-a"]);
    // Nada se publica a los suscriptores tras `dispose()`.
    expect(seen.length).toBeGreaterThan(0);
    const before = seen.length;
    fx.storage.mutateRow("m-2", { content: "otro escritor" });
    expect(seen.length).toBe(before);
    unsubscribe();
  });
});

/* ─────────────── Progreso observable (para T5) ─────────────── */

describe("progreso observable", () => {
  it("declara los candidatos, luego los confirmados, y desaparece al terminar", async () => {
    const id = "conv-a";
    const fx = createFixture([
      stored(id, [
        row("u-1", id, 1, "user", null),
        row("m-1", id, 2, "assistant", "streaming", { finishReason: null }),
        row("u-2", id, 3, "user", null),
        row("m-2", id, 4, "assistant", "submitting", { finishReason: null }),
      ]),
    ]);
    expect(fx.reconciler.getProgress(id)).toBeNull();

    const snapshots: Array<ReconciliationProgressSnapshot | null> = [];
    const unsubscribe = fx.reconciler.subscribe(() => snapshots.push(fx.reconciler.getProgress(id)));
    const held = fx.storage.holdFinish("m-1");
    const running = fx.reconciler.reconcile(id);
    await flush();

    expect(fx.reconciler.getProgress(id)).toMatchObject({
      conversationId: id,
      running: true,
      candidateIds: ["m-1", "m-2"],
      confirmedIds: [],
      declaredIds: [],
    });

    held.resolve();
    await running;

    expect(fx.reconciler.getProgress(id)).toBeNull();
    const running_ = snapshots.filter((snapshot) => snapshot !== null);
    expect(running_[0]?.confirmedIds).toEqual([]);
    expect(running_.some((snapshot) => snapshot.confirmedIds.includes("m-1"))).toBe(true);
    expect(running_[running_.length - 1]?.confirmedIds).toEqual(["m-1", "m-2"]);
    unsubscribe();
  });
});

/* ─────────────── Historia viva y readopción ─────────────── */

describe("historia viva y readopción", () => {
  it("tras cerrar el almacén el hidratador vuelve a leer y la conversación vuelve a ser utilizable", async () => {
    const fx = createFixture([interruptedRecord()]);
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.hydrationStatus("conv-a")).toBe("needsReconciliation");
    const blocked = await fx.controller
      .sendMessage({ conversationId: "conv-a", text: "otro turno" })
      .then(() => null, (reason: unknown) => reason as { code?: string });
    expect(blocked?.code).toBe("historyNeedsReconciliation");
    expect(fx.transport.sendInputs).toEqual([]);

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.memoryState).toBe("updated");
    expect(result.reloadError).toBeUndefined();
    // Los ids del histórico reservados en T3 se readoptan SIN conflicto:
    // el estado pasa a `ready` y la historia viva es la del almacén.
    expect(fx.hydrationStatus("conv-a")).toBe("ready");
    const live = fx.controller.getSnapshot().conversations.find((conversation) => conversation.id === "conv-a");
    expect(live?.messages.map((message) => message.id)).toEqual(["u-1", "m-1"]);
    expect(live?.messages[1]?.role === "assistant" ? live.messages[1].phase : null).toBe("failed");

    const sending = fx.controller.sendMessage({ conversationId: "conv-a", text: "conversación cerrada" });
    await flush();
    fx.transport.resolveSend("req-nuevo");
    await sending;
    expect(fx.transport.sendInputs).toHaveLength(1);
  });

  it("si la relectura del hidratador falla, el almacén queda cerrado y se declara el pendiente", async () => {
    const fx = createFixture([interruptedRecord()]);
    await fx.hydrator.loadConversation("conv-a");
    const failing = new ConversationReconciler({
      port: fx.storage,
      controller: fx.controller,
      reload: () => Promise.reject(new Error("lectura interrumpida")),
    });

    const result = await failing.reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.confirmed).toBe(1);
    expect(result.memoryState).toBe("absent");
    expect(result.reloadError?.code).toBe("reloadFailed");
    expect(result.reloadError?.message).toBe("lectura interrumpida");
    // El cierre del almacén no depende de la memoria: sigue cerrado.
    expect(fx.storage.rowOf("m-1")?.status).toBe("failed");
    // Y la conversación sigue bloqueada para turnos hasta su relectura.
    expect(fx.hydrationStatus("conv-a")).toBe("needsReconciliation");
  });

  it("una memoria viva que aún conserva el candidato no terminal se declara stale", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    const held = storage.holdFinish("m-1");

    const running = reconcilerWith(target, storage).reconcile("conv-a");
    // La conversación entra en la historia viva MIENTRAS la escritura está en
    // vuelo (admisión legítima, misma época: el reconciliador no debe tratarla
    // como obsoleta). Su candidato no terminal es memoria que el almacén ya
    // cerró: eso es exactamente `stale`, no un optimismo.
    target.conversations = [
      liveConversation("conv-a", true, [
        { id: "u-1", role: "user", content: "pregunta 1", createdAtMs: 1_001 },
        liveAssistant("m-1", "streaming"),
      ]),
    ];
    held.resolve();
    const result = await running;

    expect(result.outcome).toBe("reconciled");
    expect(result.confirmed).toBe(1);
    // El almacén está cerrado; la memoria viva no lo refleja: se declara.
    expect(result.memoryState).toBe("stale");
    // El reconciliador no escribe en la memoria: no la readopta por su cuenta.
    expect(target.events).toEqual(["begin:conv-a", "end:conv-a"]);
  });

  it("una conversación ausente de la memoria no se inventa: memoryState absent", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();

    const result = await reconcilerWith(target, storage).reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.memoryState).toBe("absent");
    expect(target.conversations).toEqual([]);
    expect(target.events).toEqual(["begin:conv-a", "end:conv-a"]);
  });

  it("el usuario huérfano se conserva tal cual: ni respuesta inventada ni borrado", async () => {
    const id = "conv-a";
    const fx = createFixture([
      stored(id, [
        row("u-1", id, 1, "user", null),
        row("m-1", id, 2, "assistant", "completed", { content: "respuesta buena", finishReason: "stop" }),
        row("u-2", id, 3, "user", null),
      ]),
    ]);
    const usersBefore = [fx.storage.rowOf("u-1"), fx.storage.rowOf("u-2")];

    const result = await fx.reconciler.reconcile(id);

    expect(result.outcome).toBe("clean");
    expect(result.candidates).toBe(0);
    // Nada se escribe: ni un asistente inventado para el usuario huérfano,
    // ni un borrado/tumba por las dudas.
    expect(fx.storage.writes).toEqual([]);
    expect(fx.storage.recordOf(id)?.messages.map((message) => message.id)).toEqual(["u-1", "m-1", "u-2"]);
    expect(fx.storage.rowOf("u-1")).toEqual(usersBefore[0]);
    expect(fx.storage.rowOf("u-2")).toEqual(usersBefore[1]);
  });
});

/* ─────────────── Exclusividad con el controlador real ─────────────── */

describe("exclusividad con el controlador real", () => {
  it("mientras la reconciliación sostiene la conversación, ni se borra ni se reserva dos veces", async () => {
    const fx = createFixture([interruptedRecord()]);
    const held = fx.storage.holdFinish("m-1");
    const running = fx.reconciler.reconcile("conv-a");
    await flush();

    expect(fx.controller.hasActiveTurnFor("conv-a")).toBe(true);
    expect(controllerErrorCode(() => fx.controller.deleteConversation("conv-a"))).toBe("reconciliationActive");
    expect(controllerErrorCode(() => fx.controller.beginTurn("conv-a"))).toBe("reconciliationActive");
    // Enviar aquí tampoco puede colarse, y por el motivo EXACTO (no por la
    // puerta de la historia: la reserva se comprueba antes).
    const blocked = await fx.controller
      .sendMessage({ conversationId: "conv-a", text: "mientras tanto" })
      .then(() => null, (reason: unknown) => (reason as ConversationControllerError).code);
    expect(blocked).toBe("reconciliationActive");
    expect(fx.transport.sendInputs).toEqual([]);

    held.resolve();
    const result = await running;

    expect(result.outcome).toBe("reconciled");
    // La reserva se libera siempre, también cuando la reconciliación termina.
    expect(fx.controller.hasActiveTurnFor("conv-a")).toBe(false);
    expect(controllerErrorCode(() => fx.controller.beginTurn("conv-a"))).toBeNull();
    fx.controller.endTurn("conv-a");
  });

  it("el fin de una reconciliación no libera la reserva de un turno en vuelo", async () => {
    const fx = createFixture([]);
    const local = fx.controller.createConversation();
    const heldAppend = fx.storage.holdAppend(local.id);
    const sending = fx.controller.sendMessage({ conversationId: local.id, text: "hola" });
    await flush();

    expect(fx.controller.hasActiveTurnFor(local.id)).toBe(true);
    // `endTurn` solo libera reservas de reconciliación: una ajena no se toca.
    fx.controller.endTurn(local.id);
    expect(fx.controller.hasActiveTurnFor(local.id)).toBe(true);

    const result = await fx.reconciler.reconcile(local.id);
    expect(result.outcome).toBe("turnActive");
    expect(fx.storage.finishCalls).toEqual([]);

    heldAppend.resolve();
    await flush();
    fx.transport.resolveSend("req-turno");
    await sending;
    // El turno sigue vivo: su exclusividad la mantiene el controlador.
    expect(fx.controller.hasActiveTurnFor(local.id)).toBe(true);
    fx.transport.emit(completed("req-turno"));
    // El terminal se aplicó en memoria, pero el `finishMessage` encolado aún no
    // ha vuelto del puerto: la conversación SIGUE siendo de esta instancia y la
    // exclusividad no se rompe antes de tiempo (C.1, A).
    expect(fx.controller.hasActiveTurnFor(local.id)).toBe(true);
    await flush();
    // Con la escritura terminal confirmada por el puerto, la exclusividad local
    // se libera por completo.
    expect(fx.controller.hasActiveTurnFor(local.id)).toBe(false);
  });

  it("la escritura terminal propia aún sin veredicto del puerto no se reconcilia", async () => {
    const fx = createFixture([], ["conv-propia", "u-propio", "m-propio"]);
    const local = fx.controller.createConversation();
    const held = fx.storage.holdFinish("m-propio");

    const sending = fx.controller.sendMessage({ conversationId: local.id, text: "hola" });
    await flush();
    fx.transport.resolveSend("req-propio");
    await sending;
    fx.transport.emit(completed("req-propio"));
    await flush();

    // El desenlace ya está en la memoria y su `finishMessage` está EN VUELO: la
    // escritura terminal es de esta instancia, así que la reconciliación del
    // histórico no existe para esa conversación (C.1, A).
    expect(fx.storage.finishCalls.map((call) => call.messageId)).toEqual(["m-propio"]);
    expect(fx.controller.hasActiveTurnFor(local.id)).toBe(true);

    const result = await fx.reconciler.reconcile(local.id);

    expect(result.outcome).toBe("turnActive");
    expect(result.error?.code).toBe("turnActive");
    // Ni una lectura: la guarda de exclusividad es previa a tocar el almacén.
    expect(fx.storage.getCalls).toEqual([]);
    expect(fx.storage.finishCalls).toHaveLength(1);

    held.resolve();
    await flush();
    // El puerto devolvió su veredicto: la exclusividad propia se libera.
    expect(fx.controller.hasActiveTurnFor(local.id)).toBe(false);
  });
});

/* ─────────────── Identidades del registro (C.1, B) ─────────────── */

describe("identidades del registro contra las reservas del controlador", () => {
  it("un mensaje reservado por OTRA conversación invalida el registro entero: cero escrituras", async () => {
    const fx = createFixture([interruptedRecord("conv-a")]);
    // El hidratador ya reservó las identidades de OTRA conversación del almacén
    // y una de ellas es justo el id del candidato de `conv-a`.
    expect(fx.controller.registerHydratedIds("conv-b", ["m-1"])).toBe(true);

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("notReconcilable");
    expect(result.error?.code).toBe("identityConflict");
    expect(result.error?.message).toContain("m-1");
    expect(result.error?.message).toContain("conv-b");
    // El registro SÍ se leyó (la identidad de una fila solo se conoce leyéndola);
    // sobre él no se escribió nada.
    expect(fx.storage.getCalls).toEqual(["conv-a"]);
    expect(fx.storage.finishCalls).toEqual([]);
    expect(fx.storage.writes).toEqual([]);
    expect(fx.storage.rowOf("m-1")?.status).toBe("streaming");
    // Y la fila ajena no se incorporó a la historia ni se reservó de nuevo.
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
  });

  it("un id de mensaje emitido por esta instancia no se toca aunque sea candidato de otra fila", async () => {
    // `m-1` es a la vez el asistente del turno LOCAL y el candidato de la fila
    // histórica de `conv-x`: la fila no es histórico ajeno, es la sobra de un id
    // propio o un registro que reutilizó el nuestro.
    const fx = createFixture([interruptedRecord("conv-x")], ["conv-local", "u-local", "m-1"]);
    const local = fx.controller.createConversation();
    const sending = fx.controller.sendMessage({ conversationId: local.id, text: "turno propio" });
    await flush();
    fx.transport.resolveSend("req-propio");
    await sending;
    await flush();

    const result = await fx.reconciler.reconcile("conv-x");

    expect(result.outcome).toBe("notReconcilable");
    expect(result.error?.code).toBe("identityConflict");
    expect(result.error?.message).toContain("m-1");
    expect(fx.storage.finishCalls).toEqual([]);
    expect(fx.storage.writes.filter((write) => write.startsWith("finishMessage"))).toEqual([]);
    expect(fx.storage.recordOf("conv-x")?.messages.map((message) => [message.id, message.status])).toEqual([
      ["u-1", null],
      ["m-1", "streaming"],
    ]);
  });

  it("la reserva puesta por la propia conversación objetivo no bloquea: es la fila a cerrar", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    // Reserva legítima del hidratador sobre LA MISMA conversación objetivo (fila
    // retenida como candidata en T3): no es un conflicto, es el trabajo de T4.
    target.idOwners.set("m-1", "conv-a");

    const result = await reconcilerWith(target, storage).reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.confirmed).toBe(1);
    expect(storage.rowOf("m-1")?.status).toBe("failed");
  });

  it("el conflicto puede estar en una fila ya terminal: aun así no se escribe nada", async () => {
    const id = "conv-a";
    const storage = new RecoveryStore();
    storage.put(
      stored(id, [
        row("u-1", id, 1, "user", null),
        row("m-0", id, 2, "assistant", "completed", { content: "respuesta buena" }),
        row("u-2", id, 3, "user", null),
        row("m-1", id, 4, "assistant", "streaming", { finishReason: null }),
      ]),
    );
    const target = new FakeTarget();
    // La fila en conflicto NO es candidata (ya está cerrada): no por eso el
    // registro es bueno. Se validan TODAS las identidades antes de escribir.
    target.idOwners.set("m-0", "conv-ajena");

    const result = await reconcilerWith(target, storage).reconcile(id);

    expect(result.outcome).toBe("notReconcilable");
    expect(result.error?.code).toBe("identityConflict");
    expect(storage.getCalls).toEqual([id]);
    expect(storage.finishCalls).toEqual([]);
    expect(storage.writes).toEqual([]);
    // "Cero escrituras" es cero escrituras: el candidato sigue abierto.
    expect(storage.recordOf(id)?.messages.map((message) => [message.id, message.status])).toEqual([
      ["u-1", null],
      ["m-0", "completed"],
      ["u-2", null],
      ["m-1", "streaming"],
    ]);
  });
});

/* ─────────────── Confirmación contra el registro completo (C.1, C/D) ─────────────── */

describe("el cierre se confirma contra el registro completo", () => {
  const FOREIGN_USAGE = { promptTokens: 111, completionTokens: 222, totalTokens: 333 };
  const FOREIGN_TIMINGS = {
    promptMs: 1_000,
    promptPerSecond: 100,
    promptPerTokenMs: 9,
    predictedMs: 2_000,
    predictedPerSecond: 50,
    predictedPerTokenMs: 20,
  };

  it("el almacén conserva las métricas previas y el cierre sigue siendo confirmable", async () => {
    const fx = createFixture([interruptedRecord("conv-a", { usage: FOREIGN_USAGE, timings: FOREIGN_TIMINGS })]);
    const before = fx.storage.rowOf("m-1");

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.confirmed).toBe(1);
    // Nunca se inventan métricas: el cierre de recuperación envía `null`.
    expect(fx.storage.finishCalls[0]?.input.usage).toBeNull();
    expect(fx.storage.finishCalls[0]?.input.timings).toBeNull();
    // `finish_message` COALESCEN esos campos, así que lo almacenado sigue ahí
    // (decisión 43): el cierre no borra las métricas de los `saveProgress`.
    const after = fx.storage.rowOf("m-1");
    expect(after?.status).toBe("failed");
    expect(after?.finishReason).toBe(RECOVERED_FINISH_REASON);
    expect(after?.usage).toEqual(before?.usage);
    expect(after?.timings).toEqual(before?.timings);
  });

  it("unas métricas escritas por otro a mitad de vuelo desconfirman el cierre", async () => {
    const fx = createFixture([interruptedRecord()]);
    const held = fx.storage.holdFinish("m-1");
    const running = fx.reconciler.reconcile("conv-a");
    await flush();
    // OTRO escritor deja métricas en la fila mientras nuestra escritura está en
    // vuelo: el almacén devuelve un registro con nuestro status, nuestra razón y
    // nuestro código... y métricas ajenas. No es nuestro cierre.
    fx.storage.mutateRow("m-1", { usage: FOREIGN_USAGE });
    held.resolve();

    const result = await running;

    expect(result.outcome).toBe("declaredFailure");
    expect(result.confirmed).toBe(0);
    expect(result.declared).toBe(1);
    expect(result.results[0]).toMatchObject({ messageId: "m-1", outcome: "notConfirmed", storedStatus: "failed" });
    expect(result.results[0]?.error?.code).toBe("terminalConflict");
    expect(result.error?.code).toBe("terminalConflict");
    // Lo ajeno se respeta: no se reescribe.
    expect(fx.storage.rowOf("m-1")?.usage).toEqual(FOREIGN_USAGE);
  });

  it("un cierre que repite estado, razón y código pero no el resto del registro no se confirma", async () => {
    const fx = createFixture([interruptedRecord()]);
    fx.storage.failNextFinish("m-1", storageError("storageUnavailable", "respuesta perdida"));
    const held = fx.storage.holdFinish("m-1");
    const running = fx.reconciler.reconcile("conv-a");
    await flush();
    // Mientras la escritura está retenida llega OTRO cierre al almacén: repite
    // `failed` + `interrupted` y hasta el código, pero contenido y mensaje son
    // ajenos. Confirmar comparando tres campos sería afirmar sin prueba.
    fx.storage.mutateRow("m-1", {
      status: RECOVERED_FINISH_STATUS,
      finishReason: RECOVERED_FINISH_REASON,
      error: { code: RECOVERED_ERROR_CODE, message: "cierre de otro escritor" },
      content: "contenido ajeno",
    });
    held.resolve();

    const result = await running;

    expect(result.outcome).toBe("declaredFailure");
    expect(result.confirmed).toBe(0);
    expect(result.results[0]).toMatchObject({ messageId: "m-1", outcome: "notConfirmed", storedStatus: "failed" });
    expect(result.results[0]?.error?.code).toBe("terminalConflict");
    // Y el registro ajeno queda intacto: no se pisa ni se reafirma propio.
    expect(fx.storage.rowOf("m-1")).toMatchObject({
      content: "contenido ajeno",
      error: { code: RECOVERED_ERROR_CODE, message: "cierre de otro escritor" },
    });
  });

  it("la fila desaparecida tras un cierre confirmado se declara ausencia, no confirmación", async () => {
    const fx = createFixture([interruptedRecord()]);
    // Guion: la lectura inicial manda el registro; la releída de verificación ya
    // no contiene la fila (la borraron justo después de escribirla).
    fx.storage.queueGet("conv-a", () => Promise.resolve(fx.storage.recordOf("conv-a")));
    fx.storage.queueGet("conv-a", () => Promise.resolve(recordWithout(fx.storage, "conv-a", "m-1")));

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.results[0]?.outcome).toBe("notConfirmed");
    expect(result.results[0]?.error?.code).toBe("recordAbsent");
    // La distinción honesta: el puerto SÍ confirmó el cierre al escribirlo; lo
    // que falta es la lectura que lo reafirme. No se afirma ni se desdice.
    expect(result.results[0]?.error?.message).toContain("confirmó el cierre");
    expect(result.confirmed).toBe(0);
    expect(result.outcome).toBe("declaredFailure");
    expect(fx.storage.rowOf("m-1")?.status).toBe("failed");
  });

  it("un rechazo cuyo estado no puede consultarse se declara sin afirmar", async () => {
    const fx = createFixture([interruptedRecord()]);
    fx.storage.failNextFinish("m-1", storageError("storageUnavailable", "respuesta perdida"));
    // La consulta de estado que sigue al rechazo tampoco encuentra la fila.
    fx.storage.queueGet("conv-a", () => Promise.resolve(fx.storage.recordOf("conv-a")));
    fx.storage.queueGet("conv-a", () => Promise.resolve(recordWithout(fx.storage, "conv-a", "m-1")));

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.results[0]?.outcome).toBe("writeRejected");
    // El código original del almacén se conserva, y se añade el estado REAL de
    // la consulta: el rechazo no se convierte en confirmación ni en desmentida.
    expect(result.results[0]?.error?.code).toBe("storageUnavailable");
    expect(result.results[0]?.error?.message).toContain("El estado almacenado no pudo consultarse tras el rechazo");
    expect(result.results[0]?.storedStatus).toBeUndefined();
    expect(result.confirmed).toBe(0);
    expect(result.outcome).toBe("declaredFailure");
    expect(fx.storage.finishCalls).toHaveLength(1);
  });
});

/* ─────────────── Ciclo de vida y memoria tras cada espera (C.1, E/F) ─────────────── */

describe("ciclo de vida y memoria tras cada espera", () => {
  it("un ciclo de vida roto tras escribir no dispara ni verificación ni relectura", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    let reloads = 0;
    const reconciler = new ConversationReconciler({
      port: storage,
      controller: target,
      reload: () => {
        reloads += 1;
        return Promise.resolve();
      },
    });
    const held = storage.holdFinish("m-1");
    const running = reconciler.reconcile("conv-a");
    await flush();

    target.epoch = 6; // la vida local del id cambió con la escritura en vuelo
    held.resolve();

    const result = await running;

    expect(result.outcome).toBe("stale");
    expect(result.error?.code).toBe("staleEpoch");
    // La memoria ya no depende de esta pasada: no se describe, se declara
    // desconocida.
    expect(result.memoryState).toBe("unknown");
    // Lo ya escrito conserva SU prueba (el almacén lo devolvió cerrado): no se
    // desdice, pero tampoco se hace nada nuevo sobre un ciclo obsoleto.
    expect(result.results[0]).toMatchObject({ messageId: "m-1", outcome: "confirmed", storedStatus: "failed" });
    expect(storage.getCalls).toEqual(["conv-a"]);
    expect(reloads).toBe(0);
    expect(target.events).toEqual(["begin:conv-a", "end:conv-a"]);
  });

  it("una reconciliación posterior completa la hidratación pendiente sin reescribir el terminal", async () => {
    const fx = createFixture([interruptedRecord()]);
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.hydrationStatus("conv-a")).toBe("needsReconciliation");
    // La PRIMERA relectura falla; las siguientes releen por la vía de siempre.
    let attempts = 0;
    const flaky = new ConversationReconciler({
      port: fx.storage,
      controller: fx.controller,
      reload: async (conversationId) => {
        attempts += 1;
        if (attempts === 1) throw new Error("lectura interrumpida");
        await fx.hydrator.reloadConversation(conversationId);
      },
      hydrationPending: (conversationId) => fx.hydrator.needsRehydration(conversationId),
    });

    const first = await flaky.reconcile("conv-a");
    expect(first.outcome).toBe("reconciled");
    expect(first.reloadError?.code).toBe("reloadFailed");
    expect(first.memoryState).toBe("absent");
    // El almacén quedó cerrado y la memoria sigue pendiente.
    expect(fx.hydrationStatus("conv-a")).toBe("needsReconciliation");
    expect(fx.hydrator.needsRehydration("conv-a")).toBe(true);

    const second = await flaky.reconcile("conv-a");

    expect(second.outcome).toBe("clean");
    expect(second.candidates).toBe(0);
    expect(second.memoryState).toBe("updated");
    expect(second.reloadError).toBeUndefined();
    expect(fx.hydrationStatus("conv-a")).toBe("ready");
    expect(fx.hydrator.needsRehydration("conv-a")).toBe(false);
    // Ninguna escritura nueva: el terminal ya estaba cerrado en el almacén.
    expect(fx.storage.finishCalls).toHaveLength(1);
    expect(fx.storage.writes).toEqual([`finishMessage:m-1:${RECOVERED_FINISH_STATUS}`]);
    const live = fx.controller.getSnapshot().conversations.find((conversation) => conversation.id === "conv-a");
    expect(live?.messages.map((message) => message.id)).toEqual(["u-1", "m-1"]);
    expect(live?.messages[1]?.role === "assistant" ? live.messages[1].phase : null).toBe("failed");
  });

  it("un histórico ya cerrado con la hidratación pendiente se completa sin tocar el almacén", async () => {
    const id = "conv-a";
    const fx = createFixture([
      stored(id, [
        row("u-1", id, 1, "user", null),
        row("m-1", id, 2, "assistant", "completed", { content: "respuesta buena" }),
        row("u-2", id, 3, "user", null),
      ]),
    ]);
    // La primera lectura del histórico falla: la hidratación queda PENDIENTE.
    fx.storage.queueGet(id, () => Promise.reject(storageError("ipcRejected", "lectura rechazada por el backend")));
    await fx.hydrator.loadConversation(id);
    expect(fx.hydrationStatus(id)).toBe("error");
    expect(fx.hydrator.needsRehydration(id)).toBe(true);

    const result = await fx.reconciler.reconcile(id);

    expect(result.outcome).toBe("clean");
    expect(result.candidates).toBe(0);
    // La reconciliación limpia es también la vía que completa la hidratación que
    // este módulo dejó a medias, sin escribir una sola fila.
    expect(result.memoryState).toBe("updated");
    expect(result.reloadError).toBeUndefined();
    expect(fx.hydrationStatus(id)).toBe("ready");
    expect(fx.storage.writes).toEqual([]);
    expect(fx.storage.finishCalls).toEqual([]);
  });

  it("una relectura que se resuelve sin admitir no se informa como memoria actualizada", async () => {
    const storage = new RecoveryStore();
    storage.put(interruptedRecord("conv-a"));
    const target = new FakeTarget();
    // La promesa se resuelve (el hidratador no rechaza), pero NO admitió nada:
    // resolver no es admitir (C.1, F).
    const reconciler = new ConversationReconciler({
      port: storage,
      controller: target,
      reload: () => Promise.resolve(),
    });

    const result = await reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("reconciled");
    expect(result.confirmed).toBe(1);
    expect(result.reloadError).toBeUndefined();
    // Y el estado de la memoria dice la verdad: nada en la historia viva.
    expect(result.memoryState).toBe("absent");
    expect(target.conversations).toEqual([]);
  });

  it("sin hidratación pendiente la pasada limpia no vuelve a leer ni trae histórico a la memoria", async () => {
    const fx = createFixture([
      stored("conv-a", [
        row("u-1", "conv-a", 1, "user", null),
        row("m-1", "conv-a", 2, "assistant", "completed", { content: "respuesta buena" }),
      ]),
    ]);

    const result = await fx.reconciler.reconcile("conv-a");

    expect(result.outcome).toBe("clean");
    expect(result.memoryState).toBe("absent");
    // Una sola lectura: la obligatoria antes de afirmar nada. Nadie pidió leer
    // esta conversación, así que no se trae histórico a la memoria de balde.
    expect(fx.storage.getCalls).toEqual(["conv-a"]);
    expect(fx.hydrationStatus("conv-a")).toBeUndefined();
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
  });
});
