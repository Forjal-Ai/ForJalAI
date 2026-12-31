/**
 * Integridad de identidad durante el ciclo de vida (Fase 2.1E.3B.6.4-A.1).
 *
 * Extiende `conversationIdentity.test.ts` (T1) a la INTERFAZ con el resto de
 * operaciones del controlador. El defecto que reproduce la primera prueba:
 * `deleteConversation()` consultaba `idConflicts` (conflictos YA declarados) y
 * encolaba el borrado del almacén sin esperar al `create` en vuelo. Si la
 * creación de esa fila todavía no había resuelto, NO se sabía si el id
 * pertenecía a una conversación existente de otra sesión: al resolver el
 * almacén con `conversationIdAlreadyExists`, el borrado ya ejecutado había
 * destruido la fila ajena — el borrado local era correcto, el del almacén no.
 *
 * Las pruebas fijan la regla general: **ningún borrado, renombrado, progreso
 * ni terminal se ejecuta en el almacén sobre un registro cuya identidad no
 * esté confirmada** (confirmada = un `create` resuelto con éxito y devuelto
 * con el id exacto que se envió). Además:
 * - Un éxito en vuelo se espera: el borrado llega exactamente una vez.
 * - Un rechazo transitorio o un desenlace ambiguo NO autorizan el borrado.
 * - La colisión del append del asistente, tras persistirse el usuario, es un
 *   conflicto del MENSAJE: la conversación propia sigue siendo propia (el
 *   mensaje de error lo declara y `idConflicts` no ensucia la fila propia),
 *   la conversación sigue utilizable y el turno fallido no recibe ningún
 *   progreso ni terminal (la fila del asistente es ajena).
 * - C: los rechazos de capa distinguen `conversationIdAlreadyExists` de
 *   `messageIdAlreadyExists` manteniendo el código `storageIdConflict`.
 *
 * El falso almacén repite las reglas de identidad de `store.rs` (PK en `id`,
 * FK de mensajes, `seq = MAX+1`, estado obligatorio por rol) y añade
 * retardos y desenlaces controlados, porque lo que hay que poder reproducir
 * es exactamente lo que el almacén real acepta o rechaza y CUÁNDO.
 */

import { describe, expect, it } from "vitest";
import { ConversationController, ConversationControllerError } from "../inferenceController";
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
import { FakeTransport, completed, delta, deferred, flush, type Deferred } from "./inferenceTestKit";

const storageError = (code: string, message: string): StorageCommandErrorDto => ({
  code,
  message,
});

/** Desenlace guionado para las próximas creaciones (la espera se guiona con
 *  `holdNextCreate`, que vive aparte porque la puerta la abre el llamante). */
type CreateOutcome =
  | { kind: "reject"; error: StorageCommandErrorDto }
  | { kind: "resolveWrongId"; record: ConversationRecordDto };

/**
 * Almacén compartido entre instancias con las restricciones de identidad del
 * store real, además de: retardo opcional en `create` (para tener creaciones
 * en vuelo de forma determinista) y desenlaces guionados (rechazo transitorio,
 * resolución con un id ajeno = desenlace ambiguo).
 */
class SharedStoreFake implements ConversationStoragePort {
  readonly createAttempts: string[] = [];
  readonly appendAttempts: { conversationId: string; id: string; content: string }[] = [];
  readonly deleteAttempts: string[] = [];
  readonly renameAttempts: { conversationId: string; title: string }[] = [];
  readonly idConflicts: string[] = [];

  /** Retardo opcional por id de `create`: la promesa queda pendiente. */
  readonly createGates = new Map<string, Deferred<ConversationRecordDto>>();
  private readonly createOutcomes: CreateOutcome[] = [];
  /** Si `true`, el siguiente `create` (con gate) devuelve un registro cuyo id
   *  NO es el enviado: desenlace ambiguo — no hay confirmación de identidad. */
  resolveCreateWithForeignId = false;

  private readonly conversations = new Map<string, ConversationRecordDto>();
  private readonly messages = new Map<string, MessageRecordDto>();
  private readonly transientFailures: StorageCommandErrorDto[] = [];

  /** Sembrar directamente una fila ajena (perspectiva del dueño). */
  seedConversation(record: ConversationRecordDto): void {
    this.conversations.set(record.id, record);
  }

