/**
 * Hidratación asíncrona de conversaciones persistidas (Fase 2.1E.3B.6.4-B, T3).
 *
 * Toda la suite es DETERMINISTA: el único sustituto del almacén real es el
 * puerto guionizado de abajo, que registra cada llamada (de lectura y de
 * escritura) y permite RETENER una respuesta hasta que la prueba decide
 * resolverla. Eso es justo lo que hay que poder reproducir: dos lecturas en
 * paralelo, un borrado mientras la consulta está en vuelo, una respuesta
 * tardía de una conversación que ya no existe.
 *
 * Garantías que fija esta suite:
 * - El listado se lee con `listConversations()` y NUNCA carga mensajes; la
 *   hidratación de mensajes es a demanda, una conversación por lectura.
 * - Una conversación listada y no leída (`idle`) NO es una conversación
 *   vacía; vacía es `empty`, confirmado por lectura.
 * - Un fallo de lectura jamás se convierte en historial vacío.
 * - Nada escribe en el almacén durante la hidratación (cero escrituras).
 * - Las respuestas tardías no seleccionan, no resucitan borradas y no
 *   sobrescriben cambios locales.
 * - Los estados no terminales quedan como candidatos de reconciliación (T4)
 *   y bloquean nuevos turnos; aquí no se repara, no se borra fila, no se
 *   llama a `finishMessage` ni se inventa un estado terminal.
 */

import { describe, expect, it } from "vitest";

import {
  ConversationController,
  ConversationControllerError,
  type ConversationSnapshot,
  type HistoryGate,
} from "../inferenceController";
import {
  ConversationHydrator,
  isHydrationUnavailableCode,
  type HydrationEntrySnapshot,
  type HydrationSnapshot,
} from "../storageHydration";
import {
  type ConversationRecordDto,
  type ConversationStoragePort,
  type ConversationSummaryDto,
  type ConversationWithMessagesDto,
  type MessageRecordDto,
  type NewConversationInputDto,
  type NewMessageInputDto,
  type MessageFinishInputDto,
  type MessageProgressInputDto,
  type StorageCommandErrorDto,
  type StorageStatusDto,
  type StoredMessageStatusDto,
  type StoredMessageRoleDto,
} from "../storage";
import { FakeTransport, deferred, flush, type Deferred } from "./inferenceTestKit";

/* ─────────────── Puerto falso guionizado ─────────────── */

type DeferredList = Deferred<ConversationSummaryDto[]>;
type DeferredGet = Deferred<ConversationWithMessagesDto | null>;

/**
 * Puerto de hidratación controlado: cada prueba scripting qué responde el
 * almacén y CUÁNDO. Las escrituras se registran y resuelven con verosimilitud
 * para que una escritura involuntaria sea visible (y fallable), nunca invisible.
 */
class ScriptedStorage implements ConversationStoragePort {
  listCalls = 0;
  readonly getCalls: string[] = [];
  /** Operaciones de ESCRITURA ejecutadas, en orden. La hidratación debe
   *  dejarlo SIEMPRE vacío. */
  readonly writes: string[] = [];
  readonly statusCalls: { count: number } = { count: 0 };

  private readonly listQueue: Array<() => Promise<ConversationSummaryDto[]>> = [];
  private readonly getQueue = new Map<string, Array<() => Promise<ConversationWithMessagesDto | null>>>();
  private readonly deleteQueue = new Map<string, Array<() => Promise<boolean>>>();
  /** Respuesta por defecto cuando una conversación no tiene guion: registro
   *  inexistente (`null`), nunca una respuesta inventada. */
  private defaultGet: () => Promise<ConversationWithMessagesDto | null> = () =>
    Promise.resolve(null);

  /* Guion */

  queueList(records: readonly ConversationSummaryDto[]): void {
    const copy = [...records];
    this.listQueue.push(() => Promise.resolve(copy));
  }

  failList(error: StorageCommandErrorDto): void {
    this.listQueue.push(() => Promise.reject(error));
  }

  holdList(): DeferredList {
    const held = deferred<ConversationSummaryDto[]>();
    this.listQueue.push(() => held.promise);
    return held;
  }

  queueGet(id: string, record: ConversationWithMessagesDto | null): void {
    this.pushGet(id, () => Promise.resolve(record));
  }

  failGet(id: string, error: StorageCommandErrorDto): void {
    this.pushGet(id, () => Promise.reject(error));
  }

  holdGet(id: string): DeferredGet {
    const held = deferred<ConversationWithMessagesDto | null>();
    this.pushGet(id, () => held.promise);
    return held;
  }

  /** Respuesta por defecto para cualquier id sin guion (reutilizable). */
  setDefaultGet(record: ConversationWithMessagesDto | null): void {
    this.defaultGet = () => Promise.resolve(record);
  }

  private pushGet(
    id: string,
    thunk: () => Promise<ConversationWithMessagesDto | null>,
  ): void {
    const queue = this.getQueue.get(id) ?? [];
    queue.push(thunk);
    this.getQueue.set(id, queue);
  }

  private nextGet(id: string): () => Promise<ConversationWithMessagesDto | null> {
    const queue = this.getQueue.get(id);
    if (queue !== undefined && queue.length > 0) return queue.shift()!;
    return this.defaultGet;
  }

  /* Puerto de lectura */

  status(): Promise<StorageStatusDto> {
    this.statusCalls.count += 1;
    return Promise.resolve({ available: true, schemaVersion: 1, error: null });
  }

  listConversations(): Promise<ConversationSummaryDto[]> {
    this.listCalls += 1;
    const thunk = this.listQueue.shift() ?? (() => Promise.resolve([]));
    return thunk();
  }

  getConversation(conversationId: string): Promise<ConversationWithMessagesDto | null> {
    this.getCalls.push(conversationId);
    return this.nextGet(conversationId)();
  }

  /* Puerto de escritura: registradas y resueltas con verosimilitud. */

  createConversation(input: NewConversationInputDto): Promise<ConversationRecordDto> {
    this.writes.push(`createConversation:${input.id}`);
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
    this.writes.push(`renameConversation:${conversationId}:${newTitle}`);
    return Promise.resolve(true);
  }

  deleteConversation(conversationId: string): Promise<boolean> {
    this.writes.push(`deleteConversation:${conversationId}`);
    const queue = this.deleteQueue.get(conversationId);
    if (queue !== undefined && queue.length > 0) return queue.shift()!();
    return Promise.resolve(true);
  }

  /** Borrado retenido: la prueba decide CUÁNDO confirma el almacén (el
   *  borrado queda pendiente de confirmación mientras el test lo pida). */
  holdDelete(conversationId: string): Deferred<boolean> {
    const held = deferred<boolean>();
    const queue = this.deleteQueue.get(conversationId) ?? [];
    queue.push(() => held.promise);
    this.deleteQueue.set(conversationId, queue);
    return held;
  }

  appendMessage(
    conversationId: string,
    input: NewMessageInputDto,
  ): Promise<MessageRecordDto> {
    this.writes.push(`appendMessage:${input.id}`);
    return Promise.resolve({
      ...input,
      conversationId,
      seq: 1,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
    });
  }

  saveProgress(messageId: string, _input: MessageProgressInputDto): Promise<MessageRecordDto> {
    this.writes.push(`saveProgress:${messageId}`);
    return Promise.resolve(row(messageId, messageId, 1, "assistant", "", "streaming"));
  }

  finishMessage(messageId: string, input: MessageFinishInputDto): Promise<MessageRecordDto> {
    this.writes.push(`finishMessage:${messageId}:${input.status}`);
    return Promise.resolve(row(messageId, messageId, 1, "assistant", input.content, input.status));
  }
}

/* ─────────────── Fixtures de almacén ─────────────── */

function storageError(code: string, message = `fallo ${code}`): StorageCommandErrorDto {
  return { code, message };
}

function summary(
  id: string,
  overrides: Partial<ConversationSummaryDto> = {},
): ConversationSummaryDto {
  return {
    id,
    title: `Historial ${id}`,
    createdAtMs: 1_000,
    updatedAtMs: 2_000,
    messageCount: 2,
    ...overrides,
  };
}

function row(
  id: string,
  conversationId: string,
  seq: number,
  role: StoredMessageRoleDto,
  content: string,
  status: StoredMessageStatusDto | null,
): MessageRecordDto {
  return {
    id,
    conversationId,
    seq,
    role,
    content,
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
  };
}

function userRow(conversationId: string, id: string, seq: number, content: string): MessageRecordDto {
  return row(id, conversationId, seq, "user", content, null);
}

function assistantRow(
  conversationId: string,
  id: string,
  seq: number,
  content: string,
  status: StoredMessageStatusDto | null = "completed",
): MessageRecordDto {
  return row(id, conversationId, seq, "assistant", content, status);
}

