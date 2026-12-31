/**
 * Identidad de conversaciones y mensajes (Fase 2.1E.3B.6.4-A, T1).
 *
 * El defecto que estas pruebas fijan: hasta ahora el controlador generaba sus
 * ids con un contador POR INSTANCIA (`conv-1`, `msg-1`, …). Al arrancar la app
 * el contador volvía a cero, así que la segunda sesión (o un segundo
 * controlador del mismo proceso) reemitía ids ya escritos en SQLite. El store
 * rechaza el `create` duplicado (`conversationIdAlreadyExists`), pero un
 * `appendMessage` sobre una conversación ajena ya existente SÍ lo acepta: el
 * riesgo real era escribir mensajes de una sesión dentro de la conversación de
 * otra. Estas pruebas fijan las garantías:
 *
 * 1. Los ids son UUID v4 criptográficos: no hay contador que se reinicie y no
 *    dependen de cuántas instancias o sesiones existan.
 * 2. Una colisión de identidad se DECLARA y NUNCA se adopta: la instancia que
 *    llega tarde no escribe en la conversación existente ni la presenta como
 *    suya, y no reintenta indefinidamente un `create` condenado.
 * 3. Un fallo TRANSITORIO del almacén sigue siendo distinguible (y se sigue
 *    reintentando): no se maquilla de conflicto ni viceversa.
 *
 * El falso almacén de este archivo NO es un eco: emula las reglas de identidad
 * de `src-tauri/src/storage/store.rs` (clave primaria en `id`, FK de mensajes,
 * `seq = MAX+1`, estados obligatorios por rol), porque lo que hay que poder
 * reproducir es exactamente lo que el almacén real acepta o rechaza.
 */

import { describe, expect, it } from "vitest";
import { ConversationController, ConversationControllerError } from "../inferenceController";
import type { ConversationDto } from "../inferenceController";
import type {
  ConversationRecordDto,
  ConversationStoragePort,
  ConversationSummaryDto,
  ConversationWithMessagesDto,
  MessageRecordDto,
  NewConversationInputDto,
  NewMessageInputDto,
  StorageCommandErrorDto,
  StorageStatusDto,
} from "../storage";
import { SecureRandomUnavailableError } from "../ids";
import { FakeTransport, completed, delta, flush } from "./inferenceTestKit";

/** UUID v4 canónico: 8-4-4-4-12, minúsculas, versión 4, variante RFC 4122. */
const CANONICAL_UUID_V4 =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

const storageError = (code: string, message: string): StorageCommandErrorDto => ({
  code,
  message,
});

/**
 * Almacén compartido entre instancias: un solo estado para N controladores,
 * con las restricciones de identidad del store real. Un `append` sobre una
 * conversación que ya existe se ACEPTA (así se corrompía la conversación de
 * otra sesión): eso es lo que las pruebas de conflicto demuestran que el
 * controlador ya no hace.
 */
class SharedStoreFake implements ConversationStoragePort {
  /** Intentos de `create` recibidos, en orden (incluye los rechazados). */
  readonly createAttempts: string[] = [];
  /** Intentos de `append` recibidos, en orden (incluye los rechazados). */
  readonly appendAttempts: { conversationId: string; id: string; content: string }[] = [];
  /** Creaciones rechazadas porque el id ya estaba en el almacén. */
  readonly idConflicts: string[] = [];

  private readonly conversations = new Map<string, ConversationRecordDto>();
  private readonly messages = new Map<string, MessageRecordDto>();
  /** Próximos rechazos guionados de `createConversation` (transitorios). */
  private transientFailures: StorageCommandErrorDto[] = [];

  /** Filas de mensajes de una conversación, en `seq`. */
  messagesOf(conversationId: string): MessageRecordDto[] {
    return [...this.messages.values()]
      .filter((message) => message.conversationId === conversationId)
      .sort((a, b) => a.seq - b.seq);
  }

  hasConversation(id: string): boolean {
    return this.conversations.has(id);
  }

  /** Guioniza un rechazo transitorio (recuperable) de la próxima creación. */
  failNextCreate(error = storageError("storageUnavailable", "almacén no disponible")): void {
    this.transientFailures.push(error);
  }

  private reject(error: StorageCommandErrorDto): Promise<never> {
    return Promise.reject(error);
  }