  /** Sembrar directamente una fila de mensaje ajena. */
  seedMessage(record: MessageRecordDto): void {
    this.messages.set(record.id, record);
  }

  messagesOf(conversationId: string): MessageRecordDto[] {
    return [...this.messages.values()]
      .filter((message) => message.conversationId === conversationId)
      .sort((a, b) => a.seq - b.seq);
  }

  hasConversation(id: string): boolean {
    return this.conversations.has(id);
  }

  titleOf(id: string): string | undefined {
    return this.conversations.get(id)?.title;
  }

  rowById(id: string): MessageRecordDto | undefined {
    return this.messages.get(id);
  }

  /** `createConversation` queda pendiente hasta que el llamante resuelva el
   *  gate (respuesta del almacén bajo promesa controlada). */
  holdNextCreate(id: string): Deferred<ConversationRecordDto> {
    const gate = deferred<ConversationRecordDto>();
    this.createGates.set(id, gate);
    return gate;
  }

  failNextCreate(error = storageError("storageUnavailable", "almacén no disponible")): void {
    this.transientFailures.push(error);
  }

  guionNextCreateReject(error: StorageCommandErrorDto): void {
    this.createOutcomes.push({ kind: "reject", error });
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
    const outcome = this.createOutcomes.shift();
    const gate = this.createGates.get(input.id);
    if (outcome?.kind === "reject") return this.reject(outcome.error);
    if (gate !== undefined) {
      // Desenlace bajo promesa controlada: el llamante decide el momento.
      if (outcome?.kind === "resolveWrongId" || this.resolveCreateWithForeignId) {
        const ajeno: ConversationRecordDto =
          outcome?.kind === "resolveWrongId" ? outcome.record : { ...input, id: "ajeno-9" };
        return gate.promise.then(() => ajeno);
      }
      return gate.promise.then(() => {
        if (this.conversations.has(input.id)) {
          this.idConflicts.push(input.id);
          throw storageError(
            "conversationIdAlreadyExists",
            `la conversación ${input.id} ya existe`,
          );
        }
        const record: ConversationRecordDto = { ...input };
        this.conversations.set(input.id, record);
        return record;
      });
    }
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
    this.renameAttempts.push({ conversationId, title: newTitle });
    const record = this.conversations.get(conversationId);
    if (record === undefined) return Promise.resolve(false);
    this.conversations.set(conversationId, { ...record, title: newTitle });
    return Promise.resolve(true);
  }