/** Registro completo tal como lo devuelve el puerto (`ConversationWithMessages`). */
function stored(
  id: string,
  messages: readonly MessageRecordDto[],
  overrides: Partial<ConversationRecordDto> = {},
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

/* ─────────────── Montaje ─────────────── */

interface Fixture {
  controller: ConversationController;
  hydrator: ConversationHydrator;
  storage: ScriptedStorage;
  transport: FakeTransport;
  /** Snapshot observable del hidratador (referencia actual). */
  hydration: () => HydrationSnapshot;
  /** Estado declarado de UNA conversación; `undefined` = este módulo jamás la
   *  vio (ni listada ni leída). Listada sin leer: `notHydrated`. */
  statusOf: (conversationId: string) => HydrationEntrySnapshot | undefined;
}

/** Secuencia determinista y finita; al agotarse emite ids propios y distintos. */
function ids(sequence: readonly string[]): () => string {
  let index = 0;
  return () => {
    const next = sequence[index];
    index += 1;
    return next ?? `local-${index}`;
  };
}

function createFixture(
  storage: ConversationStoragePort | null,
  idSequence: readonly string[] = [],
): Fixture {
  const scripted = storage instanceof ScriptedStorage ? storage : new ScriptedStorage();
  const transport = new FakeTransport();
  // El hidratador necesita el controlador y el controlador necesita la puerta
  // que solo el hidratador puede responder: el enlace se cierra en dos pasos,
  // nunca el controlador importa el módulo de hidratación.
  let hydrator: ConversationHydrator | null = null;
  const historyGate: HistoryGate = (conversationId) =>
    hydrator?.sendVerdict(conversationId) ?? null;
  // T0.I1: el contrato de construcción es una unión discriminada por
  // `storage`; el parámetro llega como `Port | null`, así que el fixture
  // estrecha el valor y construye en dos ramas. La puerta se cablea en
  // ambas: un hidratador sin puerto también declara
  // `historyStorageUnavailable` (lo verifica la prueba «sin persistencia»).
  const controller =
    storage === null
      ? new ConversationController({
          transport,
          profileId: "profile-a",
          idFactory: ids(idSequence),
          historyGate,
        })
      : new ConversationController({
          transport,
          profileId: "profile-a",
          storage,
          idFactory: ids(idSequence),
          historyGate,
        });
  hydrator = new ConversationHydrator({ controller, storage });
  const hydrated = hydrator;
  return {
    controller,
    hydrator: hydrated,
    storage: scripted,
    transport,
    hydration: () => hydrated.getSnapshot(),
    statusOf: (conversationId) => hydrated.getSnapshot().conversations.get(conversationId),
  };
}

async function expectRejectedCode(
  action: () => Promise<unknown>,
  code: string,
): Promise<void> {
  await expect(action()).rejects.toMatchObject({ code });
}

function conversationOf(snapshot: ConversationSnapshot, id: string) {
  return snapshot.conversations.find((conversation) => conversation.id === id) ?? null;
}

/** Dos entradas de listado, orden del almacén declarado (`updatedAtMs` desc). */
function twoSummaries(): ConversationSummaryDto[] {
  return [summary("conv-b", { updatedAtMs: 4_000 }), summary("conv-a", { updatedAtMs: 2_000 })];
}

/* ─────────────── Hidratación del listado ─────────────── */

describe("listado persistido (solo metadatos)", () => {
  it("leer el listado no carga ningún mensaje de ninguna conversación", async () => {
    const storage = new ScriptedStorage();
    storage.queueList(twoSummaries());
    const fx = createFixture(storage);

    await fx.hydrator.loadList();

    expect(fx.hydration().list.status).toBe("ready");
    expect(fx.hydration().list.entries.map((entry) => entry.id)).toEqual(["conv-b", "conv-a"]);
    // El contrato del listado: cero lecturas de contenido y cero escrituras.
    expect(fx.storage.getCalls).toEqual([]);
    expect(fx.storage.writes).toEqual([]);
    // Un resumen listado NO es una conversación: la historia sigue vacía.
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
  });

  it("conserva el orden, los ids, los títulos y las fechas declarados por el puerto", async () => {
    const storage = new ScriptedStorage();
    const entries = [
      summary("conv-z", { updatedAtMs: 9_000, createdAtMs: 100, title: "La más reciente" }),
      summary("conv-m", { updatedAtMs: 500, createdAtMs: 50, title: "La del medio" }),
      summary("conv-y", { updatedAtMs: 500, createdAtMs: 10, title: "Empate por fecha" }),
    ];
    storage.queueList(entries);
    const fx = createFixture(storage);

    await fx.hydrator.loadList();

    // Aquí no se reordena ni se filtra: el orden es del almacén.
    expect(fx.hydration().list.entries).toEqual(entries);
  });

  it("un listado leído vacío es un historial vacío confirmado, no un error", async () => {
    const storage = new ScriptedStorage();
    storage.queueList([]);
    const fx = createFixture(storage);

    await fx.hydrator.loadList();

    expect(fx.hydration().list.status).toBe("ready");
    expect(fx.hydration().list.entries).toEqual([]);
    expect(fx.hydration().list.error).toBeNull();
  });

  it("los estados del listado son observables: sin iniciar → cargando → disponible", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdList();
    const fx = createFixture(storage);
    const seen: string[] = [];
    fx.hydrator.subscribe(() => {
      seen.push(fx.hydration().list.status);
    });

    expect(fx.hydration().list.status).toBe("idle");
    const loading = fx.hydrator.loadList();
    expect(fx.hydration().list.status).toBe("loading");
    held.resolve(twoSummaries());
    await loading;

    expect(fx.hydration().list.status).toBe("ready");
    expect(seen).toEqual(["loading", "ready"]);
  });

  it("las lecturas simultáneas del listado consolidan en una sola lectura real", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdList();
    const fx = createFixture(storage);

    const first = fx.hydrator.loadList();
    const second = fx.hydrator.loadList();
    expect(storage.listCalls).toBe(1);
    held.resolve(twoSummaries());
    await Promise.all([first, second]);

    expect(storage.listCalls).toBe(1);
    expect(fx.hydration().list.entries).toHaveLength(2);
  });

  it("reloadList fuerza una relectura aunque ya estuviera disponible", async () => {
    const storage = new ScriptedStorage();
    storage.queueList(twoSummaries());
    storage.queueList([summary("conv-c")]);
    const fx = createFixture(storage);

    await fx.hydrator.loadList();
    await fx.hydrator.loadList(); // idempotente: no vuelve a leer
    expect(storage.listCalls).toBe(1);

    await fx.hydrator.reloadList();
    expect(storage.listCalls).toBe(2);
    expect(fx.hydration().list.entries.map((entry) => entry.id)).toEqual(["conv-c"]);
  });

  it("el reintento tras un error del listado es explícito y recupera el estado", async () => {
    const storage = new ScriptedStorage();
    storage.failList(storageError("ipcDisconnected", "el puente IPC se cayó"));
    const fx = createFixture(storage);

    await fx.hydrator.loadList();
    expect(fx.hydration().list.status).toBe("error");
    expect(fx.hydration().list.error?.code).toBe("ipcDisconnected");
    // Un fallo NUNCA es un historial vacío confirmado.
    expect(fx.hydration().list.status).not.toBe("ready");

    storage.queueList(twoSummaries());
    await fx.hydrator.loadList();
    expect(fx.hydration().list.status).toBe("ready");
    expect(fx.hydration().list.error).toBeNull();
    expect(fx.hydration().list.entries).toHaveLength(2);
  });

  it("un fallo posterior conserva el último listado leído: no lo convierte en vacío", async () => {
    const storage = new ScriptedStorage();
    storage.queueList(twoSummaries());
    storage.failList(storageError("ipcRejected", "el almacén rechazó la lectura"));
    const fx = createFixture(storage);

    await fx.hydrator.loadList();
    await fx.hydrator.reloadList();

    expect(fx.hydration().list.status).toBe("error");
    expect(fx.hydration().list.entries.map((entry) => entry.id)).toEqual(["conv-b", "conv-a"]);
    expect(fx.hydration().list.error?.code).toBe("ipcRejected");
  });

  it("sin puerto se declara persistencia no disponible, jamás un vacío fingido", async () => {
    const fx = createFixture(null);

    await fx.hydrator.loadList();

    expect(fx.hydration().list.status).toBe("unavailable");
    expect(fx.hydration().list.entries).toEqual([]);
    expect(fx.hydration().list.error?.code).toBe("storageUnavailable");
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("unavailable");
  });

  it("los códigos de almacén que niegan la disponibilidad se declaran como tales", async () => {
    const storage = new ScriptedStorage();
    storage.failList(storageError("incompatibleSchema", "la base necesita una migración"));
    const fx = createFixture(storage);

    await fx.hydrator.loadList();

    expect(fx.hydration().list.status).toBe("unavailable");
    expect(fx.hydration().list.error?.code).toBe("incompatibleSchema");
  });

  it("un duplicado del listado no duplica la identidad en pantalla", async () => {
    const storage = new ScriptedStorage();
    storage.queueList([summary("conv-a"), summary("conv-a"), summary("conv-b")]);
    const fx = createFixture(storage);

    await fx.hydrator.loadList();

    expect(fx.hydration().list.entries.map((entry) => entry.id)).toEqual(["conv-a", "conv-b"]);
  });

  it("el listado se publica con referencia estable y cambia solo al emitir", async () => {
    const storage = new ScriptedStorage();
    storage.queueList(twoSummaries());
    const fx = createFixture(storage);
    const before = fx.hydration();

    await fx.hydrator.loadList();

    expect(fx.hydration()).not.toBe(before);
    const settled = fx.hydration();
    expect(fx.hydration()).toBe(settled); // sin cambios: misma referencia
  });

  it("tras liberar el hidratador ninguna lectura publica nada", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdList();
    const fx = createFixture(storage);
    const loading = fx.hydrator.loadList();
    expect(fx.hydration().list.status).toBe("loading");

    fx.hydrator.dispose();
    held.resolve(twoSummaries());
    await loading;

    // Ninguna publicación tras `dispose()`: el estado queda donde estaba.
    expect(fx.hydration().list.status).toBe("loading");
    expect(fx.hydration().list.entries).toEqual([]);
    expect(fx.hydrator.disposed).toBe(true);
    await expectRejectedCode(() => fx.hydrator.loadList(), "disposed");
    await expectRejectedCode(() => fx.hydrator.loadConversation("conv-a"), "disposed");
    await expectRejectedCode(() => fx.hydrator.reloadList(), "disposed");
    expect(storage.listCalls).toBe(1);
  });
});