  status(): Promise<StorageStatusDto> {
    return Promise.resolve({ available: true, schemaVersion: 1, error: null });
  }

  listConversations(): Promise<ConversationSummaryDto[]> {
    return Promise.resolve([]);
  }

  getConversation(conversationId: string): Promise<ConversationWithMessagesDto | null> {
    const record = this.conversations.get(conversationId);
    if (record === undefined) return Promise.resolve(null);
    return Promise.resolve({ ...record, messages: this.messagesOf(conversationId) });
  }

  createConversation(input: NewConversationInputDto): Promise<ConversationRecordDto> {
    this.createAttempts.push(input.id);
    const transient = this.transientFailures.shift();
    if (transient !== undefined) return this.reject(transient);
    if (this.conversations.has(input.id)) {
      this.idConflicts.push(input.id);
      return this.reject(
        storageError("conversationIdAlreadyExists", `la conversación ${input.id} ya existe`),
      );
    }
    const record: ConversationRecordDto = { ...input };
    this.conversations.set(input.id, record);
    return Promise.resolve(record);
  }

  renameConversation(conversationId: string, newTitle: string): Promise<boolean> {
    const record = this.conversations.get(conversationId);
    if (record === undefined) return Promise.resolve(false);
    this.conversations.set(conversationId, { ...record, title: newTitle });
    return Promise.resolve(true);
  }

  deleteConversation(conversationId: string): Promise<boolean> {
    for (const [id, message] of [...this.messages]) {
      if (message.conversationId === conversationId) this.messages.delete(id);
    }
    return Promise.resolve(this.conversations.delete(conversationId));
  }

  appendMessage(
    conversationId: string,
    input: NewMessageInputDto,
  ): Promise<MessageRecordDto> {
    this.appendAttempts.push({ conversationId, id: input.id, content: input.content });
    if (!this.conversations.has(conversationId)) {
      return this.reject(
        storageError("conversationNotFound", `la conversación ${conversationId} no existe`),
      );
    }
    if (this.messages.has(input.id)) {
      return this.reject(
        storageError("messageIdAlreadyExists", `el mensaje ${input.id} ya existe`),
      );
    }
    // Reglas de estado del store: el asistente nace no terminal con estado;
    // el usuario nunca tiene estado.
    if (input.role === "assistant" && (input.status === null || input.status === undefined)) {
      return this.reject(storageError("invalidInput", "el asistente requiere estado"));
    }
    if (input.role === "user" && input.status !== null) {
      return this.reject(storageError("invalidInput", "el usuario no admite estado"));
    }
    const seq = Math.max(0, ...this.messagesOf(conversationId).map((message) => message.seq)) + 1;
    const record: MessageRecordDto = {
      id: input.id,
      conversationId,
      seq,
      role: input.role,
      content: input.content,
      reasoningContent: input.reasoningContent,
      status: input.status,
      requestId: input.requestId,
      profileId: input.profileId,
      modelId: input.modelId,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
      createdAtMs: input.createdAtMs,
    };
    this.messages.set(input.id, record);
    return Promise.resolve(record);
  }

  saveProgress(messageId: string): Promise<MessageRecordDto> {
    const record = this.messages.get(messageId);
    if (record === undefined) {
      return this.reject(storageError("messageNotFound", `el mensaje ${messageId} no existe`));
    }
    return Promise.resolve(record);
  }

  finishMessage(messageId: string): Promise<MessageRecordDto> {
    const record = this.messages.get(messageId);
    if (record === undefined) {
      return this.reject(storageError("messageNotFound", `el mensaje ${messageId} no existe`));
    }
    return Promise.resolve(record);
  }
}

/* ─────────────── Fixtures ─────────────── */

interface Instance {
  controller: ConversationController;
  transport: FakeTransport;
}

function createInstance(
  storage: ConversationStoragePort,
  idFactory?: () => string,
): Instance {
  const transport = new FakeTransport();
  const controller = new ConversationController({
    transport,
    profileId: "profile-a",
    storage,
    // T0.I1 (D4): el modo persistido exige una puerta real de historial.
    // Esta suite prueba reglas de identidad (creación, colisión, borrado),
    // no la puerta: un stub permisivo (siempre `null` = utilizable) no
    // altera ninguna aserción. Stub de prueba; nunca composición de
    // producción.
    historyGate: () => null,
    ...(idFactory === undefined ? {} : { idFactory }),
  });
  return { controller, transport };
}