  deleteConversation(conversationId: string): Promise<boolean> {
    this.deleteAttempts.push(conversationId);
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

function createInstance(storage: ConversationStoragePort, idFactory: () => string): Instance {
  const transport = new FakeTransport();
  const controller = new ConversationController({
    transport,
    profileId: "profile-a",
    storage,
    // T0.I1 (D4): el modo persistido exige una puerta real de historial.
    // Esta suite prueba integridad de identidad durante el ciclo de vida,
    // no la puerta: un stub permisivo (siempre `null` = utilizable) no
    // altera ninguna aserción. Stub de prueba; nunca composición de
    // producción.
    historyGate: () => null,
    idFactory,
  });
  return { controller, transport };
}

async function drain(): Promise<void> {
  await flush();
  await flush();
}

/** Secuencia determinista y finita; al agotarse emite ids propios y distintos. */
function sequence(ids: readonly string[]): () => string {
  let index = 0;
  return () => {
    const next = ids[index];
    index += 1;
    return next ?? `extra-${index}`;
  };
}

function ownerRecord(id: string): ConversationRecordDto {
  return {
    id,
    title: "Conversación ajena",
    systemPrompt: null,
    profileId: "profile-a",
    modelId: null,
    createdAtMs: 100,
    updatedAtMs: 100,
  };
}

function foreignAssistantRow(conversationId: string, id: string): MessageRecordDto {
  return {
    id,
    conversationId,
    seq: 2,
    role: "assistant",
    content: "respuesta ajena",
    reasoningContent: null,
    status: "completed",
    requestId: "req-ajeno",
    profileId: "profile-a",
    modelId: null,
    finishReason: "stop",
    error: null,
    usage: null,
    timings: null,
    createdAtMs: 100,
  };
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

/* ─────────────── A: borrado durante una creación pendiente ─────────────── */

describe("borrado durante una creación pendiente (2.1E.3B.6.4-A.1)", () => {
  it(
    "el borrado pedido con el create pendiente no toca la fila ajena cuando el " +
      "almacén rechaza la creación por conflicto",
    async () => {
      const store = new SharedStoreFake();
      // 1. Existe una conversación persistida (dueña: otra sesión).
      store.seedConversation(ownerRecord("conv-1"));
      store.seedMessage({ ...foreignAssistantRow("conv-1", "msg-own-1"), seq: 1, role: "user", content: "propio" });
      store.seedMessage(foreignAssistantRow("conv-1", "msg-own-2"));

      // 2. Otra instancia intenta crear con el mismo identificador, y
      // 3. la respuesta del almacén permanece pendiente (promesa controlada).
      const intruder = createInstance(store, sequence(["conv-1"]));
      const gate = store.holdNextCreate("conv-1");
      intruder.controller.createConversation();

      // 4. Se solicita eliminar la conversación local.
      intruder.controller.deleteConversation("conv-1");
      await drain();

      // Con la identidad sin confirmar NO se ejecuta el borrado del almacén:
      // aquí es donde el código anterior ya había destruido la fila ajena.
      expect(store.deleteAttempts).toEqual([]);

      // 5. El almacén rechaza la creación por conflicto de identidad.
      gate.reject(
        storageError("conversationIdAlreadyExists", "la conversación conv-1 ya existe"),
      );
      await drain();

      // La conversación original permanece intacta (fila y mensajes).
      expect(store.hasConversation("conv-1")).toBe(true);
      expect(store.messagesOf("conv-1")).toHaveLength(2);
      expect(store.messagesOf("conv-1").map((message) => message.id)).toEqual([
        "msg-own-1",
        "msg-own-2",
      ]);
      // Solo se intentó UN create, sin reintentos.
      expect(store.createAttempts).toEqual(["conv-1"]);
      // La copia local del intruso sí desaparece, y el desenlace queda declarado.
      expect(intruder.controller.getSnapshot().conversations).toHaveLength(0);
      expect(intruder.controller.getSnapshot().persistence.lastFailure).toMatchObject({
        operation: "deleteConversation",
        conversationId: "conv-1",
        messageId: null,
      });
      expect(
        intruder.controller.getSnapshot().persistence.lastFailure?.error.code,
      ).toBe("conversationIdAlreadyExists");
    },
  );

  it(
    "creación pendiente que finalmente tiene éxito: el borrado llega al almacén " +
      "exactamente una vez",
    async () => {
      const store = new SharedStoreFake();
      const instance = createInstance(store, sequence(["conv-1"]));
      const gate = store.holdNextCreate("conv-1");
      instance.controller.createConversation();

      instance.controller.deleteConversation("conv-1");
      await drain();
      // El borrado espera la confirmación de identidad: aún no se ejecutó.
      expect(store.deleteAttempts).toEqual([]);

      // El almacén confirma: la fila es nuestra.
      gate!.resolve(ownerRecord("conv-1"));
      await drain();

      expect(store.deleteAttempts).toEqual(["conv-1"]); // exactamente una vez
      expect(store.hasConversation("conv-1")).toBe(false);
      expect(instance.controller.getSnapshot().conversations).toHaveLength(0);
      expect(instance.controller.getSnapshot().persistence.lastFailure).toBeNull();
    },
  );

  it(
    "creación rechazada por un fallo transitorio: el borrado local sí, el del " +
      "almacén nunca (la identidad jamás se confirmó)",
    async () => {
      const store = new SharedStoreFake();
      const instance = createInstance(store, sequence(["conv-1"]));
      store.failNextCreate();
      instance.controller.createConversation();
      await drain(); // el rechazo transitorio ya se declaró

      instance.controller.deleteConversation("conv-1");
      await drain();

      expect(store.deleteAttempts).toEqual([]);
      expect(instance.controller.getSnapshot().conversations).toHaveLength(0);
      expect(instance.controller.getSnapshot().persistence.lastFailure).toMatchObject({
        operation: "deleteConversation",
        conversationId: "conv-1",
        messageId: null,
        error: { code: "identityUnconfirmed" },
      });
    },
  );

  it(
    "desenlace ambiguo: un create que resuelve con un id ajeno no confirma la " +
      "identidad y no autoriza ningún borrado",
    async () => {
      const store = new SharedStoreFake();
      store.seedConversation(ownerRecord("ajeno-9"));
      const instance = createInstance(store, sequence(["conv-1"]));
      store.resolveCreateWithForeignId = true;
      const gate = store.holdNextCreate("conv-1");
      instance.controller.createConversation();

      instance.controller.deleteConversation("conv-1");
      await drain();
      expect(store.deleteAttempts).toEqual([]);

      // El almacén «responde», pero con el registro de otra fila: no hay
      // confirmación de que esta fila sea nuestra.
      gate.resolve(ownerRecord("ajeno-9"));
      await drain();

      expect(store.deleteAttempts).toEqual([]);
      expect(instance.controller.getSnapshot().conversations).toHaveLength(0);
      expect(instance.controller.getSnapshot().persistence.lastFailure).toMatchObject({
        operation: "deleteConversation",
        conversationId: "conv-1",
        error: { code: "identityUnconfirmed" },
      });
      // La fila ajena con la que respondió el almacén sigue intacta.
      expect(store.hasConversation("ajeno-9")).toBe(true);
    },
  );

  it(
    "un renombrado con la creación pendiente tampoco escribe sobre una fila " +
      "que resultó ajena",
    async () => {
      const store = new SharedStoreFake();
      store.seedConversation(ownerRecord("conv-1"));

      const intruder = createInstance(store, sequence(["conv-1"]));
      const gate = store.holdNextCreate("conv-1");
      intruder.controller.createConversation();

      intruder.controller.renameConversation("conv-1", "mía ahora");
      await drain();
      gate.reject(
        storageError("conversationIdAlreadyExists", "la conversación conv-1 ya existe"),
      );
      await drain();

      // El renombrado esperó la confirmación; al ser conflicto, ni se intentó.
      expect(store.renameAttempts).toEqual([]);
      expect(store.hasConversation("conv-1")).toBe(true);
      expect(store.messagesOf("conv-1")).toHaveLength(0);
      expect(store.titleOf("conv-1")).toBe("Conversación ajena");
    },
  );
});

/* ─────────────── A/C: colisión en el append del asistente ─────────────── */

describe("colisión de identificador en el append del asistente", () => {
  it(
    "el usuario queda persistido, el asistente es ajeno: turno no iniciado, " +
      "conversación propia declarada como propia, y ningún progreso ni " +
      "terminal sobre la fila ajena",
    async () => {
      const store = new SharedStoreFake();
      // Fila ajena preexistente que ocupa JUSTO el id que el intruso dará a su
      // mensaje de asistente (`msg-2`): el del usuario (`msg-1`) está libre.
      store.seedConversation(ownerRecord("conv-own"));
      store.seedMessage({ ...foreignAssistantRow("conv-own", "msg-own-1"), seq: 1, role: "user", content: "propio" });
      store.seedMessage(foreignAssistantRow("conv-own", "msg-2"));
      const ajenaAntes = [...store.messagesOf("conv-own")];

      // El intruso crea su conversación propia (identidad confirmada) y envía.
      const intruder = createInstance(store, sequence(["conv-new", "msg-1", "msg-2", "msg-3", "msg-4"]));
      intruder.controller.createConversation();
      await drain();
      expect(store.hasConversation("conv-new")).toBe(true);

      // El append del usuario entra en su fila; el del asistente choca con la
      // fila ajena `msg-2` (clave primaria global del store).
      const sending = intruder.controller.sendMessage({ text: "hola" });
      const error = await expectRejectedCode(sending, "storageIdConflict");
      await drain();

      // C: el mensaje del rechazo nombra el conflicto real (un MENSAJE), no
      // afirma que la conversación sea ajena.
      expect(error.message).toContain("messageIdAlreadyExists");
      expect(error.message).toContain("mensaje");
      expect(error.message).not.toContain("conversación ya existe");

      // El fallo declarado apunta al append del asistente, con el código propio.
      expect(intruder.controller.getSnapshot().persistence.lastFailure).toMatchObject({
        operation: "appendMessage",
        conversationId: "conv-new",
        messageId: "msg-2",
        error: { code: "messageIdAlreadyExists" },
      });

      // La fila ajena `msg-2` intacta: ningún progreso ni terminal sobre ella.
      expect(store.messagesOf("conv-own")).toHaveLength(ajenaAntes.length);
      expect(store.rowById("msg-2")).toEqual(ajenaAntes.find((m) => m.id === "msg-2"));

      // El turno no se inició: nada en memoria, nada al motor.
      expect(intruder.transport.sendInputs).toHaveLength(0);
      const own = intruder.controller.getSnapshot().conversations.find((c) => c.id === "conv-new");
      expect(own?.messages).toHaveLength(0);
      // La conversación propia NO queda marcada como ajena: sigue
      // confirmada y utilizable con ids frescos.
      expect(own?.persisted).toBe(true);
      intruder.controller.renameConversation("conv-new", "Título propio");
      await drain();
      expect(store.renameAttempts).toEqual([{ conversationId: "conv-new", title: "Título propio" }]);
    },
  );
});

/* ─────────────── C: precisión de los rechazos de capa ─────────────── */

describe("precisión de los rechazos por conflicto de identidad", () => {
  it(
    "el conflicto del id de MENSAJE se anuncia como mensaje repetido, no como " +
      "conversación ajena (código estable conservado)",
    async () => {
      const store = new SharedStoreFake();
      const owner = createInstance(store, sequence(["conv-own", "msg-1", "msg-2"]));
      owner.controller.createConversation();
      const sending = owner.controller.sendMessage({ text: "original" });
      await drain();
      owner.transport.resolveSend("req-1");
      await sending;
      await drain();
      owner.transport.emit(delta("req-1", 2, "respuesta"));
      owner.transport.emit(completed("req-1"));
      await drain();
      expect(store.messagesOf("conv-own")).toHaveLength(2);

      // El intruso reemite los ids de mensaje del dueño (patrón de contador).
      const intruder = createInstance(store, sequence(["conv-new", "msg-1", "msg-2"]));
      intruder.controller.createConversation();
      await drain();
      expect(store.hasConversation("conv-new")).toBe(true); // la suya sí es propia

      const error = await expectRejectedCode(
        intruder.controller.sendMessage({ text: "intruso" }),
        "storageIdConflict",
      );
      expect(error.message).toContain("messageIdAlreadyExists");
      expect(error.message).toContain("mensaje");
      expect(error.message).not.toContain("conversación ya existe");

      // Una conversación propia no se convierte en ajena por un conflicto de
      // mensaje: el nuevo create entra y el envío con ids frescos sigue.
      const fresher = createInstance(store, sequence(["conv-3"]));
      fresher.controller.createConversation();
      await drain();
      expect(store.hasConversation("conv-3")).toBe(true);
      expect(fresher.controller.getSnapshot().conversations.find((c) => c.id === "conv-3")?.persisted)
        .toBe(true);
    },
  );

  it(
    "el conflicto del id de CONVERSACIÓN conserva su anuncio propio (distinto " +
      "del del mensaje)",
    async () => {
      const store = new SharedStoreFake();
      store.seedConversation(ownerRecord("conv-1"));

      const intruder = createInstance(store, sequence(["conv-1"]));
      intruder.controller.createConversation();
      await drain(); // conflicto declarado por el create anticipado

      const error = await expectRejectedCode(
        intruder.controller.sendMessage({ text: "intruso" }),
        "storageIdConflict",
      );
      expect(error.message).toContain("conversationIdAlreadyExists");
      expect(error.message).toContain("conversación");
      expect(error.message).not.toContain("mensaje");
    },
  );

  it(
    "un fallo transitorio del gate no menciona ningún conflicto de identidad",
    async () => {
      const store = new SharedStoreFake();
      const instance = createInstance(store, sequence(["conv-1"]));
      // Dos rechazos: el del `create` anticipado de `createConversation` y el
      // del gate de `sendMessage` (que reintenta, como siempre).
      store.failNextCreate();
      store.failNextCreate();
      instance.controller.createConversation();
      await drain();

      const error = await expectRejectedCode(
        instance.controller.sendMessage({ text: "hola" }),
        "storageFailed",
      );
      expect(error.message).toContain("almacén no disponible");
      expect(error.message).not.toMatch(/conflicto|AlreadyExists|no se adoptará/);
    },
  );
});