/* ─────────────── Hidratación individual (a demanda) ─────────────── */

describe("hidratación de UNA conversación bajo demanda", () => {
  it("leer una conversación trae sus mensajes y no lee ninguna otra", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        userRow("conv-a", "msg-u1", 1, "primera pregunta"),
        assistantRow("conv-a", "msg-a1", 2, "primera respuesta"),
        userRow("conv-a", "msg-u2", 3, "segunda pregunta"),
      ]),
    );
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");

    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.statusOf("conv-a")?.messageCount).toBe(3);
    // Solo se leyó la conversación pedida: nada de mensajes ajenos.
    expect(fx.storage.getCalls).toEqual(["conv-a"]);
    expect(fx.storage.writes).toEqual([]);
    const conversation = conversationOf(fx.controller.getSnapshot(), "conv-a");
    expect(conversation).not.toBeNull();
    expect(conversation?.messages.map((message) => message.id)).toEqual([
      "msg-u1",
      "msg-a1",
      "msg-u2",
    ]);
    // La fila existe en el almacén: la creación está confirmada POR LECTURA.
    expect(conversation?.persisted).toBe(true);
    expect(conversation?.title).toBe("Título persistido conv-a");
    // Y los metadatos del almacén no se pierden en el mapeo.
    expect(conversation?.system).toBe("sistema persistido");
  });

  it("los mensajes llegan en el orden seq declarado, aunque el puerto mezcle", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        assistantRow("conv-a", "msg-a2", 4, "segunda"),
        userRow("conv-a", "msg-u1", 1, "primera"),
        assistantRow("conv-a", "msg-a1", 2, "primera"),
        userRow("conv-a", "msg-u2", 3, "segunda"),
      ]),
    );
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");

    // El orden lo decide el `seq`, no el orden de llegada del puerto.
    expect(
      conversationOf(fx.controller.getSnapshot(), "conv-a")?.messages.map((m) => m.id),
    ).toEqual(["msg-u1", "msg-a1", "msg-u2", "msg-a2"]);
  });

  it("una conversación leída vacía es `empty` y NO se confunde con no leída", async () => {
    const storage = new ScriptedStorage();
    storage.queueList([summary("conv-vacia"), summary("conv-sin-leer")]);
    storage.queueGet("conv-vacia", stored("conv-vacia", []));
    const fx = createFixture(storage);
    await fx.hydrator.loadList();

    await fx.hydrator.loadConversation("conv-vacia");

    const leída = fx.statusOf("conv-vacia");
    expect(leída?.status).toBe("empty");
    expect(leída?.messageCount).toBe(0);
    // Listada pero nunca leída: `notHydrated`. El contrato cambia aquí de
    // forma justificada (2.1E.3B.6.4-B.1): antes la fila quedaba simplemente
    // ausente del mapa, indistinguible de un id que nadie vio jamás. La
    // intención de la prueba se conserva —los tres casos siguen siendo
    // distintos— con un estado explícito: `empty` (leída y vacía) ≠
    // `notHydrated` (listada sin leer) ≠ ausencia del mapa (nunca listada).
    expect(fx.statusOf("conv-sin-leer")?.status).toBe("notHydrated");
    expect(fx.statusOf("conv-sin-leer")?.messageCount).toBe(0);
    expect(fx.statusOf("nunca-vista-en-absoluto")).toBeUndefined();
    // Una conversación vacía admitida SÍ entra a la historia viva.
    expect(conversationOf(fx.controller.getSnapshot(), "conv-vacia")).not.toBeNull();
    // Y es utilizable; una no leída, no.
    expect(fx.hydrator.isConversationUsable("conv-vacia")).toBe(true);
    expect(fx.hydrator.isConversationUsable("conv-sin-leer")).toBe(false);
    expect(fx.storage.writes).toEqual([]);
  });

  it("los estados por conversación son observables: idle → loading → ready", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdGet("conv-a");
    const fx = createFixture(storage);
    const seen: Array<string | undefined> = [];
    fx.hydrator.subscribe(() => {
      seen.push(fx.statusOf("conv-a")?.status);
    });

    expect(fx.statusOf("conv-a")).toBeUndefined(); // nunca leída: nada declarado
    const loading = fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("loading");
    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await loading;

    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(seen).toEqual(["loading", "ready"]);
  });

  it("una hidratación repetida no duplica conversación ni mensajes ni vuelve a leer", async () => {
    const storage = new ScriptedStorage();
    const record = stored("conv-a", [
      userRow("conv-a", "msg-u1", 1, "hola"),
      assistantRow("conv-a", "msg-a1", 2, "adiós"),
    ]);
    storage.queueGet("conv-a", record);
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");
    await fx.hydrator.loadConversation("conv-a");
    await fx.hydrator.loadConversation("conv-a");

    expect(fx.storage.getCalls).toEqual(["conv-a"]); // UNA sola lectura real
    const conversation = conversationOf(fx.controller.getSnapshot(), "conv-a");
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);
    expect(conversation?.messages).toHaveLength(2);
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
  });

  it("las lecturas simultáneas de una conversación consolidan en una real", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdGet("conv-a");
    const fx = createFixture(storage);

    const first = fx.hydrator.loadConversation("conv-a");
    const second = fx.hydrator.loadConversation("conv-a");
    expect(storage.getCalls).toEqual(["conv-a"]);
    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await Promise.all([first, second]);

    expect(storage.getCalls).toEqual(["conv-a"]);
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(conversationOf(fx.controller.getSnapshot(), "conv-a")?.messages).toHaveLength(1);
  });

  it("el registro ausente se declara `missing`, nunca una conversación vacía", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-fantasma", null);
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-fantasma");

    expect(fx.statusOf("conv-fantasma")?.status).toBe("missing");
    expect(fx.statusOf("conv-fantasma")?.messageCount).toBe(0);
    // No se creó una conversación sustituta en la historia.
    expect(conversationOf(fx.controller.getSnapshot(), "conv-fantasma")).toBeNull();
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.storage.writes).toEqual([]);
  });

  it("un fallo de lectura se declara `error` y el reintento explícito recupera", async () => {
    const storage = new ScriptedStorage();
    storage.failGet("conv-a", storageError("ipcRejected", "el almacén rechazó la lectura"));
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("error");
    expect(fx.statusOf("conv-a")?.error?.code).toBe("ipcRejected");
    expect(conversationOf(fx.controller.getSnapshot(), "conv-a")).toBeNull();

    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await fx.hydrator.loadConversation("conv-a"); // `error` relea: reintento explícito

    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.statusOf("conv-a")?.error).toBeNull();
    expect(conversationOf(fx.controller.getSnapshot(), "conv-a")?.messages).toHaveLength(1);
  });

  it("sin puerto la conversación se declara `unavailable`, jamás vacía", async () => {
    const fx = createFixture(null);

    await fx.hydrator.loadConversation("conv-a");

    expect(fx.statusOf("conv-a")?.status).toBe("unavailable");
    expect(fx.statusOf("conv-a")?.error?.code).toBe("storageUnavailable");
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
  });

  it("otra instancia dueña de la base se declara `unavailable`, no un fallo cualquiera", async () => {
    // Decisión 45: `storageOccupied` y `storageLockUnavailable` significan que
    // esta instancia NO abrió la base. Declararlos `error` invitaría a reintentar
    // a ciegas; son persistencia no disponible, como la base ilegible.
    const storage = new ScriptedStorage();
    storage.failGet("conv-a", storageError("storageOccupied", "otra instancia tiene la base"));
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");

    expect(fx.statusOf("conv-a")?.status).toBe("unavailable");
    expect(fx.statusOf("conv-a")?.error?.code).toBe("storageOccupied");
    // Nada en la historia: sin lectura no hay conversación que fingir.
    expect(conversationOf(fx.controller.getSnapshot(), "conv-a")).toBeNull();
    expect(fx.storage.writes).toEqual([]);

    expect(isHydrationUnavailableCode("storageOccupied")).toBe(true);
    expect(isHydrationUnavailableCode("storageLockUnavailable")).toBe(true);
  });

  it("reloadConversation relea un terminal y la fila recuperada se admite", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", null);
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("missing");
    expect(fx.controller.getSnapshot().conversations).toEqual([]);

    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "apareció")]));
    await fx.hydrator.reloadConversation("conv-a");

    expect(storage.getCalls).toEqual(["conv-a", "conv-a"]);
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.statusOf("conv-a")?.messageCount).toBe(1);
    expect(conversationOf(fx.controller.getSnapshot(), "conv-a")?.messages).toHaveLength(1);
    expect(fx.storage.writes).toEqual([]);
  });

  it("releer una conversación ya admitida no duplica ni sobreescribe lo local", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("ready");

    // Cambio local confirmado y relectura: la fila del almacén no vuelve a
    // entrar (no duplica) y lo local manda. Fusionar cambios externos de una
    // conversación ya cargada NO es T3: es reconciliación (T4).
    fx.controller.renameConversation("conv-a", "Renombrada aquí");
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await fx.hydrator.reloadConversation("conv-a");

    expect(storage.getCalls).toEqual(["conv-a", "conv-a"]);
    const conversation = conversationOf(fx.controller.getSnapshot(), "conv-a");
    expect(conversation?.title).toBe("Renombrada aquí");
    expect(conversation?.messages).toHaveLength(1);
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.statusOf("conv-a")?.messageCount).toBe(1);
  });

  it("la admisión obligatoria rechaza un id discordante y nada entra a la historia", async () => {
    const storage = new ScriptedStorage();
    // El almacén responde con OTRA conversación a la pedida: admitirla
    // mezclaría dos historiales distintos.
    storage.queueGet("conv-a", stored("conv-otra", [userRow("conv-otra", "msg-x", 1, "ajeno")]));
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");

    const entry = fx.statusOf("conv-a");
    expect(entry?.status).toBe("rejected");
    expect(entry?.defects.map((defect) => defect.code)).toEqual(["conversationIdMismatch"]);
    // Ninguna fila del registro rechazado entró a la historia operativa.
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.transport.sendInputs).toEqual([]);
    // Y el rechazo no toca, borra ni repara la fila del almacén.
    expect(fx.storage.writes).toEqual([]);
  });

  it("la admisión rechaza una fila de usuario con estado (viola la regla del store)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet(
      "conv-a",
      stored("conv-a", [row("msg-u1", "conv-a", 1, "user", "hola", "completed")]),
    );
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");

    expect(fx.statusOf("conv-a")?.status).toBe("rejected");
    expect(fx.statusOf("conv-a")?.defects.map((d) => d.code)).toEqual(["userWithStatus"]);
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.storage.writes).toEqual([]);
  });

  it("las anomalías tolerables se declaran pero no impiden operar (orden corregido)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        assistantRow("conv-a", "msg-a1", 2, "respuesta"),
        userRow("conv-a", "msg-u1", 1, "pregunta"),
      ]),
    );
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a");

    // Orden corregido por `seq` y conversación admitida igualmente.
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(
      conversationOf(fx.controller.getSnapshot(), "conv-a")?.messages.map((m) => m.id),
    ).toEqual(["msg-u1", "msg-a1"]);
  });

  it("un asistente interrumpido NO entra: queda como candidato de reconciliación", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        userRow("conv-a", "msg-u1", 1, "pregunta"),
        assistantRow("conv-a", "msg-a-interrumpido", 2, "mitad", "streaming"),
      ]),
    );
    // El generador local va a proponer justo una identidad del histórico:
    // tiene que declararse colisión, no reemitirla.
    const fx = createFixture(storage, ["conv-a"]);

    await fx.hydrator.loadConversation("conv-a");

    const entry = fx.statusOf("conv-a");
    expect(entry?.status).toBe("needsReconciliation");
    // Los ids quedan DECLARADOS aquí (no inventados ni borrados) para T4.
    expect(entry?.needsReconciliation).toEqual(["msg-a-interrumpido"]);
    expect(entry?.messageCount).toBe(2);
    // La conversación no entra a la historia: presentarla fingiría un turno vivo.
    expect(conversationOf(fx.controller.getSnapshot(), "conv-a")).toBeNull();
    // Ninguna inferencia se reactivó ni se cerró por nuestra cuenta: cero
    // escrituras (no `finishMessage`, no reparación, no borrado de fila).
    expect(fx.storage.writes).toEqual([]);
    expect(fx.transport.sendInputs).toEqual([]);
    expect(fx.controller.getSnapshot().activeRequestId).toBeNull();
    // La identidad recuperada queda protegida: el generador propio no puede
    // volver a emitirla (se declara `idCollision`, jamás se regenera).
    let collisionCode: string | null = null;
    try {
      fx.controller.createConversation();
    } catch (error) {
      expect(error).toBeInstanceOf(ConversationControllerError);
      collisionCode = (error as ConversationControllerError).code;
    }
    expect(collisionCode).toBe("idCollision");
  });

  it("la colisión con una conversación local se declara y lo local manda", async () => {
    const storage = new ScriptedStorage();
    // La misma identidad ya la usa una conversación local de esta instancia.
    storage.queueGet("conv-local", stored("conv-local", [userRow("conv-local", "msg-h", 1, "hist")]));
    const fx = createFixture(storage, ["conv-local"]);
    fx.controller.createConversation({ title: "Título local" });
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);

    await fx.hydrator.loadConversation("conv-local");

    const entry = fx.statusOf("conv-local");
    expect(entry?.status).toBe("error");
    expect(entry?.error?.code).toBe("hydrationIdentityConflict");
    // La fila histórica NO sustituyó a la local: el título y el origen siguen.
    const conversation = conversationOf(fx.controller.getSnapshot(), "conv-local");
    expect(conversation?.title).toBe("Título local");
    expect(conversation?.messages).toHaveLength(0);
    // La hidratación no escribió nada (el `create` es del turno local previo).
    expect(fx.storage.writes).toEqual(["createConversation:conv-local"]);
  });

  it("la colisión con un id de MENSAJE local se declara y no se aplica", async () => {
    const storage = new ScriptedStorage();
    const fx = createFixture(storage, ["conv-local", "msg-shared", "asst-1"]);
    fx.controller.createConversation({ title: "Local" });
    // Turno local: el usuario nace con el id `msg-shared` (emitido por esta
    // instancia) y queda en la historia con el contenido local.
    const sending = fx.controller.sendMessage({
      conversationId: "conv-local",
      text: "escrito aquí",
    });
    await flush();
    fx.transport.resolveSend("req-local");
    await sending;
    expect(fx.storage.writes).toEqual([
      "createConversation:conv-local",
      "appendMessage:msg-shared",
      "appendMessage:asst-1",
      // El título derivado del primer mensaje diverge: el controlador lo
      // propaga. Escribió el controlador en el turno local, no la hidratación.
      "renameConversation:conv-local:escrito aquí",
    ]);
    // El almacén responde por OTRA conversación que reutiliza ese id de mensaje.
    storage.queueGet(
      "conv-hist",
      stored("conv-hist", [userRow("conv-hist", "msg-shared", 1, "escrito en el almacén")]),
    );
    const writesBeforeHydration = [...fx.storage.writes];

    await fx.hydrator.loadConversation("conv-hist");

    const entry = fx.statusOf("conv-hist");
    expect(entry?.status).toBe("error");
    expect(entry?.error?.code).toBe("hydrationIdentityConflict");
    // La fila histórica no entró ni tocó la conversación local.
    expect(conversationOf(fx.controller.getSnapshot(), "conv-hist")).toBeNull();
    const local = conversationOf(fx.controller.getSnapshot(), "conv-local");
    expect(local?.messages[0]).toMatchObject({ id: "msg-shared", content: "escrito aquí" });
    // La hidratación no añadió ni una escritura.
    expect(fx.storage.writes).toEqual(writesBeforeHydration);
  });
});