/** Drena micro/macro-tareas como el resto de suites de persistencia. */
async function drain(): Promise<void> {
  await flush();
  await flush();
}

function conversationOf(controller: ConversationController, id: string): ConversationDto {
  const found = controller.getSnapshot().conversations.find((c) => c.id === id);
  if (found === undefined) throw new Error(`la conversación ${id} no está en el snapshot`);
  return found;
}

/** Secuencia determinista y finita de ids: al agotarse emite ids propios y
 *  distintos, para que una prueba que consuma más identificadores de los
 *  previstos no se enmascare con un error ni con ids repetidos. */
function sequence(ids: readonly string[]): () => string {
  let index = 0;
  return () => {
    const next = ids[index];
    index += 1;
    return next ?? `extra-${index}`;
  };
}

/** Generador que devuelve SIEMPRE el mismo id: una fábrica inyectada en una
 *  prueba es legítimo que repita (es el caso extremo que hay que declarar);
 *  no se le aplica el control de duplicados locales del controlador. */
function constant(id: string): () => string {
  return () => id;
}

/** Turno completo (gate de persistencia superado y fila terminal escrita). */
async function completeTurn(instance: Instance, requestId = "req-1"): Promise<void> {
  const sending = instance.controller.sendMessage({ text: "hola" });
  await drain();
  instance.transport.resolveSend(requestId);
  await sending;
  await drain();
  instance.transport.emit(delta(requestId, 2, "respuesta"));
  instance.transport.emit(completed(requestId));
  await drain();
}

async function expectRejectedCode(
  promise: Promise<unknown>,
  code: string,
): Promise<ConversationControllerError> {
  let caught: unknown;
  try {
    await promise;
  } catch (error) {
    caught = error;
  }
  expect(caught).toBeInstanceOf(ConversationControllerError);
  expect((caught as ConversationControllerError).code).toBe(code);
  return caught as ConversationControllerError;
}

/* ─────────────── T1: colisión entre instancias (el defecto) ─────────────── */

describe("identidad entre instancias del controlador", () => {
  it("dos instancias distintas ya no nacen con el mismo id para su primera conversación", async () => {
    const store = new SharedStoreFake();
    const first = createInstance(store);
    const second = createInstance(store);

    const idsFirst = [
      first.controller.createConversation().id,
      first.controller.createConversation().id,
      first.controller.createConversation().id,
    ];
    const idsSecond = [
      second.controller.createConversation().id,
      second.controller.createConversation().id,
      second.controller.createConversation().id,
    ];
    await drain();

    // Con el contador por instancia los dos primeros ids eran idénticos
    // (`conv-1`) y la segunda creación se rechazaba por id repetido.
    const all = [...idsFirst, ...idsSecond];
    expect(new Set(all).size).toBe(6);
    expect(store.idConflicts).toEqual([]);
    expect(store.createAttempts).toHaveLength(6);
    for (const id of idsFirst) expect(conversationOf(first.controller, id).persisted).toBe(true);
    for (const id of idsSecond) {
      expect(conversationOf(second.controller, id).persisted).toBe(true);
    }
  });

  it("los ids generados son UUID v4 canónicos y caben en validate_id del almacén", async () => {
    const store = new SharedStoreFake();
    const instance = createInstance(store);
    const ids: string[] = [];
    for (let i = 0; i < 200; i += 1) ids.push(instance.controller.createConversation().id);
    await drain();

    expect(new Set(ids).size).toBe(200);
    for (const id of ids) {
      expect(id).toMatch(CANONICAL_UUID_V4);
      // `validate_id` de `store.rs`: no vacío, sin caracteres de control,
      // longitud <= MAX_ID_CHARS (128).
      expect(id.trim()).toBe(id);
      expect(id.length).toBe(36);
      expect(id).not.toMatch(/[\s\p{Cc}]/u);
    }
    // Ningún id conserva el antiguo prefijo de contador (nada que resetear).
    expect(ids.some((id) => id.startsWith("conv-") || id.startsWith("msg-"))).toBe(false);
  });

  it("los ids de los mensajes de dos instancias tampoco se solapan", async () => {
    const store = new SharedStoreFake();
    const first = createInstance(store);
    const second = createInstance(store);
    first.controller.createConversation();
    second.controller.createConversation();
    await drain();

    await completeTurn(first, "req-a");
    await completeTurn(second, "req-b");

    const messageIds = store.appendAttempts.map((attempt) => attempt.id);
    expect(messageIds).toHaveLength(4); // usuario + asistente por turno
    expect(new Set(messageIds).size).toBe(4);
    for (const id of messageIds) expect(id).toMatch(CANONICAL_UUID_V4);
    expect(store.hasConversation(first.controller.getSnapshot().conversations[0].id)).toBe(true);
    expect(store.hasConversation(second.controller.getSnapshot().conversations[0].id)).toBe(true);
  });
});

/* ─────────────── T1: conflicto de identidad ─────────────── */

describe("conflicto de identidad: jamás se adopta la conversación ajena", () => {
  it("la instancia que llega tarde no escribe en la conversación existente", async () => {
    const store = new SharedStoreFake();
    // MISMA secuencia de ids en las dos instancias: la colisión que producía
    // el contador, reproducida de forma determinista.
    const legacy = () => sequence(["conv-1", "msg-1", "msg-2"]);
    const owner = createInstance(store, legacy());
    owner.controller.createConversation();
    await completeTurn(owner);

    const rowsBefore = store.messagesOf("conv-1").length;
    const attemptsBefore = store.appendAttempts.length;
    expect(rowsBefore).toBe(2);

    const intruder = createInstance(store, legacy());
    const stolen = intruder.controller.createConversation();
    await drain();

    // El almacén rechaza el `create`: el id pertenece a otra sesión.
    expect(store.idConflicts).toEqual([stolen.id]);
    expect(stolen.id).toBe("conv-1");
    expect(conversationOf(intruder.controller, stolen.id).persisted).toBe(false);
    expect(intruder.controller.getSnapshot().persistence.lastFailure).toMatchObject({
      operation: "createConversation",
      conversationId: "conv-1",
      messageId: null,
      error: { code: "conversationIdAlreadyExists" },
    });

    // Y el envío se rechaza por conflicto de identidad, declarado como tal
    // (no como un fallo transitorio), sin tocar el motor ni escribir filas.
    await expectRejectedCode(intruder.controller.sendMessage({ text: "intruso" }), "storageIdConflict");
    expect(intruder.transport.sendInputs).toHaveLength(0);
    expect(conversationOf(intruder.controller, stolen.id).messages).toHaveLength(0);
    expect(conversationOf(intruder.controller, stolen.id).persisted).toBe(false);

    // Ningún append nuevo, ni siquiera intentado: la conversación ajena está
    // intacta (era el riesgo real: `appendMessage` la habría aceptado).
    expect(store.appendAttempts).toHaveLength(attemptsBefore);
    expect(store.appendAttempts.some((attempt) => attempt.content === "intruso")).toBe(false);
    expect(store.messagesOf("conv-1")).toHaveLength(rowsBefore);

    // El conflicto es definitivo: no se reintenta un `create` condenado, pero
    // el rechazo se sigue declarando en cada intento con el código del almacén.
    await expectRejectedCode(
      intruder.controller.sendMessage({ text: "otro intento" }),
      "storageIdConflict",
    );
    expect(store.createAttempts).toHaveLength(2); // dueño + intruso, sin reintentos
    expect(store.idConflicts).toEqual(["conv-1"]); // declarado una sola vez
    expect(store.appendAttempts).toHaveLength(attemptsBefore);
    expect(store.messagesOf("conv-1")).toHaveLength(rowsBefore);
    expect(intruder.controller.getSnapshot().persistence.lastFailure).toMatchObject({
      operation: "createConversation",
      conversationId: "conv-1",
      error: { code: "conversationIdAlreadyExists" },
    });

    // La instancia dueña no se enteró ni se dañó: su conversación sigue
    // persistida y con sus dos filas, sin ningún fallo declarado.
    expect(store.messagesOf("conv-1").map((message) => message.role)).toEqual([
      "user",
      "assistant",
    ]);
    expect(owner.controller.getSnapshot().persistence.lastFailure).toBeNull();
  });

  it("el dueño del id sigue escribiendo con normalidad mientras el intruso queda bloqueado", async () => {
    const store = new SharedStoreFake();
    // Una única secuencia para toda la vida del dueño (creación + dos turnos).
    const owner = createInstance(
      store,
      sequence(["conv-1", "msg-1", "msg-2", "msg-3", "msg-4"]),
    );
    owner.controller.createConversation();
    await completeTurn(owner);

    const intruder = createInstance(store, sequence(["conv-1"]));
    intruder.controller.createConversation();
    await drain();
    expect(store.idConflicts).toEqual(["conv-1"]);

    // Segundo turno del dueño: ids propios, gate superado, motor invocado.
    await completeTurn(owner, "req-2");
    expect(owner.transport.sendInputs).toHaveLength(2);
    expect(store.messagesOf("conv-1")).toHaveLength(4);

    await expectRejectedCode(
      intruder.controller.sendMessage({ text: "intruso" }),
      "storageIdConflict",
    );
    expect(intruder.transport.sendInputs).toHaveLength(0);
    expect(store.messagesOf("conv-1")).toHaveLength(4);
    // El intruso tampoco puede renombrar la fila ajena.
    intruder.controller.renameConversation("conv-1", "mía");
    await drain();
    expect(store.messagesOf("conv-1")).toHaveLength(4);
    expect(store.hasConversation("conv-1")).toBe(true);
    expect(owner.controller.getSnapshot().conversations[0].title).not.toBe("mía");
  });

  it("el intruso no borra la fila ajena aunque sí retire su copia local", async () => {
    const store = new SharedStoreFake();
    const owner = createInstance(store, sequence(["conv-1", "msg-1", "msg-2"]));
    owner.controller.createConversation();
    await completeTurn(owner);

    const intruder = createInstance(store, constant("conv-1"));
    intruder.controller.createConversation();
    await drain();

    intruder.controller.deleteConversation("conv-1");
    await drain();

    // La fila del almacén pertenece a otra sesión: no se toca.
    expect(store.hasConversation("conv-1")).toBe(true);
    expect(store.messagesOf("conv-1")).toHaveLength(2);
    // La copia local del intruso sí desaparece, y el intento queda declarado.
    expect(intruder.controller.getSnapshot().conversations).toHaveLength(0);
    expect(store.createAttempts).toHaveLength(2);
    expect(store.idConflicts).toEqual(["conv-1"]);
    expect(intruder.controller.getSnapshot().persistence.lastFailure).toMatchObject({
      operation: "deleteConversation",
      conversationId: "conv-1",
      error: { code: "conversationIdAlreadyExists" },
    });
    // La dueña sigue viéndola y persistida.
    expect(owner.controller.getSnapshot().conversations).toHaveLength(1);
    expect(owner.controller.getSnapshot().conversations[0].persisted).toBe(true);
  });

  it("un fallo transitorio del almacén NO se confunde con un conflicto de identidad", async () => {
    const store = new SharedStoreFake();
    // El `create` anticipado de `createConversation` consume el primer fallo;
    // el gate de `sendMessage` encuentra el segundo.
    store.failNextCreate();
    store.failNextCreate();
    const instance = createInstance(store);
    const conversation = instance.controller.createConversation();
    await drain();
    expect(conversationOf(instance.controller, conversation.id).persisted).toBe(false);

    // El primer intento del gate sigue fallando: se declara `storageFailed`
    // (recuperable), no `storageIdConflict`, y no hay append ni motor.
    await expectRejectedCode(instance.controller.sendMessage({ text: "hola" }), "storageFailed");
    expect(store.appendAttempts).toHaveLength(0);
    expect(instance.transport.sendInputs).toHaveLength(0);
    expect(store.idConflicts).toEqual([]);
    expect(instance.controller.getSnapshot().persistence.lastFailure).toMatchObject({
      operation: "createConversation",
      error: { code: "storageUnavailable" },
    });

    // Y se reintenta: la conversación queda persistida y el turno arranca.
    await completeTurn(instance);
    expect(instance.transport.sendInputs).toHaveLength(1);
    expect(conversationOf(instance.controller, conversation.id).persisted).toBe(true);
    expect(store.appendAttempts).toHaveLength(2);
    expect(store.idConflicts).toEqual([]);
    expect(store.createAttempts.filter((id) => id === conversation.id)).toHaveLength(3);
    expect(instance.controller.getSnapshot().persistence.lastFailure).toBeNull();
  });

  it("el conflicto de un id de mensaje se declara distinto y no escribe en la fila ajena", async () => {
    const store = new SharedStoreFake();
    const first = createInstance(store, sequence(["conv-1", "msg-1", "msg-2"]));
    first.controller.createConversation();
    await completeTurn(first);
    expect(store.messagesOf("conv-1")).toHaveLength(2);

    // Segunda conversación con ids de mensaje que ya existen (el mismo patrón
    // de contador, ahora a nivel de filas de mensaje).
    const second = createInstance(store, sequence(["conv-2", "msg-1", "msg-2"]));
    second.controller.createConversation();
    await drain();

    await expectRejectedCode(
      second.controller.sendMessage({ text: "intruso" }),
      "storageIdConflict",
    );
    // El append rechazado sí se intentó (el store lo negó), pero no hay un
    // segundo append ni progreso ni terminal sobre la fila ajena.
    expect(store.appendAttempts).toHaveLength(3);
    expect(store.appendAttempts.filter((attempt) => attempt.conversationId === "conv-2")).toHaveLength(1);
    expect(store.messagesOf("conv-1").map((message) => message.role)).toEqual([
      "user",
      "assistant",
    ]);
    expect(store.messagesOf("conv-2")).toHaveLength(0);
    expect(second.transport.sendInputs).toHaveLength(0);
    expect(second.controller.getSnapshot().persistence.lastFailure).toMatchObject({
      operation: "appendMessage",
      conversationId: "conv-2",
      error: { code: "messageIdAlreadyExists" },
    });
    // El conflicto es del mensaje repetido, no de la conversación nueva: con
    // ids frescos (la secuencia agotada emite ids propios) el envío sigue.
    await completeTurn(second, "req-c");
    expect(second.transport.sendInputs).toHaveLength(1);
    expect(store.messagesOf("conv-2").map((message) => message.role)).toEqual([
      "user",
      "assistant",
    ]);
  });

  it("sin fuente criptográfica se declara el fallo, sin tocar el almacén ni el motor", async () => {
    const store = new SharedStoreFake();
    const realCrypto = globalThis.crypto;
    // Sin `randomUUID` ni `getRandomValues` no hay manera segura de nombrar una
    // conversación. Prohibido degradar en silencio a un generador previsible.
    Object.defineProperty(globalThis, "crypto", {
      configurable: true,
      value: { randomUUID: undefined, getRandomValues: undefined },
    });
    let instance: Instance | null = null;
    try {
      // Construir el controlador NO puede fallar: el singleton del store nace
      // al cargar el módulo y la app debe poder arrancar para declarar el fallo.
      instance = createInstance(store);
      expect(instance.controller.getSnapshot().conversations).toHaveLength(0);

      expect(() => instance!.controller.createConversation()).toThrow(
        SecureRandomUnavailableError,
      );
      await drain();
      expect(instance.controller.getSnapshot().conversations).toHaveLength(0);
      // Sin id no hay fila ni turno: el almacén y el motor no recibieron nada.
      expect(store.createAttempts).toEqual([]);
      expect(store.appendAttempts).toEqual([]);
      expect(instance.transport.sendInputs).toHaveLength(0);
    } finally {
      Object.defineProperty(globalThis, "crypto", {
        configurable: true,
        writable: true,
        value: realCrypto,
      });
    }

    // El fallo no se cachea: con la fuente recuperada, la siguiente instancia
    // emite ids canónicos y puede trabajar.
    const recovered = createInstance(store);
    const fresh = recovered.controller.createConversation();
    await drain();
    expect(fresh.id).toMatch(CANONICAL_UUID_V4);
    expect(store.createAttempts).toEqual([fresh.id]);
  });

  it("un generador que repite un id dentro de la misma instancia se rechaza declarado", () => {
    const store = new SharedStoreFake();
    const instance = createInstance(store, sequence(["mismo-id", "mismo-id"]));
    instance.controller.createConversation();

    let caught: unknown;
    try {
      instance.controller.createConversation();
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(ConversationControllerError);
    expect((caught as ConversationControllerError).code).toBe("idCollision");
    expect(instance.controller.getSnapshot().conversations).toHaveLength(1);
    // Solo la primera conversación llegó al almacén: el duplicado local se
    // rechazó antes de intentar cualquier escritura.
    expect(store.createAttempts).toEqual(["mismo-id"]);
  });
});