/* ─────────────── Concurrencia, selección y ciclo de vida ─────────────── */

describe("respuestas tardías, selección y desmontaje", () => {
  it("ninguna consulta automática del listado lee los mensajes de todas", async () => {
    const storage = new ScriptedStorage();
    storage.queueList([summary("conv-a"), summary("conv-b"), summary("conv-c")]);
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "solo A")]));
    const fx = createFixture(storage);

    await fx.hydrator.loadList();
    await fx.hydrator.loadConversation("conv-a");

    // Tres listadas, UNA lectura de contenido: la del id pedido. Las otras dos
    // quedan DECLARADAS `notHydrated` (listada sin leer), no una conversación
    // inventada ni un vacío fingido (2.1E.3B.6.4-B.1).
    expect(fx.hydration().list.entries).toHaveLength(3);
    expect(fx.storage.getCalls).toEqual(["conv-a"]);
    expect(fx.controller.getSnapshot().conversations.map((c) => c.id)).toEqual(["conv-a"]);
    expect(fx.statusOf("conv-b")?.status).toBe("notHydrated");
    expect(fx.statusOf("conv-c")?.status).toBe("notHydrated");
  });

  it("cargar con activación selecciona la conversación hidratada", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);

    await fx.hydrator.loadConversation("conv-a", { activate: true });

    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
  });

  it("una respuesta tardía no cambia la conversación que el usuario eligió", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdGet("conv-a");
    const fx = createFixture(storage);
    const loading = fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.statusOf("conv-a")?.status).toBe("loading");

    // Mientras se lee A, el usuario crea y selecciona otra conversación.
    const local = fx.controller.createConversation({ title: "La del usuario" });
    expect(fx.controller.getSnapshot().activeConversationId).toBe(local.id);

    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await loading;

    // A se hidrató, pero la selección del usuario no se desplaza.
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.controller.getSnapshot().activeConversationId).toBe(local.id);

    // Una activación explícita posterior sí la selecciona, sin nueva lectura.
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-a");
    expect(fx.storage.getCalls).toEqual(["conv-a"]); // una sola lectura real
  });

  it("una respuesta tardía no resucita una conversación borrada durante la lectura", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.controller.hasConversation("conv-a")).toBe(true);

    // Relectura en vuelo y borrado local antes de que responda.
    const held = storage.holdGet("conv-a");
    const reloading = fx.hydrator.reloadConversation("conv-a");
    fx.controller.deleteConversation("conv-a");
    expect(fx.controller.hasConversation("conv-a")).toBe(false);
    // La hidratación queda invalidada a `idle` (puede volver a leerse).
    expect(fx.statusOf("conv-a")?.status).toBe("idle");

    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await reloading;

    // La respuesta tardía se descartó: nada volvió a la historia.
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.controller.getSnapshot().activeConversationId).toBeNull();
    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    // La única escritura es el borrado pedido por el usuario.
    expect(fx.storage.writes).toEqual(["deleteConversation:conv-a"]);
  });

  it("una lectura antigua no sobrescribe los cambios locales posteriores", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    // Cambio local confirmado en memoria (y en el almacén, por el controlador).
    fx.controller.renameConversation("conv-a", "Renombrada aquí");
    // El almacén responde con el TÍTULO ANTIGUO (lectura anterior al rename).
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await fx.hydrator.reloadConversation("conv-a");

    const conversation = conversationOf(fx.controller.getSnapshot(), "conv-a");
    expect(conversation?.title).toBe("Renombrada aquí");
    expect(conversation?.messages).toHaveLength(1);
    // La conversación ya estaba en la historia: no se duplicó nada.
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
  });

  it("tras liberar el hidratador una respuesta tardía no publica ni admite", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdGet("conv-a");
    const fx = createFixture(storage);
    const loading = fx.hydrator.loadConversation("conv-a", { activate: true });
    const snapshotBefore = fx.hydration();

    fx.hydrator.dispose();
    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await loading;

    // Cero admisiones y cero publicaciones: la historia sigue vacía.
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.controller.getSnapshot().activeConversationId).toBeNull();
    expect(fx.hydration()).toBe(snapshotBefore);
    expect(fx.statusOf("conv-a")?.status).toBe("loading"); // como al liberar
    expect(fx.storage.writes).toEqual([]);
  });

  it("la suscripción puede darse de baja y volver: el hidratador sigue vivo", async () => {
    const storage = new ScriptedStorage();
    storage.queueList(twoSummaries());
    const fx = createFixture(storage);
    let emissions = 0;
    const unsubscribeFirst = fx.hydrator.subscribe(() => {
      emissions += 1;
    });
    unsubscribeFirst();
    const unsubscribeSecond = fx.hydrator.subscribe(() => {
      emissions += 1;
    });

    await fx.hydrator.loadList();
    // Dos emisiones: `loading` y `ready`. La baja no recibe ninguna.
    expect(emissions).toBe(2);
    unsubscribeSecond();
    await fx.hydrator.reloadList();
    expect(emissions).toBe(2); // tras la baja, ni una más

    // Y la baja no rompió nada: el estado sigue observable.
    expect(fx.hydration().list.status).toBe("ready");
  });
});

/* ─────────────── Puerta de utilidad de la historia (bloquea turnos) ─────────────── */

describe("envío de un nuevo turno según el estado de recuperación", () => {
  it("una conversación hidratada admite un turno nuevo con su historia", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        userRow("conv-a", "msg-u1", 1, "pregunta histórica"),
        assistantRow("conv-a", "msg-a1", 2, "respuesta histórica"),
      ]),
    );
    const fx = createFixture(storage, ["msg-new-user", "msg-new-assistant"]);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    const sending = fx.controller.sendMessage({ conversationId: "conv-a", text: "nuevo turno" });
    await flush();
    fx.transport.resolveSend("req-nuevo");
    await sending;

    // El turno nuevo vive solo del motor: no hay inferencia histórica reactivada.
    expect(fx.transport.sendInputs).toHaveLength(1);
    const conversation = conversationOf(fx.controller.getSnapshot(), "conv-a");
    expect(conversation?.messages.map((message) => message.id)).toEqual([
      "msg-u1",
      "msg-a1",
      "msg-new-user",
      "msg-new-assistant",
    ]);
    // El historial enviado lleva lo leído + lo nuevo, sin duplicados.
    expect(fx.transport.sendInputs[0]?.messages).toMatchObject([
      { role: "system", content: "sistema persistido" },
      { role: "user", content: "pregunta histórica" },
      { role: "assistant", content: "respuesta histórica" },
      { role: "user", content: "nuevo turno" },
    ]);
  });

  it("una conversación admitida vacía también admite un turno (es `empty`, no falta)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", []));
    const fx = createFixture(storage, ["msg-new-user", "msg-new-assistant"]);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    const sending = fx.controller.sendMessage({ conversationId: "conv-a", text: "primera vez" });
    await flush();
    fx.transport.resolveSend("req-nuevo");
    await sending;

    expect(fx.transport.sendInputs).toHaveLength(1);
    expect(fx.statusOf("conv-a")?.status).toBe("empty");
  });

  it("una conversación local sin hidratar NO la bloquea el hidratador", async () => {
    const storage = new ScriptedStorage();
    storage.queueList([summary("conv-hist")]);
    const fx = createFixture(storage, ["conv-local", "msg-u", "msg-a"]);
    await fx.hydrator.loadList();
    const local = fx.controller.createConversation({ title: "Local" });

    // Sin entrada en el hidratador: este módulo no opina (no sabe nada de ella).
    expect(fx.hydrator.sendVerdict(local.id)).toBeNull();

    const sending = fx.controller.sendMessage({ conversationId: local.id, text: "hola" });
    await flush();
    fx.transport.resolveSend("req-local");
    await sending;
    expect(fx.transport.sendInputs).toHaveLength(1);
  });

  it("mientras la lectura está en curso el envío se bloquea (historyLoading)", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdGet("conv-a");
    const fx = createFixture(storage);
    const loading = fx.hydrator.loadConversation("conv-a", { activate: true });

    await expectRejectedCode(
      () => fx.controller.sendMessage({ conversationId: "conv-a", text: "apuro" }),
      "historyLoading",
    );
    expect(fx.transport.sendInputs).toEqual([]);
    expect(fx.storage.writes).toEqual([]);

    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await loading;
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
  });

  it("el registro ausente bloquea el envío (historyRecordMissing)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", null);
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    await expectRejectedCode(
      () => fx.controller.sendMessage({ conversationId: "conv-a", text: "texto" }),
      "historyRecordMissing",
    );
    expect(fx.storage.writes).toEqual([]);
  });

  it("un rechazo de admisión bloquea el envío (historyRejected)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-otra", []));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    await expectRejectedCode(
      () => fx.controller.sendMessage({ conversationId: "conv-a", text: "texto" }),
      "historyRejected",
    );
    expect(fx.storage.writes).toEqual([]);
  });

  it("los candidatos de reconciliación bloquean nuevos turnos (historyNeedsReconciliation)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        userRow("conv-a", "msg-u1", 1, "pregunta"),
        assistantRow("conv-a", "msg-a-int", 2, "mitad", "streaming"),
      ]),
    );
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    await expectRejectedCode(
      () => fx.controller.sendMessage({ conversationId: "conv-a", text: "otro turno" }),
      "historyNeedsReconciliation",
    );
    // Nada de aquí repara ni inventa desenlaces: cero escrituras y cero motor.
    expect(fx.storage.writes).toEqual([]);
    expect(fx.transport.sendInputs).toEqual([]);
    expect(fx.statusOf("conv-a")?.needsReconciliation).toEqual(["msg-a-int"]);
  });

  it("la última lectura fallida bloquea el envío hasta reintentar (historyReadFailed)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.statusOf("conv-a")?.status).toBe("ready");

    // Relectura que falla: la conversación sigue en la historia, pero su
    // estado de recuperación ya NO es fiable y no se escribe sobre ella.
    storage.failGet("conv-a", storageError("ipcRejected", "lectura caída"));
    await fx.hydrator.reloadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("error");

    await expectRejectedCode(
      () => fx.controller.sendMessage({ conversationId: "conv-a", text: "texto" }),
      "historyReadFailed",
    );

    // El reintento explícito la devuelve a utilizable y el envío se desbloquea.
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await fx.hydrator.reloadConversation("conv-a");
    expect(fx.hydrator.isConversationUsable("conv-a")).toBe(true);
    expect(fx.hydrator.sendVerdict("conv-a")).toBeNull();
  });

  it("sin persistencia el envío sobre una histórica queda bloqueado (historyStorageUnavailable)", async () => {
    const fx = createFixture(null);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    await expectRejectedCode(
      () => fx.controller.sendMessage({ conversationId: "conv-a", text: "texto" }),
      "historyStorageUnavailable",
    );
    expect(fx.statusOf("conv-a")?.status).toBe("unavailable");
  });

  it("una conversación invalidada por borrado vuelve a no ser utilizable (historyNotHydrated)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.hydrator.isConversationUsable("conv-a")).toBe(true);

    fx.controller.deleteConversation("conv-a");

    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    expect(fx.hydrator.isConversationUsable("conv-a")).toBe(false);
    // Invalidada: la entrada sigue declarada (`idle`) y bloquea, para que un
    // id reciclado no vuelva a escribir sobre una historia ya no leída.
    expect(fx.hydrator.sendVerdict("conv-a")).toMatchObject({ code: "historyNotHydrated" });
  });

});

/* ─────────────────────── Pureza de la hidratación ─────────────────────── */

describe("la hidratación es estrictamente de solo lectura", () => {
  it("toda una sesión de hidratación es de solo lectura: cero escrituras", async () => {
    const storage = new ScriptedStorage();
    storage.queueList([summary("conv-a"), summary("conv-b"), summary("conv-c")]);
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    storage.queueGet("conv-b", stored("conv-b", []));
    storage.failGet("conv-c", storageError("ipcRejected", "lectura caída"));
    const fx = createFixture(storage);

    await fx.hydrator.loadList();
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    await fx.hydrator.loadConversation("conv-b", { activate: true });
    await fx.hydrator.loadConversation("conv-c", { activate: true });
    expect(fx.statusOf("conv-c")?.status).toBe("error");
    // El reintento releye y recupera (sobre `error` sí se relee).
    storage.queueGet("conv-c", stored("conv-c", [userRow("conv-c", "msg-u9", 1, "por fin")]));
    await fx.hydrator.loadConversation("conv-c");
    // Relectura forzada de una ya admitida: lectura real, cero duplicados.
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await fx.hydrator.reloadConversation("conv-a");
    await fx.hydrator.reloadList();

    // El hidratador no escribe, no crea filas, no repara y ni siquiera sondea
    // el estado del almacén: solo lee lo pedido.
    expect(fx.storage.writes).toEqual([]);
    expect(fx.storage.statusCalls.count).toBe(0);
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.statusOf("conv-b")?.status).toBe("empty");
    expect(fx.statusOf("conv-c")?.status).toBe("ready");
    // Lo leído y vacío se distingue de lo leído con contenido, y ambos de lo
    // nunca leído: `conv-...` fuera de esta prueba sigue sin entrada declarada.
    expect(fx.statusOf("conv-d")).toBeUndefined();
  });
});

/* ═══════════════════════════════════════════════════════════════════════
 * Revisión 2.1E.3B.6.4-B.1 — Robustez de la hidratación.
 *
 * Reproducen defectos señalados por la revisión independiente y fijan el
 * contrato corregido:
 * - A: propiedad de identificadores históricos (la re-admisión de los mismos
 *   mensajes de la MISMA conversación histórica no es una colisión).
 * - B: la comprobación del epoch de vida abarca TODOS los desenlaces de una
 *   lectura tardía (missing/rejected/error/needsReconciliation/registro de
 *   identidades/activación), incluido el borrado pendiente de confirmación.
 * - C: la activación de una lectura consolidada depende de la INTENCIÓN
 *   vigente, no del flag capturado al iniciar la primera consulta.
 * - D: una conversación listada pero no cargada se declara `notHydrated`
 *   (antes: ausencia del mapa, indistinguible de un id nunca visto).
 * - E: el registro en vuelo se publica ANTES del estado observable (ninguna
 *   llamada reentrante desde un suscriptor duplica la consulta) y el título
 *   confirmado por lectura no se renombra dos veces.
 * ═══════════════════════════════════════════════════════════════════════ */

describe("A. propiedad de identificadores históricos", () => {
  it("la relectura del MISMO mensaje ahora terminal admite la conversación retenida (contrato simulado de T4)", async () => {
    const storage = new ScriptedStorage();
    // El generador de esta sesión va a proponer `conv-a`: si la conversación
    // histórica quedó debidamente reservada, el create debe declarar colisión.
    const fx = createFixture(storage, ["conv-a"]);
    // Primera lectura: asistente interrumpido → conversación retenida (T4).
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        userRow("conv-a", "msg-u1", 1, "pregunta"),
        assistantRow("conv-a", "msg-a1", 2, "a medias", "streaming"),
      ]),
    );
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("needsReconciliation");

    // El almacén devuelve ahora el MISMO mensaje en estado terminal. Esto
    // simula únicamente el contrato futuro de T4 (la reconciliación resuelta
    // fuera de esta capa): la misma conversación, los mismos ids de mensaje.
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        userRow("conv-a", "msg-u1", 1, "pregunta"),
        assistantRow("conv-a", "msg-a1", 2, "a medias", "completed"),
      ]),
    );
    await fx.hydrator.reloadConversation("conv-a");

    // La admisión debe succeeding sin falsos conflictos de identidad: los
    // mensajes reservados por esta misma conversación le pertenecen.
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.statusOf("conv-a")?.messageCount).toBe(2);
    expect(
      conversationOf(fx.controller.getSnapshot(), "conv-a")?.messages.map((m) => m.id),
    ).toEqual(["msg-u1", "msg-a1"]);
    // Una sola conversación en la historia: nada duplicado ni rescatado.
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);
    // La hidratación sigue siendo de solo lectura.
    expect(fx.storage.writes).toEqual([]);
    // Y las identidades del histórico NO se liberan: dentro de la misma sesión
    // el generador propio sigue declarando colisión sobre ellas.
    expect(() => fx.controller.createConversation()).toThrowError(
      ConversationControllerError,
    );
  });

  it("una fila retenida que desaparece del almacén se declara `missing` y sigue siendo identidad propia", async () => {
    const storage = new ScriptedStorage();
    const fx = createFixture(storage, ["conv-a"]);
    // conv-a queda RETENIDA: su id y el de su mensaje quedan reservados.
    storage.queueGet(
      "conv-a",
      stored("conv-a", [assistantRow("conv-a", "msg-a1", 1, "a medias", "streaming")]),
    );
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("needsReconciliation");

    // El almacén ya no tiene la fila (borrada fuera de la app).
    storage.queueGet("conv-a", null);
    await fx.hydrator.reloadConversation("conv-a");

    // Se declara ausente, pero la identidad NO se libera: fue una fila que
    // esta instancia leyó y declaró, y liberarla permitiría emitir un id
    // que el almacén podría tener registrado en otra forma.
    expect(fx.statusOf("conv-a")?.status).toBe("missing");
    expect(fx.hydrator.sendVerdict("conv-a")).toMatchObject({ code: "historyRecordMissing" });
    expect(() => fx.controller.createConversation()).toThrowError(ConversationControllerError);
  });

  it("una identidad de mensaje reservada por otra conversación es una colisión real: se declara y no entra", async () => {
    const storage = new ScriptedStorage();
    // conv-a retenida reserva `msg-u1` como SU mensaje.
    storage.queueGet(
      "conv-a",
      stored("conv-a", [
        userRow("conv-a", "msg-u1", 1, "pregunta"),
        assistantRow("conv-a", "msg-a1", 2, "a medias", "streaming"),
      ]),
    );
    // conv-b reutiliza `msg-u1`: conversaciones distintas, colisión real.
    storage.queueGet(
      "conv-b",
      stored("conv-b", [userRow("conv-b", "msg-u1", 1, "el mismo id, otra conversación")]),
    );
    const fx = createFixture(storage, ["conv-b"]);
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("needsReconciliation");

    await fx.hydrator.loadConversation("conv-b");

    expect(fx.statusOf("conv-b")?.status).toBe("error");
    expect(fx.statusOf("conv-b")?.error?.code).toBe("hydrationIdentityConflict");
    expect(conversationOf(fx.controller.getSnapshot(), "conv-b")).toBeNull();
    // La reserva rechazada no deja registros parciales: el id propio de
    // conv-b quedó libre para el generador local (no se marcó en bloque).
    expect(fx.statusOf("conv-a")?.status).toBe("needsReconciliation");
  });

  it("la reserva de una conversación pendiente de reconciliación valida contra identidades locales emitidas", async () => {
    const storage = new ScriptedStorage();
    // Turno local emite `msg-shared` (identidad propia de esta instancia).
    const fx = createFixture(storage, ["conv-local", "msg-shared", "asst-1", "conv-suelto"]);
    fx.controller.createConversation({ title: "Local" });
    const sending = fx.controller.sendMessage({ conversationId: "conv-local", text: "aquí" });
    await flush();
    fx.transport.resolveSend("req-local");
    await sending;
    // El almacén devuelve una conversación RETENIBLE (asistente no terminal)
    // que reutiliza el id de mensaje local: la reserva no puede aceptarse.
    storage.queueGet(
      "conv-hist",
      stored("conv-hist", [
        userRow("conv-hist", "msg-shared", 1, "lo mismo según el almacén"),
        assistantRow("conv-hist", "msg-a-int", 2, "a medias", "streaming"),
      ]),
    );

    await fx.hydrator.loadConversation("conv-hist");

    // No es `needsReconciliation` (quedaría como candidata creyendo ids
    // propios que no lo son): es un conflicto de identidad declarado.
    expect(fx.statusOf("conv-hist")?.status).toBe("error");
    expect(fx.statusOf("conv-hist")?.error?.code).toBe("hydrationIdentityConflict");
    // Rechazo atómico: ni el id de la conversación ni sus mensajes quedaron
    // reservados (el generador local puede emitir `conv-suelto` sin choque).
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);
    const created = fx.controller.createConversation();
    expect(created.id).toBe("conv-suelto");
    // Y el mensaje local no fue tocado.
    expect(
      conversationOf(fx.controller.getSnapshot(), "conv-local")?.messages[0],
    ).toMatchObject({ id: "msg-shared", content: "aquí" });
    expect(fx.storage.writes).not.toContain("deleteConversation:conv-hist");
  });

  it("la reserva de una conversación retenida valida contra identidades ya admitidas (colisión cruzada de tipo)", async () => {
    const storage = new ScriptedStorage();
    // conv-b se ADMITE normalmente (identidad de conversación admitida).
    storage.queueGet("conv-b", stored("conv-b", [userRow("conv-b", "msg-b1", 1, "hola")]));
    // conv-x, retenible, reutiliza como MENSAJE el id de la conversación admitida.
    storage.queueGet(
      "conv-x",
      stored("conv-x", [
        userRow("conv-x", "conv-b", 1, "el id de otra entidad"),
        assistantRow("conv-x", "msg-x-int", 2, "a medias", "streaming"),
      ]),
    );
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-b");
    expect(fx.statusOf("conv-b")?.status).toBe("ready");

    await fx.hydrator.loadConversation("conv-x");

    // Un id que es CONVERSACIÓN admitida no puede reservarse como MENSAJE.
    expect(fx.statusOf("conv-x")?.status).toBe("error");
    expect(fx.statusOf("conv-x")?.error?.code).toBe("hydrationIdentityConflict");
    // La conversación admitida no fue tocada.
    expect(conversationOf(fx.controller.getSnapshot(), "conv-b")?.messages).toHaveLength(1);
  });
});

describe("B. respuestas tardías en TODOS los desenlaces", () => {
  /** Adopta conv-a y deja una relectura en vuelo cuyo desenlace resuelve la
   *  prueba; devuelve la conversación borrada durante la lectura. */
  async function loadThenDeleteThenResolve(
    storage: ScriptedStorage,
    resolveWith: (held: Deferred<ConversationWithMessagesDto | null>) => void,
    idSequence: readonly string[] = [],
  ) {
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage, idSequence);
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.statusOf("conv-a")?.status).toBe("ready");

    const held = storage.holdGet("conv-a");
    const reloading = fx.hydrator.reloadConversation("conv-a");
    // El ciclo de vida cambia en vuelo (borrado local confirmado en memoria).
    fx.controller.deleteConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("idle");

    resolveWith(held);
    await reloading;
    await flush();
    return fx;
  }

  it("una lectura obsoleta que responde `null` NO publica `missing`", async () => {
    const storage = new ScriptedStorage();
    const fx = await loadThenDeleteThenResolve(storage, (held) => held.resolve(null));

    // El estado vivo (`idle`, invalidado por el borrado) manda: la respuesta
    // tardía se descarta por completo.
    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    expect(fx.hydrator.sendVerdict("conv-a")).toMatchObject({ code: "historyNotHydrated" });
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.storage.writes).toEqual(["deleteConversation:conv-a"]);
  });

  it("una lectura obsoleta cuyo registro sería rechazado NO publica `rejected`", async () => {
    const storage = new ScriptedStorage();
    const fx = await loadThenDeleteThenResolve(storage, (held) =>
      held.resolve(stored("conv-otra", [])),
    );

    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    expect(fx.hydrator.sendVerdict("conv-a")).toMatchObject({ code: "historyNotHydrated" });
    expect(fx.storage.writes).toEqual(["deleteConversation:conv-a"]);
  });

  it("una lectura obsoleta que falla NO publica `error` ni `unavailable`", async () => {
    const storage = new ScriptedStorage();
    const fx = await loadThenDeleteThenResolve(storage, (held) =>
      held.reject(storageError("ipcRejected", "lectura caída")),
    );

    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    expect(fx.statusOf("conv-a")?.error).toBeNull();
    expect(fx.hydrator.sendVerdict("conv-a")).toMatchObject({ code: "historyNotHydrated" });
  });

  it("una lectura obsoleta con candidatos de reconciliación NO publica ni reserva identidades", async () => {
    const storage = new ScriptedStorage();
    const fx = await loadThenDeleteThenResolve(
      storage,
      (held) =>
        held.resolve(
          stored("conv-a", [assistantRow("conv-a", "msg-a-int", 1, "a medias", "streaming")]),
        ),
      ["conv-nueva", "msg-a-int"],
    );

    // Ni la entrada se publicó…
    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    // …ni las identidades de esa lectura obsoleta quedaron reservadas: el
    // generador de ESTA MISMA sesión aún puede emitir `msg-a-int`, el id que
    // SOLO aparecía en la respuesta tardía (antes de la corrección, esa
    // lectura lo había registrado y el `create` declaraba `idCollision`).
    // Los ids de la primera lectura válida (`conv-a`, `msg-u1`) sí siguen
    // reservados: fueron una lectura vigente, legítimamente.
    expect(() => {
      fx.controller.createConversation();
      fx.controller.createConversation();
    }).not.toThrow();
    expect(fx.controller.getSnapshot().conversations.map((c) => c.id)).toEqual([
      "conv-nueva",
      "msg-a-int",
    ]);
  });

  it("una lectura obsoleta no resucita ni selecciona la conversación borrada", async () => {
    const storage = new ScriptedStorage();
    const fx = await loadThenDeleteThenResolve(storage, (held) =>
      held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")])),
    );

    // La respuesta tardía (registro íntegro y terminal) se descartó: ni
    // admisión ni selección.
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.controller.getSnapshot().activeConversationId).toBeNull();
    expect(fx.statusOf("conv-a")?.status).toBe("idle");
  });

  it("con un borrado pendiente de confirmación no se lee ni se restaura la conversación", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.statusOf("conv-a")?.status).toBe("ready");

    // Borrado local: el almacén aún NO ha confirmado (cola FIFO en vuelo).
    const deleting = storage.holdDelete("conv-a");
    fx.controller.deleteConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("idle");

    // Mientras el borrado sigue pendiente: ni una nueva lectura toca el
    // almacén ni restaura la conversación.
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.storage.getCalls).toEqual(["conv-a"]); // solo la lectura original
    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.hydrator.sendVerdict("conv-a")).toMatchObject({ code: "historyNotHydrated" });

    // Confirmado el borrado, una relectura explícita puede declarar lo que
    // el almacén diga (aquí: registro ausente).
    deleting.resolve(true);
    await flush();
    storage.queueGet("conv-a", null);
    await fx.hydrator.loadConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("missing");
  });

  it("una lectura antigua que respondería terminal no reabre la conversación con el borrado en cola", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    // Relectura en vuelo + borrado local: la respuesta llega cuando el
    // borrado del almacén sigue pendiente de confirmación.
    const held = storage.holdGet("conv-a");
    const reloading = fx.hydrator.reloadConversation("conv-a");
    const deleting = storage.holdDelete("conv-a");
    fx.controller.deleteConversation("conv-a");
    expect(fx.statusOf("conv-a")?.status).toBe("idle");

    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await reloading;

    // El epoch del borrado manda: nada volvió ni se seleccionó.
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.controller.getSnapshot().activeConversationId).toBeNull();
    expect(fx.statusOf("conv-a")?.status).toBe("idle");
    deleting.resolve(true);
    await flush();
  });
});

describe("C. activación según la intención vigente", () => {
  it("una lectura pasiva consolidada y pedida después con activación selecciona al resolver (una sola consulta)", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdGet("conv-a");
    const fx = createFixture(storage);

    const passive = fx.hydrator.loadConversation("conv-a");
    const activating = fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(storage.getCalls).toEqual(["conv-a"]); // UNA sola consulta real

    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await Promise.all([passive, activating]);

    // La conversación se selecciona porque la intención VIGENTE era activarla.
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-a");
    expect(storage.getCalls).toEqual(["conv-a"]);
  });

  it("selecciones rápidas A → B: la última intención manda, aunque la respuesta llegue en orden inverso", async () => {
    const storage = new ScriptedStorage();
    const heldA = storage.holdGet("conv-a");
    const heldB = storage.holdGet("conv-b");
    const fx = createFixture(storage);

    const loadingA = fx.hydrator.loadConversation("conv-a", { activate: true });
    const loadingB = fx.hydrator.loadConversation("conv-b", { activate: true });
    expect(storage.getCalls).toEqual(["conv-a", "conv-b"]);

    // B responde primero: se adopta y se selecciona (intención vigente B).
    heldB.resolve(stored("conv-b", [userRow("conv-b", "msg-b1", 1, "B primero")]));
    await loadingB;
    expect(fx.statusOf("conv-b")?.status).toBe("ready");
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-b");

    // A responde después: se adopta pero NO desplaza la selección.
    heldA.resolve(stored("conv-a", [userRow("conv-a", "msg-a1", 1, "A después")]));
    await loadingA;
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-b");
  });

  it("cambio de selección A → B → A con lecturas pendientes: gana la última intención pedida", async () => {
    const storage = new ScriptedStorage();
    const heldA = storage.holdGet("conv-a");
    const heldB = storage.holdGet("conv-b");
    const fx = createFixture(storage);

    const loadingA1 = fx.hydrator.loadConversation("conv-a", { activate: true });
    const loadingB = fx.hydrator.loadConversation("conv-b", { activate: true });
    // Tercer pedido: A vuelve a ser la intención vigente (consolidado en la
    // lectura en vuelo: no hay segunda consulta).
    const loadingA2 = fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(loadingA2).toBe(loadingA1); // misma promesa en vuelo
    expect(storage.getCalls).toEqual(["conv-a", "conv-b"]);

    heldB.resolve(stored("conv-b", [userRow("conv-b", "msg-b1", 1, "B")]));
    await loadingB;
    // La intención ya no es B: la respuesta tardía de B adopta sin seleccionar.
    expect(fx.statusOf("conv-b")?.status).toBe("ready");
    expect(fx.controller.getSnapshot().activeConversationId).toBeNull();

    heldA.resolve(stored("conv-a", [userRow("conv-a", "msg-a1", 1, "A")]));
    await loadingA2;
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-a");
  });

  it("borrado de la conversación activa durante una activación pendiente: la respuesta tardía no selecciona", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    storage.queueGet("conv-b", stored("conv-b", [userRow("conv-b", "msg-b1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-a");

    const heldB = storage.holdGet("conv-b");
    const loadingB = fx.hydrator.loadConversation("conv-b", { activate: true });
    // Mientras B se lee, la conversación activa (A) se borra.
    fx.controller.deleteConversation("conv-a");
    expect(fx.controller.getSnapshot().activeConversationId).toBeNull();

    heldB.resolve(stored("conv-b", [userRow("conv-b", "msg-b1", 1, "hola")]));
    await loadingB;

    // B queda hidratada y utilizable; la interfaz NO cambió de selección por
    // una respuesta tardía (regla conservadora declarada).
    expect(fx.statusOf("conv-b")?.status).toBe("ready");
    expect(fx.controller.getSnapshot().activeConversationId).toBeNull();
    // Y una activación explícita posterior sí la selecciona, sin nueva lectura.
    await fx.hydrator.loadConversation("conv-b", { activate: true });
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-b");
    expect(storage.getCalls).toEqual(["conv-a", "conv-b"]);
  });
});

describe("D. identidad de conversaciones listadas pero no cargadas", () => {
  it("una conversación listada y no leída se declara `notHydrated`: no es ficticia, no es usable y no lee nada", async () => {
    const storage = new ScriptedStorage();
    storage.queueList([summary("conv-h"), summary("conv-h2")]);
    const fx = createFixture(storage);

    await fx.hydrator.loadList();

    const entry = fx.statusOf("conv-h");
    expect(entry?.status).toBe("notHydrated");
    expect(entry?.messageCount).toBe(0);
    // La puerta lo declara explícitamente: no hay historia leída.
    expect(fx.hydrator.sendVerdict("conv-h")).toMatchObject({ code: "historyNotHydrated" });
    expect(fx.hydrator.isConversationUsable("conv-h")).toBe(false);
    // Nada inventado: ni conversación en la historia ni mensajes leídos.
    expect(conversationOf(fx.controller.getSnapshot(), "conv-h")).toBeNull();
    expect(fx.controller.getSnapshot().conversations).toEqual([]);
    expect(fx.storage.getCalls).toEqual([]);

    // Pedirla entra en el ciclo normal de lectura y termina seleccionada.
    storage.queueGet("conv-h", stored("conv-h", [userRow("conv-h", "msg-u1", 1, "hola")]));
    await fx.hydrator.loadConversation("conv-h", { activate: true });
    expect(fx.statusOf("conv-h")?.status).toBe("ready");
    expect(fx.controller.getSnapshot().activeConversationId).toBe("conv-h");
  });

  it("un id propio de esta sesión no queda bloqueado por aparecer listada su fila", async () => {
    const storage = new ScriptedStorage();
    const fx = createFixture(storage, ["conv-local", "msg-u", "msg-a"]);
    const local = fx.controller.createConversation({ title: "Local" });
    await flush(); // el `create` anticipado confirmó la fila (best-effort)

    // El listado vuelve sobre el historial e incluye LA PROPIA fila creada
    // por esta instancia.
    storage.queueList([summary(local.id)]);
    await fx.hydrator.reloadList();

    // La conversación local sigue siendo propia: sin entrada histórica que
    // la bloquee, envía con normalidad.
    expect(fx.hydrator.sendVerdict(local.id)).toBeNull();
    const sending = fx.controller.sendMessage({ conversationId: local.id, text: "hola" });
    await flush();
    fx.transport.resolveSend("req-local");
    await sending;
    expect(fx.transport.sendInputs).toHaveLength(1);
    // La conversación sigue siendo la misma fila local (identidad propia, no
    // histórico ajeno). El título pasa a derivarse del primer mensaje: regla
    // preexistente de 3B.6.3-B (primer mensaje de una conversación vacía),
    // ajena a esta revisión y conservada tal cual.
    const conversation = conversationOf(fx.controller.getSnapshot(), local.id);
    expect(conversation?.id).toBe(local.id);
    expect(conversation?.messages.map((m) => m.id)).toEqual(["msg-u", "msg-a"]);
    expect(conversation?.messages[0]).toMatchObject({ role: "user", content: "hola" });
  });

  it("una histórica ya admitida no se invalida cuando el listado la vuelve a incluir", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });
    expect(fx.statusOf("conv-a")?.status).toBe("ready");

    // Renombre local confirmado y re-listado: la conversación admitida no se
    // re-invalidó ni se sobreescribió.
    fx.controller.renameConversation("conv-a", "Renombrada aquí");
    await flush();
    storage.queueList([summary("conv-a")]);
    await fx.hydrator.reloadList();

    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    const conversation = conversationOf(fx.controller.getSnapshot(), "conv-a");
    expect(conversation?.title).toBe("Renombrada aquí");
    expect(conversation?.messages).toHaveLength(1);
    expect(fx.hydrator.sendVerdict("conv-a")).toBeNull();
  });
});

describe("E. single-flight antes del estado observable y títulos confirmados", () => {
  it("una llamada reentrante del listado desde un suscriptor de `loading` no inicia una segunda lectura", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdList();
    const fx = createFixture(storage);
    let reentered = false;
    const unsubscribe = fx.hydrator.subscribe(() => {
      if (fx.hydration().list.status === "loading" && !reentered) {
        reentered = true;
        // El consumidor reacciona al `loading` y pide la lista otra vez.
        void fx.hydrator.loadList();
      }
    });

    void fx.hydrator.loadList();
    expect(reentered).toBe(true);
    expect(storage.listCalls).toBe(1); // consolidada, no duplicada

    held.resolve(twoSummaries());
    await flush();
    expect(storage.listCalls).toBe(1);
    expect(fx.hydration().list.status).toBe("ready");
    unsubscribe();
  });

  it("una llamada reentrante de conversación desde un suscriptor de `loading` no inicia una segunda lectura", async () => {
    const storage = new ScriptedStorage();
    const held = storage.holdGet("conv-a");
    const fx = createFixture(storage);
    let reentered = false;
    const unsubscribe = fx.hydrator.subscribe(() => {
      if (fx.statusOf("conv-a")?.status === "loading" && !reentered) {
        reentered = true;
        void fx.hydrator.loadConversation("conv-a");
      }
    });

    void fx.hydrator.loadConversation("conv-a");
    expect(reentered).toBe(true);
    expect(storage.getCalls).toEqual(["conv-a"]); // una sola consulta real

    held.resolve(stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    await flush();
    expect(storage.getCalls).toEqual(["conv-a"]);
    expect(fx.statusOf("conv-a")?.status).toBe("ready");
    unsubscribe();
  });

  it("adoptar una conversación conserva su título confirmado por lectura (sin renombrado redundante)", async () => {
    const storage = new ScriptedStorage();
    storage.queueGet("conv-a", stored("conv-a", [userRow("conv-a", "msg-u1", 1, "hola")]));
    const fx = createFixture(storage);
    await fx.hydrator.loadConversation("conv-a", { activate: true });

    // El título leído está CONFIRMADO por lectura: pedir el mismo título no
    // debe generar ningún rename (el controlador compara contra el título
    // confirmado, no contra el estado de memoria).
    fx.controller.renameConversation("conv-a", "Título persistido conv-a");
    await flush();
    expect(fx.storage.writes).toEqual([]);

    // Un rename real sí escribe (una sola vez): el título confirmado queda
    // actualizado y repetir el mismo título ya no vuelve a escribir.
    fx.controller.renameConversation("conv-a", "Título nuevo");
    await flush();
    expect(fx.storage.writes).toEqual(["renameConversation:conv-a:Título nuevo"]);
    fx.controller.renameConversation("conv-a", "Título nuevo");
    await flush();
    expect(fx.storage.writes).toEqual(["renameConversation:conv-a:Título nuevo"]);
  });
});


