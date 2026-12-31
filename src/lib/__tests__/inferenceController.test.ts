/**
 * Pruebas del controlador de conversaciones (Fase 2.1E.3B.4).
 *
 * Todo viaja por el transporte falso del kit: ningún comando real se invoca,
 * ningún puerto se consulta. Se verifica el contrato completo del brief:
 * correlación pre-ack, tope de memoria, terminal único, cancelaciones,
 * desconexión por ciclo de vida del motor y métricas solo reales.
 */

import { describe, expect, it } from "vitest";
import {
  ConversationController,
  ConversationControllerError,
  MAX_PRE_ACK_EVENTS,
  PROGRESS_FLUSH_EVERY,
} from "../inferenceController";
import type { ConversationSnapshot, StorageOperation } from "../inferenceController";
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
  StorageCommandErrorDto,
  StorageStatusDto,
} from "../storage";
import {
  FakeTransport,
  cancelled,
  completed,
  delta,
  deltaReasoningOnly,
  deltaWithReasoning,
  disconnected,
  failed,
  finish,
  flush,
  lastAssistant,
  meta,
  metrics,
  result,
  started,
  supervisorStatus,
  TEST_MODEL_ID,
} from "./inferenceTestKit";

interface Fixture {
  controller: ConversationController;
  transport: FakeTransport;
  /** Última conversación activa del snapshot. */
  activeConversation: () => ConversationSnapshot["conversations"][number] | null;
  lastAssistantMessage: () => ReturnType<typeof lastAssistant>;
}

/** Cada mensaje viaja con el identificador que tiene en la interfaz (T8, fase 1a):
 *  con él dice Rust desde cuál ha enviado. */
const ID = expect.any(String);

function createFixture(
  options?: { profileId?: string | null; supervisorGeneration?: number | null },
): Fixture {
  const transport = new FakeTransport();
  // `profileId` debe admitir null EXPLÍCITO (los `??` lo convertirían en el
  // valor por defecto): undefined = perfil de prueba; null = sin perfil.
  const profileId = options?.profileId === undefined ? "profile-a" : options.profileId;
  const controller = new ConversationController({
    transport,
    profileId,
    supervisorGeneration: options?.supervisorGeneration ?? null,
  });
  const activeConversation = () => {
    const snapshot = controller.getSnapshot();
    return (
      snapshot.conversations.find((c) => c.id === snapshot.activeConversationId) ?? null
    );
  };
  return {
    controller,
    transport,
    activeConversation,
    lastAssistantMessage: () => lastAssistant(activeConversation()?.messages ?? []),
  };
}

/** Inicia un envío y registra el turno; la prueba resuelve el ack después. */
function startSend(fx: Fixture, text = "hola") {
  const promise = fx.controller.sendMessage({ text });
  // El controlador engulle los rechazos IPC; el catch evita ruido de
  // promesas sin manejar si la prueba nunca espera.
  return { promise, ack: (requestId: string) => fx.transport.resolveSend(requestId) };
}

/* ─────────────── Conversaciones e historial ─────────────── */

describe("conversaciones", () => {
  it("crea una conversación y la deja activa", () => {
    const fx = createFixture();
    const conversation = fx.controller.createConversation({ title: "Chat de pruebas" });
    const snapshot = fx.controller.getSnapshot();
    expect(snapshot.conversations).toHaveLength(1);
    expect(snapshot.activeConversationId).toBe(conversation.id);
    expect(conversation.messages).toEqual([]);
    expect(snapshot.activeRequestId).toBeNull();
  });

  it("rechaza un envío vacío sin tocar el estado", () => {
    const fx = createFixture();
    fx.controller.createConversation();
    return expect(fx.controller.sendMessage({ text: "   " })).rejects.toThrow(
      ConversationControllerError,
    );
  });

  it("rechaza un envío sin perfil gestionado (invalidProfile)", async () => {
    const fx = createFixture({ profileId: null });
    fx.controller.createConversation();
    await expect(fx.controller.sendMessage({ text: "hola" })).rejects.toThrow(
      ConversationControllerError,
    );
    expect(fx.transport.sendInputs).toHaveLength(0);
  });

  it("el borrado protege la conversación con inferencia en curso", async () => {
    const fx = createFixture();
    const conversation = fx.controller.createConversation();
    const send = startSend(fx);
    expect(() => fx.controller.deleteConversation(conversation.id)).toThrow(
      ConversationControllerError,
    );
    send.ack("req-1");
    await send.promise;
    // El turno sigue vivo hasta el terminal: borrar sigue protegido.
    expect(() => fx.controller.deleteConversation(conversation.id)).toThrow(
      ConversationControllerError,
    );
    fx.transport.emit(completed("req-1"));
    fx.controller.deleteConversation(conversation.id);
    expect(fx.controller.getSnapshot().conversations).toHaveLength(0);
  });
});

describe("historial válido para el modelo", () => {
  it("incluye usuario y asistente solo cuando el turno completó", async () => {
    const fx = createFixture();
    const conversation = fx.controller.createConversation();
    const send = startSend(fx, "primera pregunta");
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Respuesta"));
    fx.transport.emit(finish("req-1", 3));
    fx.transport.emit(completed("req-1"));

    const send2 = startSend(fx, "segunda pregunta");
    fx.transport.rejectSend({ code: "profileNotRunning", message: "parado" });
    await send2.promise;

    const history = fx.controller.buildRequestHistory(conversation.id);
    // Decisión 93 (T3, pedida por el usuario): antes la pregunta rechazada
    // («segunda pregunta») viajaba sola; ahora un par sin respuesta completa
    // no viaja, ni la pregunta. Sigue en memoria (comprobado abajo).
    expect(history).toEqual([
      { role: "user", content: "primera pregunta" },
      { role: "assistant", content: "Respuesta" },
    ]);
    expect(
      fx.controller
        .getSnapshot()
        .conversations[0]!.messages.filter((message) => message.role === "user")
        .map((message) => message.content),
    ).toEqual(["primera pregunta", "segunda pregunta"]);
  });

  it("el razonamiento nunca entra en el historial ni en el contenido", async () => {
    const fx = createFixture();
    const conversation = fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(deltaWithReasoning("req-1", 2, "visible", "cadena de pensamiento"));
    fx.transport.emit(completed("req-1"));
    const message = fx.lastAssistantMessage();
    expect(message?.content).toBe("visible");
    expect(message?.reasoningContent).toBe("cadena de pensamiento");
    expect(fx.controller.buildRequestHistory(conversation.id)).toEqual([
      { role: "user", content: "hola" },
      { role: "assistant", content: "visible" },
    ]);
  });

  it("en el segundo envío viaja el historial completo en orden, sin duplicar el turno actual y sin razonamiento", async () => {
    const fx = createFixture();
    fx.controller.createConversation({ system: "voz del sistema" });
    const send = startSend(fx, "primera");
    send.ack("req-1");
    await send.promise;
    // El primer asistente responde con razonamiento incluido: el razonamiento
    // queda en el mensaje pero jamás en el historial que viaja al modelo.
    fx.transport.emit(deltaWithReasoning("req-1", 2, "Primera respuesta", "cadena privada"));
    fx.transport.emit(finish("req-1", 3));
    fx.transport.emit(completed("req-1"));

    const send2 = startSend(fx, "segunda");
    // Cronología exacta: system en cabeza, turnos completos, y el turno
    // actual como último `user` una única vez (no duplicado).
    expect(fx.transport.sendInputs[1]).toEqual({
      profileId: "profile-a",
      messages: [
        { role: "system", content: "voz del sistema" },
        { id: ID, role: "user", content: "primera" },
        { id: ID, role: "assistant", content: "Primera respuesta" },
        { id: ID, role: "user", content: "segunda" },
      ],
      stream: true,
      // Sin elección: el backend resuelve el id real contra su `/v1/models`.
      model: null,
    });
    send2.ack("req-2");
    await send2.promise;
    // El turno asistente de "segunda" NO completó. Decisión 93 (T3, pedida
    // por el usuario): antes su `user` seguía viajando («segunda» y
    // «tercera» seguidas); ahora el par incompleto no viaja entero.
    fx.transport.emit(failed("req-2", "streamAborted", "corte del flujo"));

    const send3 = startSend(fx, "tercera");
    expect(fx.transport.sendInputs[2]).toEqual({
      profileId: "profile-a",
      messages: [
        { role: "system", content: "voz del sistema" },
        { id: ID, role: "user", content: "primera" },
        { id: ID, role: "assistant", content: "Primera respuesta" },
        { id: ID, role: "user", content: "tercera" },
      ],
      stream: true,
      model: null,
    });
    send3.ack("req-3");
    await send3.promise;
    fx.transport.emit(completed("req-3"));
  });
});

describe("historial: solo pares completos (decisión 93, T3)", () => {
  /** Turno que termina como se indica; devuelve cuando el terminal llegó. */
  async function turn(
    fx: Fixture,
    requestId: string,
    question: string,
    end: (fx: Fixture) => void,
  ): Promise<void> {
    const send = startSend(fx, question);
    send.ack(requestId);
    await send.promise;
    end(fx);
  }

  const completeWith = (requestId: string, text: string) => (fx: Fixture) => {
    fx.transport.emit(delta(requestId, 2, text));
    fx.transport.emit(finish(requestId, 3));
    fx.transport.emit(completed(requestId));
  };

  function lastSentMessages(fx: Fixture): Array<{ role: string; content: string }> {
    const input = fx.transport.sendInputs[fx.transport.sendInputs.length - 1];
    return (input?.messages ?? []).map(({ role, content }) => ({ role, content }));
  }

  /** Usuario y asistente alternan y el último es la pregunta actual. */
  function expectAlternating(messages: Array<{ role: string }>): void {
    const roles = messages.filter((m) => m.role !== "system").map((m) => m.role);
    roles.forEach((role, index) => expect(role).toBe(index % 2 === 0 ? "user" : "assistant"));
    expect(roles[roles.length - 1]).toBe("user");
  }

  it("respuesta detenida a mitad: no viaja ni la pregunta ni el trozo; en memoria sigue todo", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    await turn(fx, "req-1", "uno", completeWith("req-1", "Respuesta uno"));
    await turn(fx, "req-2", "dos", (f) => {
      f.transport.emit(delta("req-2", 2, "Trozo a medias"));
      f.controller.cancelActive();
      f.transport.emit(cancelled("req-2"));
    });
    expect(fx.lastAssistantMessage()?.phase).toBe("cancelled");

    startSend(fx, "tres");
    expect(lastSentMessages(fx)).toEqual([
      { role: "user", content: "uno" },
      { role: "assistant", content: "Respuesta uno" },
      { role: "user", content: "tres" },
    ]);
    const memory = fx.activeConversation()!.messages.map((m) => m.content);
    expect(memory).toContain("dos");
    expect(memory).toContain("Trozo a medias");
  });

  it("fallida, desconectada o terminada vacía (solo espacios o solo razonamiento): el par no viaja", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    await turn(fx, "req-1", "falla", (f) => {
      f.transport.emit(delta("req-1", 2, "parcial"));
      f.transport.emit(failed("req-1", "streamAborted", "corte"));
    });
    await turn(fx, "req-2", "desconecta", (f) => {
      f.transport.emit(delta("req-2", 2, "parcial"));
      f.transport.emit(disconnected("req-2"));
    });
    await turn(fx, "req-3", "espacios", completeWith("req-3", "   "));
    await turn(fx, "req-4", "solo piensa", (f) => {
      f.transport.emit(deltaReasoningOnly("req-4", 2, "pensamiento"));
      f.transport.emit(completed("req-4"));
    });
    startSend(fx, "ahora");
    expect(lastSentMessages(fx)).toEqual([{ role: "user", content: "ahora" }]);
    expect(fx.activeConversation()!.messages).toHaveLength(10);
  });

  it("respuesta completa cortada por longitud: sí viaja (es una respuesta completa)", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    await turn(fx, "req-1", "larga", (f) => {
      f.transport.emit(delta("req-1", 2, "Cortada a mit"));
      f.transport.emit(finish("req-1", 3, "length"));
      f.transport.emit(completed("req-1"));
    });
    startSend(fx, "sigue");
    expect(lastSentMessages(fx)).toEqual([
      { role: "user", content: "larga" },
      { role: "assistant", content: "Cortada a mit" },
      { role: "user", content: "sigue" },
    ]);
  });

  it("«Reintentar» tras un fallo: la pregunta viaja una sola vez, la última, y el historial alterna", async () => {
    const fx = createFixture();
    fx.controller.createConversation({ system: "voz del sistema" });
    await turn(fx, "req-1", "uno", completeWith("req-1", "Respuesta uno"));
    await turn(fx, "req-2", "repetida", (f) => f.transport.emit(failed("req-2", "x", "y")));
    startSend(fx, "repetida");
    const sent = fx.transport.sendInputs[2]!.messages ?? [];
    expect(sent.filter((m) => m.content === "repetida")).toHaveLength(1);
    expect(sent[0]).toEqual({ role: "system", content: "voz del sistema" });
    expect(sent[sent.length - 1]).toEqual({ id: ID, role: "user", content: "repetida" });
    expectAlternating(sent);
  });

  it("sin pregunta actual (llamada directa): solo los pares completos", async () => {
    const fx = createFixture();
    const conversation = fx.controller.createConversation();
    await turn(fx, "req-1", "uno", completeWith("req-1", "Respuesta uno"));
    await turn(fx, "req-2", "dos", (f) => f.transport.emit(failed("req-2", "x", "y")));
    expect(fx.controller.buildRequestHistory(conversation.id)).toEqual([
      { role: "user", content: "uno" },
      { role: "assistant", content: "Respuesta uno" },
    ]);
  });
});

/* ─────────────── Streaming y métricas ─────────────── */

describe("streaming", () => {
  it("envía el contrato exacto y acumula deltas en orden", async () => {
    const fx = createFixture();
    fx.controller.createConversation({ system: "voz del sistema" });
    const send = startSend(fx, "  cuéntame algo  ");
    // Contrato nuevo (3B.4.1): system en cabeza + turno actual como último
    // `user`, ya incluido en el historial exactamente una vez.
    expect(fx.transport.sendInputs).toEqual([
      {
        profileId: "profile-a",
        messages: [
          { role: "system", content: "voz del sistema" },
          { id: ID, role: "user", content: "cuéntame algo" },
        ],
        stream: true,
        model: null,
      },
    ]);
    send.ack("req-1");
    await send.promise;
    expect(fx.lastAssistantMessage()?.phase).toBe("streaming");

    fx.transport.emit(meta("req-1", 1));
    fx.transport.emit(delta("req-1", 2, "Ho"));
    fx.transport.emit(delta("req-1", 3, "la"));
    const message = fx.lastAssistantMessage();
    expect(message?.content).toBe("Hola");
    expect(message?.deltaCount).toBe(2);
    expect(message?.meta).toEqual({
      chatId: "chat-1",
      model: TEST_MODEL_ID,
      created: 1000,
    });
  });

  it("registra métricas reales cuando el motor las envía", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Hola"));
    fx.transport.emit(
      metrics("req-1", 3, {
        usage: { promptTokens: 10, completionTokens: 5, totalTokens: 15 },
        timings: {
          promptMs: 100,
          promptPerSecond: null,
          promptPerTokenMs: null,
          predictedMs: null,
          predictedPerSecond: null,
          predictedPerTokenMs: null,
        },
      }),
    );
    fx.transport.emit(finish("req-1", 4));
    fx.transport.emit(completed("req-1"));
    const message = fx.lastAssistantMessage();
    expect(message?.usage).toEqual({ promptTokens: 10, completionTokens: 5, totalTokens: 15 });
    // Campos del motor que no llegaron: null (= no disponible), nunca 0.
    expect(message?.timings).toEqual({
      promptMs: 100,
      promptPerSecond: null,
      promptPerTokenMs: null,
      predictedMs: null,
      predictedPerSecond: null,
      predictedPerTokenMs: null,
    });
    expect(message?.finishReason).toBe("stop");
    expect(message?.phase).toBe("completed");
    expect(message?.clientEndedAtMs).toBeTypeOf("number");
    expect(fx.controller.getSnapshot().activeRequestId).toBeNull();
  });

  it("deja las métricas como no disponibles si el motor no las manda", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Hola"));
    fx.transport.emit(completed("req-1"));
    const message = fx.lastAssistantMessage();
    expect(message?.usage).toBeNull();
    expect(message?.timings).toBeNull();
    expect(message?.finishReason).toBeNull();
  });

  it("descarta deltas duplicados (mismo índice)", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Hola"));
    fx.transport.emit(delta("req-1", 2, "Hola"));
    expect(fx.lastAssistantMessage()?.content).toBe("Hola");
    expect(fx.controller.getSnapshot().droppedEvents).toBe(1);
  });

  it("descarta eventos desordenados (índice obsoleto)", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 3, "Mundo"));
    fx.transport.emit(delta("req-1", 2, "Hola"));
    expect(fx.lastAssistantMessage()?.content).toBe("Mundo");
    expect(fx.controller.getSnapshot().droppedEvents).toBe(1);
  });

  it("acumula deltas de solo-razonamiento aparte, sin tocar el contenido visible", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(deltaReasoningOnly("req-1", 2, "Primera parte;"));
    fx.transport.emit(deltaReasoningOnly("req-1", 3, " luego el resto"));
    let message = fx.lastAssistantMessage();
    expect(message?.content).toBe("");
    expect(message?.reasoningContent).toBe("Primera parte; luego el resto");
    // Un fragmento mixto no interrumpe la acumulación en campos separados.
    fx.transport.emit(deltaWithReasoning("req-1", 4, "Vis", "sigue pensando"));
    message = fx.lastAssistantMessage();
    expect(message?.content).toBe("Vis");
    expect(message?.reasoningContent).toBe("Primera parte; luego el restosigue pensando");
    expect(message?.deltaCount).toBe(3);
    expect(message?.phase).toBe("streaming");
  });

  it("rechaza deltas vacíos (contrato: siempre hay contenido o razonamiento)", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit({ type: "delta", requestId: "req-1", index: 2, text: "" });
    fx.transport.emit({ type: "delta", requestId: "req-1", index: 3 });
    expect(fx.lastAssistantMessage()?.content).toBe("");
    expect(fx.lastAssistantMessage()?.deltaCount).toBe(0);
    expect(fx.controller.getSnapshot().droppedEvents).toBe(2);
    // El rechazo no mata el turno: un delta válido posterior sí se aplica.
    fx.transport.emit(delta("req-1", 4, "Válido"));
    expect(fx.lastAssistantMessage()?.content).toBe("Válido");
  });

  it("el resultado no-streaming separa contenido y razonamiento; null declara ausencia", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(
      result("req-1", "Respuesta completa", { reasoningContent: "Razonamiento del motor" }),
    );
    fx.transport.emit(completed("req-1"));
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("completed");
    expect(message?.content).toBe("Respuesta completa");
    expect(message?.reasoningContent).toBe("Razonamiento del motor");

    // `reasoningContent: null` en el resultado es la verdad final del motor:
    // limpia el razonamiento provisional acumulado en el stream.
    const send2 = startSend(fx, "otro");
    send2.ack("req-2");
    await send2.promise;
    fx.transport.emit(deltaReasoningOnly("req-2", 2, "Borrador de stream"));
    fx.transport.emit(result("req-2", "Final"));
    fx.transport.emit(completed("req-2"));
    const second = fx.lastAssistantMessage();
    expect(second?.phase).toBe("completed");
    expect(second?.content).toBe("Final");
    expect(second?.reasoningContent).toBeNull();
  });

  it("rechaza eventos con requestId ajeno", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-ajeno", 2, "intruso"));
    expect(fx.lastAssistantMessage()?.content).toBe("");
    expect(fx.controller.getSnapshot().droppedEvents).toBe(1);
  });

  it("descarta eventos tardíos de una petición ya terminada", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Hola"));
    fx.transport.emit(completed("req-1"));
    fx.transport.emit(delta("req-1", 3, "tardío"));
    fx.transport.emit(completed("req-1"));
    expect(fx.lastAssistantMessage()?.content).toBe("Hola");
    expect(fx.lastAssistantMessage()?.phase).toBe("completed");
    expect(fx.controller.getSnapshot().droppedEvents).toBe(2);
  });

  it("declara (no interpreta) una forma de evento inesperada", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit({ type: "delta" }); // sin requestId: no es del contrato
    fx.transport.emit("cadena suelta");
    expect(fx.controller.getSnapshot().droppedEvents).toBe(2);
    expect(fx.lastAssistantMessage()?.content).toBe("");
  });
});

/* ─────────────── Carrera de eventos IPC (pre-ack) ─────────────── */

describe("carrera started-antes-del-ack", () => {
  it("bufferiza eventos previos al ack y los aplica al confirmarse", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    // El canal gana la carrera: started y delta antes de que send resuelva.
    fx.transport.emit(started("req-1"));
    fx.transport.emit(delta("req-1", 2, "Par"));
    // Nada aplicado todavía: el ack falta y el turno sigue submitting.
    expect(fx.lastAssistantMessage()?.content).toBe("");
    expect(fx.lastAssistantMessage()?.phase).toBe("submitting");
    send.ack("req-1");
    await send.promise;
    expect(fx.lastAssistantMessage()?.content).toBe("Par");
    expect(fx.lastAssistantMessage()?.phase).toBe("streaming");
    expect(fx.controller.getSnapshot().droppedEvents).toBe(0);
  });

  it("aplica un terminal pre-ack de inmediato sin perder el parcial", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    fx.transport.emit(started("req-1"));
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.transport.emit(completed("req-1"));
    // El terminal se aplica YA, sin esperar al ack.
    expect(fx.lastAssistantMessage()?.phase).toBe("completed");
    expect(fx.lastAssistantMessage()?.content).toBe("Parcial");
    expect(fx.lastAssistantMessage()?.requestId).toBe("req-1");
    expect(fx.controller.getSnapshot().activeRequestId).toBeNull();
    send.ack("req-1");
    await send.promise;
    // El ack tardío no reabre ni duplica nada.
    expect(fx.lastAssistantMessage()?.phase).toBe("completed");
    expect(fx.lastAssistantMessage()?.content).toBe("Parcial");
  });

  it("descarta el buffer pre-ack si el ack confirma otro requestId", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    fx.transport.emit(delta("req-fantasma", 2, "X"));
    send.ack("req-real");
    await send.promise;
    expect(fx.lastAssistantMessage()?.content).toBe("");
    expect(fx.lastAssistantMessage()?.requestId).toBe("req-real");
    expect(fx.controller.getSnapshot().droppedEvents).toBe(1);
    // La petición real sí puede escribir después.
    fx.transport.emit(delta("req-real", 3, "Y"));
    expect(fx.lastAssistantMessage()?.content).toBe("Y");
  });

  it("conserva el parcial si el IPC rechaza tras eventos pre-ack", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    fx.transport.emit(started("req-1"));
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.transport.rejectSend({ code: "streamAborted", message: "flujo caído" });
    await send.promise;
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("failed");
    expect(message?.content).toBe("Parcial");
    expect(message?.error).toEqual({ code: "streamAborted", message: "flujo caído" });
  });

  it("acota la memoria: el exceso de eventos pre-ack se descarta y se declara", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    let expected = "";
    for (let i = 0; i < MAX_PRE_ACK_EVENTS; i += 1) {
      const text = `d${i}`;
      expected += text;
      fx.transport.emit(delta("req-1", 2 + i, text));
    }
    fx.transport.emit(delta("req-1", 2 + MAX_PRE_ACK_EVENTS, "desborda"));
    send.ack("req-1");
    await send.promise;
    const message = fx.lastAssistantMessage();
    expect(message?.content).toBe(expected);
    expect(message?.eventsDropped).toBe(true);
    expect(fx.controller.getSnapshot().droppedEvents).toBe(1);
    expect(fx.transport.pendingSends).toBe(0);
    // Leer del snapshot: el árbol es inmutable y la referencia antigua queda
    // obsoleta a propósito.
    expect(fx.activeConversation()?.messages.length).toBe(2);
  });

  it("un terminal tras desbordar el buffer se cierra declarado, nunca como cierre limpio", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    for (let i = 0; i < MAX_PRE_ACK_EVENTS + 2; i += 1) {
      fx.transport.emit(delta("req-1", 2 + i, `d${i}`));
    }
    // El terminal llega pre-ack, con descartes ya acumulados.
    fx.transport.emit(completed("req-1"));
    send.ack("req-1");
    await send.promise;
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("completed");
    // Nunca se presenta como completado limpio: los descartes quedan visibles.
    expect(message?.eventsDropped).toBe(true);
    expect(fx.controller.getSnapshot().droppedEvents).toBe(2);
  });
});

/* ─────────────── Máquina de estados y errores ─────────────── */

describe("máquina de estados", () => {
  it("rechaza una segunda inferencia simultánea (inferenceActive)", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx, "primera");
    await expect(fx.controller.sendMessage({ text: "segunda" })).rejects.toMatchObject({
      code: "inferenceActive",
    });
    expect(fx.transport.sendInputs).toHaveLength(1);
    send.ack("req-1");
    await send.promise;
    // Terminada la primera (terminal del canal, no solo el ack), sí se puede
    // enviar de nuevo.
    fx.transport.emit(completed("req-1"));
    const send2 = startSend(fx, "segunda");
    send2.ack("req-2");
    await send2.promise;
    expect(fx.transport.sendInputs).toHaveLength(2);
  });

  it("cierra como failed con el error IPC estructurado", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    fx.transport.rejectSend({ code: "profileNotRunning", message: "el perfil no está en marcha" });
    await send.promise;
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("failed");
    expect(message?.error).toEqual({
      code: "profileNotRunning",
      message: "el perfil no está en marcha",
    });
    expect(fx.controller.getSnapshot().activeRequestId).toBeNull();
  });

  it("cierra como failed al evento failed del canal, conservando el parcial", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Media "));
    fx.transport.emit(failed("req-1", "httpStatus", "500 del motor"));
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("failed");
    expect(message?.content).toBe("Media ");
    expect(message?.error?.code).toBe("httpStatus");
  });

  it("un terminal disconnected del canal conserva el parcial", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.transport.emit(disconnected("req-1"));
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("disconnected");
    expect(message?.content).toBe("Parcial");
    expect(message?.error?.code).toBe("engineDisconnected");
  });

  it("un motor disponible sin inferencia no alterna ningún turno", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(completed("req-1"));
    fx.controller.handleSupervisorStatus(supervisorStatus());
    expect(fx.lastAssistantMessage()?.phase).toBe("completed");
    expect(fx.controller.getSnapshot().supervisorGeneration).toBe(1);
  });

  it("parada del motor: turno en vuelo cierra como disconnected con el parcial", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.controller.handleSupervisorStatus(
      supervisorStatus({ state: "stopped", active: false, pid: null, profileId: null }),
    );
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("disconnected");
    expect(message?.content).toBe("Parcial");
    expect(message?.error?.code).toBe("engineStopped");
    expect(fx.controller.getSnapshot().activeRequestId).toBeNull();
  });

  it("cambio de generación: turno en vuelo cierra como disconnected", async () => {
    const fx = createFixture({ supervisorGeneration: 1 });
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.controller.handleSupervisorStatus(supervisorStatus({ generation: 2 }));
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("disconnected");
    expect(message?.content).toBe("Parcial");
    expect(message?.error?.code).toBe("generationChanged");
    // La nueva generación queda publicada para el próximo envío.
    expect(fx.controller.getSnapshot().supervisorGeneration).toBe(2);
  });

  it("una vez cerrado el turno por desconexión, los eventos tardíos no reviven nada", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.controller.handleSupervisorStatus(
      supervisorStatus({ state: "stopped", active: false, pid: null }),
    );
    fx.transport.emit(delta("req-1", 3, "independiente"));
    fx.transport.emit(completed("req-1"));
    expect(fx.lastAssistantMessage()?.phase).toBe("disconnected");
    expect(fx.lastAssistantMessage()?.content).toBe("Parcial");
  });
});

/* ─────────────── Cancelación ─────────────── */

describe("cancelación", () => {
  it("cancelación antes del requestId: marca cancelling y dispara al llegar el ack", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    fx.controller.cancelActive();
    expect(fx.lastAssistantMessage()?.phase).toBe("cancelling");
    expect(fx.transport.cancelCalls).toEqual([]); // sin id aún: nada que cancelar
    send.ack("req-1");
    await send.promise;
    await flush();
    expect(fx.transport.cancelCalls).toEqual(["req-1"]);
    fx.transport.emit(cancelled("req-1"));
    expect(fx.lastAssistantMessage()?.phase).toBe("cancelled");
  });

  it("cancelación durante el streaming: el turno solo cierra por el evento terminal", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.controller.cancelActive();
    expect(fx.lastAssistantMessage()?.phase).toBe("cancelling");
    expect(fx.lastAssistantMessage()?.content).toBe("Parcial");
    expect(fx.controller.getSnapshot().activeRequestId).toBe("req-1");
    fx.transport.resolveCancel("req-1", "cancelled");
    await flush();
    // `cancelled` del backend es cierre LOCAL: el turno sigue abierto.
    expect(fx.lastAssistantMessage()?.phase).toBe("cancelling");
    fx.transport.emit(cancelled("req-1"));
    const message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("cancelled");
    expect(message?.content).toBe("Parcial"); // parcial conservado
    expect(message?.clientEndedAtMs).toBeTypeOf("number");
  });

  it("cancelación durante el razonamiento: conserva parcial de contenido y de razonamiento", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(deltaReasoningOnly("req-1", 2, "Pensando en seco;"));
    fx.transport.emit(deltaWithReasoning("req-1", 3, "Parcial", " aún pensando"));
    fx.controller.cancelActive();
    let message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("cancelling");
    expect(message?.content).toBe("Parcial");
    expect(message?.reasoningContent).toBe("Pensando en seco; aún pensando");
    fx.transport.emit(cancelled("req-1"));
    message = fx.lastAssistantMessage();
    expect(message?.phase).toBe("cancelled");
    expect(message?.content).toBe("Parcial");
    expect(message?.reasoningContent).toBe("Pensando en seco; aún pensando");
  });

  it("cancelación repetida solo invoca el IPC una vez", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.controller.cancelActive();
    fx.controller.cancelActive();
    fx.controller.cancelActive();
    expect(fx.transport.cancelCalls).toEqual(["req-1"]);
    fx.transport.emit(cancelled("req-1"));
  });

  it("alreadyCompleted no inventa un final: espera el terminal del canal", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.controller.cancelActive();
    fx.transport.resolveCancel("req-1", "alreadyCompleted");
    await flush();
    // Ni completado fingido ni cancelado fingido: sigue cancelando.
    expect(fx.lastAssistantMessage()?.phase).toBe("cancelling");
    expect(fx.controller.getSnapshot().activeRequestId).toBe("req-1");
    fx.transport.emit(completed("req-1"));
    expect(fx.lastAssistantMessage()?.phase).toBe("completed");
  });

  it("un terminal del canal durante el cancel no se revierte jamás", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.controller.cancelActive();
    fx.transport.emit(cancelled("req-1"));
    fx.transport.resolveCancel("req-1", "alreadyCompleted");
    await flush();
    fx.transport.emit(completed("req-1")); // terminal tardío
    expect(fx.lastAssistantMessage()?.phase).toBe("cancelled");
  });

  it("requestUnknown deja la situación incierta y no libera el turno", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(delta("req-1", 2, "Parcial"));
    fx.controller.cancelActive();
    fx.transport.rejectCancel({ code: "requestUnknown", message: "petición desconocida" });
    await flush();
    const message = fx.lastAssistantMessage();
    expect(message?.cancelUncertain).toBe(true);
    expect(message?.phase).toBe("cancelling"); // incierto ≠ cerrado
    expect(message?.content).toBe("Parcial");
    expect(fx.controller.getSnapshot().activeRequestId).toBe("req-1");
  });

  it("cancelar sin turno activo es no-op", () => {
    const fx = createFixture();
    fx.controller.createConversation();
    expect(() => fx.controller.cancelActive()).not.toThrow();
    expect(fx.transport.cancelCalls).toEqual([]);
  });
});

/* ─────────────── Elección de modelo (2.1E.3B.5.1) ─────────────── */

describe("elección de modelo", () => {
  it("sin elección envía `model: null` (resuelve el backend)", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    expect(fx.transport.sendInputs[0]).toMatchObject({ model: null });
    send.ack("req-1");
    await send.promise;
    expect(fx.controller.selectedModel).toBeNull();
  });

  it("setSelectedModel hace llegar el id exacto al transporte", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    // El id se registra sin validación local: la revalidación la hace
    // siempre el backend contra la lista viva del motor.
    fx.controller.setSelectedModel(TEST_MODEL_ID);
    expect(fx.controller.selectedModel).toBe(TEST_MODEL_ID);
    const send = startSend(fx);
    expect(fx.transport.sendInputs[0]?.model).toBe(TEST_MODEL_ID);
    send.ack("req-1");
    await send.promise;
    fx.transport.emit(completed("req-1"));
    // La elección persiste entre turnos hasta que el motor la invalide.
    const send2 = startSend(fx, "otra vez");
    expect(fx.transport.sendInputs[1]?.model).toBe(TEST_MODEL_ID);
    send2.ack("req-2");
    await send2.promise;
    fx.transport.emit(completed("req-2"));
  });

  it("cambio de generación reinicia la elección", async () => {
    const fx = createFixture({ supervisorGeneration: 1 });
    fx.controller.createConversation();
    fx.controller.setSelectedModel(TEST_MODEL_ID);
    fx.controller.handleSupervisorStatus(supervisorStatus({ generation: 2 }));
    expect(fx.controller.selectedModel).toBeNull();
    const send = startSend(fx);
    expect(fx.transport.sendInputs[0]?.model).toBeNull();
    send.promise.catch(() => undefined);
  });

  it("parada sin cambio de generación también reinicia la elección", () => {
    const fx = createFixture({ supervisorGeneration: 1 });
    fx.controller.setSelectedModel(TEST_MODEL_ID);
    fx.controller.handleSupervisorStatus(
      supervisorStatus({ state: "stopped", active: false, pid: null, profileId: null }),
    );
    expect(fx.controller.selectedModel).toBeNull();
  });

  it("un mismo supervisorGeneration activo no borra la elección", () => {
    const fx = createFixture({ supervisorGeneration: 1 });
    fx.controller.setSelectedModel(TEST_MODEL_ID);
    fx.controller.handleSupervisorStatus(supervisorStatus({ generation: 1 }));
    expect(fx.controller.selectedModel).toBe(TEST_MODEL_ID);
  });
});

/* ─────────────── Ciclo de vida ─────────────── */

describe("ciclo de vida", () => {
  it("dispose cierra el canal y bloquea nuevas operaciones", async () => {
    const fx = createFixture();
    fx.controller.createConversation();
    const send = startSend(fx);
    fx.controller.dispose();
    expect(fx.transport.unsubscribeCount).toBe(1);
    // Un evento posterior al dispose no toca nada.
    fx.transport.emit(delta("req-1", 2, "post-dispose"));
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);
    expect(() => fx.controller.createConversation()).toThrow(/liberado/);
    send.promise.catch(() => undefined);
    expect(fx.controller.disposed).toBe(true);
    // Idempotente.
    fx.controller.dispose();
    expect(fx.transport.unsubscribeCount).toBe(1);
  });

  it("la suscripción al canal se abre una sola vez, en el constructor", () => {
    const fx = createFixture();
    expect(fx.transport.subscribeCount).toBe(1);
    fx.controller.createConversation();
    startSend(fx).promise.catch(() => undefined);
    expect(fx.transport.subscribeCount).toBe(1);
  });
});

/* ─────────────── Persistencia del controlador (2.1E.3B.6.3-B) ─────────────── */

/**
 * Falso `ConversationStoragePort`: registra cada llamada con sus argumentos y
 * su posición global de orden; permite bloquear llamadas (`deferOp`) para
 * reproducir las carreras reales, guionar rechazos por número de llamada
 * (`failCall`) y devuelve ecos fieles de lo recibido cuando la prueba no pide
 * nada distinto. Todo lo que las pruebas afirman sale de estas llamadas.
 */
type FakeOperation = StorageOperation | "status" | "listConversations" | "getConversation";

interface FakeCall {
  operation: FakeOperation;
  args: unknown[];
  /** Posición global de recepción (0-based): el orden exacto del puerto. */
  order: number;
}

const storageErr = (message: string): StorageCommandErrorDto => ({
  code: "storageWriteFailed",
  message,
});

class FakeStoragePort implements ConversationStoragePort {
  readonly calls: FakeCall[] = [];
  readonly appendInputs: NewMessageInputDto[] = [];
  readonly progressInputs: MessageProgressInputDto[] = [];
  readonly finishInputs: MessageFinishInputDto[] = [];
  readonly renameInputs: { conversationId: string; title: string }[] = [];

  private readonly pending = new Map<FakeOperation, { args: unknown[]; settle: (v: unknown) => void }[]>();
  private readonly seq = new Map<FakeOperation, number>();
  private readonly deferred = new Map<FakeOperation, number>();
  private readonly failures = new Map<FakeOperation, Map<number, unknown>>();

  /** Todas las llamadas registradas de una operación, en orden de recepción. */
  callsOf(operation: StorageOperation): FakeCall[] {
    return this.calls.filter((call) => call.operation === operation);
  }

  /** Bloquea las próximas `times` llamadas a esa operación hasta `resolveOp`. */
  deferOp(operation: StorageOperation, times = 1): void {
    this.deferred.set(operation, (this.deferred.get(operation) ?? 0) + times);
  }

  /** Libera la enésima llamada pendiente (1-based) con el eco fiel de lo recibido. */
  resolveOp(operation: StorageOperation, nth = 1): void {
    const queue = this.pending.get(operation) ?? [];
    const item = queue[Math.min(Math.max(nth, 1), queue.length) - 1];
    if (item === undefined) {
      throw new Error(`No hay llamadas pendientes de ${operation}`);
    }
    queue.splice(queue.indexOf(item), 1);
    item.settle(this.echo(operation, item.args));
  }

  /** Guión: la n-ésima llamada a esa operación (1-based por operación) rechaza. */
  failCall(
    operation: StorageOperation,
    callIndex = 1,
    error: unknown = storageErr(`fallo guionado de ${operation}`),
  ): void {
    let byCall = this.failures.get(operation);
    if (byCall === undefined) {
      byCall = new Map<number, unknown>();
      this.failures.set(operation, byCall);
    }
    byCall.set(callIndex, error);
  }

  private record(operation: FakeOperation, args: unknown[]): void {
    this.calls.push({ operation, args, order: this.calls.length });
  }

  /** Respuesta por defecto: eco fiel del DTO recibido (nunca inventada). */
  private echo(operation: StorageOperation, args: unknown[]): unknown {
    switch (operation) {
      case "createConversation": {
        const input = args[0] as NewConversationInputDto;
        const record: ConversationRecordDto = {
          id: input.id,
          title: input.title,
          systemPrompt: input.systemPrompt,
          profileId: input.profileId,
          modelId: input.modelId,
          createdAtMs: input.createdAtMs,
          updatedAtMs: input.updatedAtMs,
        };
        return record;
      }
      case "appendMessage": {
        const input = args[1] as NewMessageInputDto;
        const record: MessageRecordDto = {
          id: input.id,
          conversationId: String(args[0]),
          seq: 1,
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
        return record;
      }
      case "renameConversation":
      case "deleteConversation":
        return true;
      default:
        // saveProgress/finishMessage: valor de retorno que el controlador ignora.
        return undefined;
    }
  }

  private invoke<T>(operation: StorageOperation, args: unknown[]): Promise<T> {
    this.record(operation, args);
    const callNumber = (this.seq.get(operation) ?? 0) + 1;
    this.seq.set(operation, callNumber);
    const failure = this.failures.get(operation)?.get(callNumber);
    if (failure !== undefined) {
      return Promise.reject(failure);
    }
    if ((this.deferred.get(operation) ?? 0) > 0) {
      this.deferred.set(operation, (this.deferred.get(operation) ?? 0) - 1);
      return new Promise<T>((resolve) => {
        const queue = this.pending.get(operation) ?? [];
        this.pending.set(operation, queue);
        queue.push({ args, settle: (value) => resolve(value as T) });
      });
    }
    return Promise.resolve(this.echo(operation, args) as T);
  }

  status = (): Promise<StorageStatusDto> => {
    this.record("status", []);
    return Promise.resolve({ available: true, schemaVersion: 1, error: null });
  };

  listConversations = (): Promise<ConversationSummaryDto[]> => {
    this.record("listConversations", []);
    return Promise.resolve([]);
  };

  getConversation = (conversationId: string): Promise<ConversationWithMessagesDto | null> => {
    this.record("getConversation", [conversationId]);
    return Promise.resolve(null);
  };

  createConversation = (input: NewConversationInputDto): Promise<ConversationRecordDto> =>
    this.invoke("createConversation", [input]);

  renameConversation = (conversationId: string, newTitle: string): Promise<boolean> => {
    this.renameInputs.push({ conversationId, title: newTitle });
    return this.invoke("renameConversation", [conversationId, newTitle]);
  };

  deleteConversation = (conversationId: string): Promise<boolean> =>
    this.invoke("deleteConversation", [conversationId]);

  appendMessage = (
    conversationId: string,
    input: NewMessageInputDto,
  ): Promise<MessageRecordDto> => {
    this.appendInputs.push({ ...input });
    return this.invoke("appendMessage", [conversationId, input]);
  };

  saveProgress = (
    messageId: string,
    input: MessageProgressInputDto,
  ): Promise<MessageRecordDto> => {
    this.progressInputs.push({ ...input });
    return this.invoke("saveProgress", [messageId, input]);
  };

  finishMessage = (messageId: string, input: MessageFinishInputDto): Promise<MessageRecordDto> => {
    this.finishInputs.push({ ...input });
    return this.invoke("finishMessage", [messageId, input]);
  };
}

interface PersistentFixture {
  controller: ConversationController;
  transport: FakeTransport;
  storage: FakeStoragePort;
  activeConversation: () => ConversationSnapshot["conversations"][number];
  /** Ids de los mensajes asistente que el puerto recibió (en orden real). */
  assistantIds: () => string[];
}

function createPersistentFixture(profileId = "profile-a"): PersistentFixture {
  const transport = new FakeTransport();
  const storage = new FakeStoragePort();
  const controller = new ConversationController({
    transport,
    profileId,
    storage,
    // T0.I1 (D4): el modo persistido exige una puerta real de historial.
    // Esta fixture prueba las reglas de arranque y persistencia del turno,
    // no la puerta: un stub permisivo (siempre `null` = utilizable) no
    // altera ninguna aserción. Stub de prueba; nunca composición de
    // producción.
    historyGate: () => null,
  });
  return {
    controller,
    transport,
    storage,
    activeConversation: () => {
      const snapshot = controller.getSnapshot();
      const conversation = snapshot.conversations.find(
        (c) => c.id === snapshot.activeConversationId,
      );
      if (conversation === undefined) throw new Error("no hay conversación activa");
      return conversation;
    },
    assistantIds: () =>
      storage
        .callsOf("appendMessage")
        .map((call) => call.args[1] as NewMessageInputDto)
        .filter((input) => input.role === "assistant")
        .map((input) => input.id),
  };
}

/** Drena micro/macro-tareas: las cadenas FIFO avanzan en microtareas y el
 *  transporte falso resuelve en ellas; dos turnos cubren encadenamientos. */
async function drain(): Promise<void> {
  await flush();
  await flush();
}

/** Envío con persistencia: el `catch` silenció rechazos si la prueba no los
 *  espera; la prueba que sí los quiere los observa en esta misma promesa. */
function persistentSend(fx: PersistentFixture, text = "hola"): Promise<void> {
  const promise = fx.controller.sendMessage({ text });
  promise.catch(() => undefined);
  return promise;
}

/** Arranque de turno hasta el ack: gate superado (`send` ya invocado). */
async function ackTurn(fx: PersistentFixture, text = "hola", requestId = "req-1") {
  const before = fx.transport.sendInputs.length;
  const promise = persistentSend(fx, text);
  await drain();
  // El gate de persistencia ya superó: hay exactamente un envío nuevo en curso.
  expect(fx.transport.sendInputs.length).toBe(before + 1);
  fx.transport.resolveSend(requestId);
  await promise;
  await drain();
  const conversation = fx.activeConversation();
  expect(lastAssistant(conversation?.messages ?? [])?.requestId).toBe(requestId);
}

describe("persistencia: arranque del turno", () => {
  it("sin puerto inyectado declara la persistencia desactivada (modo memoria)", async () => {
    const transport = new FakeTransport();
    const controller = new ConversationController({ transport, profileId: "profile-a" });
    expect(controller.getSnapshot().persistence).toEqual({ enabled: false, lastFailure: null });

    controller.createConversation();
    const send = controller.sendMessage({ text: "hola" });
    transport.resolveSend("req-1");
    await send;
    transport.emit(delta("req-1", 2, "Hola"));
    transport.emit(completed("req-1"));

    // Comportamiento idéntico a 3B.4 y jamás se afirma «guardado».
    expect(controller.getSnapshot().persistence).toEqual({ enabled: false, lastFailure: null });
    const messages = controller.getSnapshot().conversations[0].messages;
    expect(messages).toHaveLength(2);
    expect(controller.getSnapshot().conversations[0].persisted).toBe(false);
    expect(lastAssistant(messages)?.content).toBe("Hola");
  });

  it("orden fijo del arranque: conversación → usuario → asistente 'submitting' → envío", async () => {
    const fx = createPersistentFixture();
    const conversation = fx.controller.createConversation();

    const send = persistentSend(fx);
    // El gate bloquea por adelantado: sin confirmación del almacén no se envía.
    expect(fx.transport.sendInputs).toHaveLength(0);

    await drain();
    expect(fx.transport.sendInputs).toHaveLength(1);

    // Orden global: el `create` encabeza y el usuario precede al asistente.
    const operations = fx.storage.calls.map((call) => call.operation);
    expect(operations.slice(0, 3)).toEqual([
      "createConversation",
      "appendMessage",
      "appendMessage",
    ]);
    expect(fx.storage.callsOf("createConversation")).toHaveLength(1);
    expect(fx.storage.callsOf("appendMessage")).toHaveLength(2);

    const createInput = fx.storage.callsOf("createConversation")[0]
      .args[0] as NewConversationInputDto;
    expect(createInput.id).toBe(conversation.id);
    expect(createInput.title).toBe("Nueva conversación");
    expect(createInput.systemPrompt).toBeNull();
    expect(createInput.profileId).toBe("profile-a");

    const [userInput, assistantInput] = fx.storage.callsOf("appendMessage").map(
      (call) => call.args[1] as NewMessageInputDto,
    );
    expect(userInput.role).toBe("user");
    expect(userInput.content).toBe("hola");
    expect(userInput.status).toBeNull(); // el rol usuario no tiene fase
    expect(userInput.reasoningContent).toBeNull();
    expect(userInput.requestId).toBeNull();
    expect(assistantInput.role).toBe("assistant");
    expect(assistantInput.content).toBe("");
    expect(assistantInput.status).toBe("submitting"); // no terminal al nacer
    expect(assistantInput.profileId).toBe("profile-a");
    expect(assistantInput.id).not.toBe(userInput.id);

    // `persisted` SOLO de la confirmación del almacén.
    expect(fx.activeConversation().persisted).toBe(true);

    fx.transport.resolveSend("req-1");
    await send;
    fx.transport.emit(completed("req-1"));
    await drain();
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    expect(fx.storage.callsOf("finishMessage")[0].args[0]).toBe(assistantInput.id);
  });

  it("el gate espera a un almacén lento sin duplicar el create", async () => {
    const fx = createPersistentFixture();
    fx.storage.deferOp("createConversation");
    const conversation = fx.controller.createConversation();
    const send = persistentSend(fx, "primera");

    await drain();
    // El intento anticipado y el gate comparten UNA sola llamada en curso.
    expect(fx.storage.callsOf("createConversation")).toHaveLength(1);
    expect(fx.transport.sendInputs).toHaveLength(0);
    expect(fx.activeConversation().messages).toHaveLength(0);
    expect(fx.activeConversation().persisted).toBe(false);

    fx.storage.resolveOp("createConversation");
    await drain();
    expect(fx.storage.callsOf("createConversation")).toHaveLength(1); // jamás un segundo create
    expect(fx.transport.sendInputs).toHaveLength(1);
    expect(fx.activeConversation().messages).toHaveLength(2);
    expect(fx.activeConversation().persisted).toBe(true);
    // Título derivado del primer mensaje, propagado al almacén (nació con el antiguo).
    expect(fx.activeConversation().title).toBe("primera");
    expect(fx.storage.renameInputs).toEqual([
      { conversationId: conversation.id, title: "primera" },
    ]);

    // Completar el turno pendiente y verificar su persistencia terminal.
    fx.transport.resolveSend("req-1");
    await send;
    fx.transport.emit(completed("req-1"));
    await drain();
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
  });

  it("rechaza un segundo envío mientras el gate de persistencia sigue pendiente", async () => {
    const fx = createPersistentFixture();
    fx.storage.deferOp("createConversation");
    fx.controller.createConversation();
    const first = persistentSend(fx, "primera");
    await drain();
    expect(fx.storage.callsOf("createConversation")).toHaveLength(1);
    expect(fx.storage.callsOf("appendMessage")).toHaveLength(0);
    expect(fx.transport.sendInputs).toHaveLength(0);

    // Observamos el resultado sin esperar indefinidamente una promesa que,
    // si existe una carrera, podría quedar bloqueada en el mismo gate.
    let secondOutcome: unknown = "pending";
    void persistentSend(fx, "segunda").then(
      () => { secondOutcome = "fulfilled"; },
      (error: unknown) => { secondOutcome = error; },
    );
    await drain();
    expect(secondOutcome).toMatchObject({ code: "inferenceActive" });
    expect(fx.storage.callsOf("appendMessage")).toHaveLength(0);
    expect(fx.transport.sendInputs).toHaveLength(0);

    fx.storage.resolveOp("createConversation");
    await drain();
    expect(fx.storage.callsOf("createConversation")).toHaveLength(1);
    expect(fx.storage.callsOf("appendMessage")).toHaveLength(2);
    expect(fx.transport.sendInputs).toHaveLength(1);
    expect(fx.activeConversation().messages).toHaveLength(2);
    expect(fx.activeConversation().messages[0].content).toBe("primera");
    expect(fx.activeConversation().title).toBe("primera");

    fx.transport.resolveSend("req-1");
    await first;
    fx.transport.emit(completed("req-1"));
    await drain();
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
  });

  it("si la persistencia inicial falla, el envío se rechaza sin tocar el motor", async () => {
    const fx = createPersistentFixture();
    fx.storage.failCall("createConversation", 1, storageErr("intento anticipado"));
    fx.storage.failCall("createConversation", 2, storageErr("intento del gate"));
    const conversation = fx.controller.createConversation();
    await drain();
    expect(fx.activeConversation().persisted).toBe(false);

    let caught: unknown;
    try {
      await fx.controller.sendMessage({ text: "hola" });
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(ConversationControllerError);
    expect((caught as ConversationControllerError).code).toBe("storageFailed");
    expect(fx.transport.sendInputs).toHaveLength(0);
    expect(fx.activeConversation().messages).toHaveLength(0);
    expect(fx.storage.callsOf("appendMessage")).toHaveLength(0);

    // El fallo se DECLARA tipado, separado de los errores de inferencia.
    const failure = fx.controller.getSnapshot().persistence.lastFailure;
    expect(failure).toMatchObject({
      operation: "createConversation",
      conversationId: conversation.id,
      messageId: null,
    });
    expect(failure?.error).toEqual({ code: "storageWriteFailed", message: "intento del gate" });
  });

  it("tras un fallo se reintenta una vez y tras el éxito no vuelve a crear", async () => {
    const fx = createPersistentFixture();
    fx.storage.failCall("createConversation", 1, storageErr("intento anticipado"));
    fx.controller.createConversation();
    await drain();

    const send1 = persistentSend(fx, "primera");
    await drain();
    expect(fx.transport.sendInputs).toHaveLength(1); // el reintento del gate superó
    fx.transport.resolveSend("req-1");
    await send1;
    fx.transport.emit(completed("req-1"));
    await drain();

    const send2 = persistentSend(fx, "segunda");
    await drain();
    fx.transport.resolveSend("req-2");
    await send2;
    fx.transport.emit(completed("req-2"));
    await drain();

    // Un intento fallido + uno acertado; nunca dos en paralelo ni un tercero.
    expect(fx.storage.callsOf("createConversation")).toHaveLength(2);
    expect(fx.storage.callsOf("appendMessage")).toHaveLength(4);
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(2);
    expect(fx.activeConversation().persisted).toBe(true);
  });

  it("el fallo del append de usuario no escribe el asistente ni inicia el envío", async () => {
    const fx = createPersistentFixture();
    fx.storage.failCall("appendMessage", 1, storageErr("append de usuario"));
    fx.controller.createConversation();

    let caught: unknown;
    try {
      await fx.controller.sendMessage({ text: "hola" });
    } catch (error) {
      caught = error;
    }
    expect((caught as ConversationControllerError).code).toBe("storageFailed");
    expect(fx.storage.callsOf("appendMessage")).toHaveLength(1); // ni se intentó el asistente
    expect(fx.transport.sendInputs).toHaveLength(0);
    expect(fx.activeConversation().messages).toHaveLength(0);
    const attempted = fx.storage.callsOf("appendMessage")[0].args[1] as NewMessageInputDto;
    expect(attempted.role).toBe("user");
    const failure = fx.controller.getSnapshot().persistence.lastFailure;
    expect(failure).toMatchObject({ operation: "appendMessage", messageId: attempted.id });
  });

  it("el fallo del append de asistente deja usuario persistido: estado parcial declarado", async () => {
    const fx = createPersistentFixture();
    fx.storage.failCall("appendMessage", 2, storageErr("append de asistente"));
    fx.controller.createConversation();

    let caught: unknown;
    try {
      await fx.controller.sendMessage({ text: "hola" });
    } catch (error) {
      caught = error;
    }
    expect((caught as ConversationControllerError).code).toBe("storageFailed");
    // Divergencia DECLARADA (las ops IPC separadas no son transacción): el
    // usuario llegó al almacén y el asistente no; la memoria NO quedó a medias
    // y el motor no se tocó. La reconciliación es 2.1E.3B.6.4.
    const appends = fx.storage.callsOf("appendMessage").map(
      (call) => call.args[1] as NewMessageInputDto,
    );
    expect(appends).toHaveLength(2);
    expect(appends[0].role).toBe("user");
    expect(appends[1].role).toBe("assistant");
    expect(fx.transport.sendInputs).toHaveLength(0);
    expect(fx.activeConversation().messages).toHaveLength(0);
    const failure = fx.controller.getSnapshot().persistence.lastFailure;
    expect(failure).toMatchObject({ operation: "appendMessage", messageId: appends[1].id });
  });
});

describe("persistencia: progreso durante el streaming", () => {
  it("el progreso se escribe solo en grupos de PROGRESS_FLUSH_EVERY, nunca por token", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);

    for (let index = 2; index <= PROGRESS_FLUSH_EVERY; index += 1) {
      fx.transport.emit(delta("req-1", index, "x"));
    }
    await drain();
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(0);
    fx.transport.emit(delta("req-1", PROGRESS_FLUSH_EVERY + 1, "x"));
    await drain();
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1);
    const progressInput = fx.storage.progressInputs[0];
    expect(progressInput.content).toBe("x".repeat(PROGRESS_FLUSH_EVERY));
    expect(progressInput.status).toBe("streaming");
    expect(progressInput.requestId).toBe("req-1");
    expect(progressInput.profileId).toBe("profile-a");
    expect(progressInput.modelId).toBeNull(); // el motor aún no informó `meta`
    expect(progressInput.usage).toBeNull(); // nada inventado: no llegaron métricas

    fx.transport.emit(completed("req-1"));
    await drain();
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1); // sin extra en el terminal
    expect(fx.storage.finishInputs[0].content).toBe("x".repeat(PROGRESS_FLUSH_EVERY));
  });

  it("el grupo lleva contenido, razonamiento y métricas reales del motor", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);

    const usage = { promptTokens: 10, completionTokens: 20, totalTokens: 30 };
    const timings = {
      promptMs: 100,
      promptPerSecond: null,
      promptPerTokenMs: null,
      predictedMs: null,
      predictedPerSecond: null,
      predictedPerTokenMs: null,
    };
    let index = 2;
    fx.transport.emit(meta("req-1", index));
    index += 1;
    fx.transport.emit(metrics("req-1", index, { usage, timings }));
    index += 1;
    const half = PROGRESS_FLUSH_EVERY / 2;
    for (let i = 0; i < half; i += 1) {
      fx.transport.emit(delta("req-1", index, "a"));
      index += 1;
    }
    for (let i = 0; i < half; i += 1) {
      fx.transport.emit(deltaReasoningOnly("req-1", index, "b"));
      index += 1;
    }
    // El delta 32 (de solo razonamiento) cierra el grupo.
    await drain(); // La cola FIFO invoca el puerto de forma asíncrona.
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1);
    const progressInput = fx.storage.progressInputs[0];
    expect(progressInput.content).toBe("a".repeat(half));
    expect(progressInput.reasoningContent).toBe("b".repeat(half));
    expect(progressInput.usage).toEqual(usage); // métricas reales, no estimadas
    expect(progressInput.timings).toEqual(timings);
    expect(progressInput.modelId).toBe(TEST_MODEL_ID); // modelo real informado en `meta`
  });

  it("las escrituras de un mismo mensaje se serializan: nada adelanta a un progreso bloqueado", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);

    fx.storage.deferOp("saveProgress");
    for (let index = 2; index <= PROGRESS_FLUSH_EVERY + 1; index += 1) {
      fx.transport.emit(delta("req-1", index, "x"));
    }
    await drain(); // Deja que el primer grupo llegue al puerto bloqueado.
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1); // iniciada, bloqueada
    fx.transport.emit(delta("req-1", PROGRESS_FLUSH_EVERY + 2, "x")); // delta 33
    fx.transport.emit(completed("req-1"));
    await drain();
    // El terminal ESPERA su turno en la cadena FIFO del mensaje.
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(0);

    fx.storage.resolveOp("saveProgress");
    await drain();
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    const progressOrder = fx.storage.callsOf("saveProgress")[0].order;
    const finishOrder = fx.storage.callsOf("finishMessage")[0].order;
    expect(progressOrder).toBeLessThan(finishOrder);
    // El progreso conservó el corte de 32; el terminal llevó el estado final.
    expect(fx.storage.progressInputs[0].content).toBe("x".repeat(PROGRESS_FLUSH_EVERY));
    expect(fx.storage.finishInputs[0].content).toBe("x".repeat(PROGRESS_FLUSH_EVERY + 1));
  });

  it("cancelar fuerza el vuelco del grupo pendiente antes del terminal", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);

    for (let index = 2; index <= 6; index += 1) {
      fx.transport.emit(delta("req-1", index, "x"));
    }
    await drain(); // Comprueba también que no se encoló una escritura prematura.
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(0); // 5 deltas: sin grupo

    fx.controller.cancelActive();
    await drain();
    expect(fx.transport.cancelCalls).toEqual(["req-1"]);
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1); // vuelco forzado
    expect(fx.storage.progressInputs[0].content).toBe("xxxxx");
    expect(fx.storage.progressInputs[0].status).toBe("cancelling");

    fx.transport.emit(cancelled("req-1"));
    await drain();
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    expect(fx.storage.callsOf("saveProgress")[0].order).toBeLessThan(
      fx.storage.callsOf("finishMessage")[0].order,
    );
    expect(fx.storage.finishInputs[0].status).toBe("cancelled");
    expect(fx.storage.finishInputs[0].content).toBe("xxxxx");
  });

  it("un progreso tardío no puede sobrescribir el terminal: la puerta lo omite", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);

    fx.storage.deferOp("saveProgress");
    for (let index = 2; index <= PROGRESS_FLUSH_EVERY + 1; index += 1) {
      fx.transport.emit(delta("req-1", index, "x"));
    }
    await drain(); // El grupo 1 debe haber llegado al puerto antes del terminal.
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1); // iniciado, bloqueado
    for (let index = PROGRESS_FLUSH_EVERY + 2; index <= 2 * PROGRESS_FLUSH_EVERY + 1; index += 1) {
      fx.transport.emit(delta("req-1", index, "x"));
    } // grupo 2: encolado detrás
    fx.transport.emit(completed("req-1")); // terminal: cierra la puerta
    await drain();
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1);
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(0);

    fx.storage.resolveOp("saveProgress");
    await drain();
    // El grupo 2 jamás llegó al puerto: el terminal ya estaba encolado.
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1);
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    // El terminal escribió el estado FINAL completo de memoria (64 deltas).
    expect(fx.storage.finishInputs[0].content).toBe("x".repeat(2 * PROGRESS_FLUSH_EVERY));
  });
});

describe("persistencia: estados terminales", () => {
  it("el terminal failed persiste parcial, razonamiento, métricas y modelo reales", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);

    const usage = { promptTokens: 10, completionTokens: 5, totalTokens: 15 };
    const timings = {
      promptMs: 100,
      promptPerSecond: null,
      promptPerTokenMs: null,
      predictedMs: null,
      predictedPerSecond: null,
      predictedPerTokenMs: null,
    };
    fx.transport.emit(meta("req-1", 2));
    fx.transport.emit(delta("req-1", 3, "ab"));
    fx.transport.emit(delta("req-1", 4, "ab"));
    fx.transport.emit(deltaReasoningOnly("req-1", 5, "piensa"));
    fx.transport.emit(metrics("req-1", 6, { usage, timings }));
    fx.transport.emit(failed("req-1", "streamAborted", "el flujo se abortó"));
    await drain();

    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    expect(fx.storage.callsOf("finishMessage")[0].args[0]).toBe(fx.assistantIds()[0]);
    // Estado completo leído de memoria en el instante de la escritura: parcial
    // conservado, métricas reales del motor, error del terminal. Nada inventado.
    expect(fx.storage.finishInputs[0]).toEqual({
      status: "failed",
      content: "abab",
      reasoningContent: "piensa",
      requestId: "req-1",
      profileId: "profile-a",
      modelId: TEST_MODEL_ID,
      finishReason: null,
      error: { code: "streamAborted", message: "el flujo se abortó" },
      usage,
      timings,
    });
  });

  it("el terminal completed lleva el motivo real y null donde no llegó nada", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);

    fx.transport.emit(delta("req-1", 2, "ok"));
    fx.transport.emit(finish("req-1", 3));
    fx.transport.emit(completed("req-1"));
    await drain();

    expect(fx.storage.finishInputs[0]).toEqual({
      status: "completed",
      content: "ok",
      reasoningContent: null, // el motor no informó razonamiento
      requestId: "req-1",
      profileId: "profile-a",
      modelId: null, // ningún `meta` llegó: no se inventa
      finishReason: "stop",
      error: null,
      usage: null, // métricas no enviadas: null, nunca 0
      timings: null,
    });
  });

  it("la parada del motor persiste el disconnect con su error y el parcial", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);
    fx.transport.emit(delta("req-1", 2, "parcial"));

    fx.controller.handleSupervisorStatus(
      supervisorStatus({ state: "stopped", active: false, pid: null, profileId: null }),
    );
    await drain();

    expect(fx.storage.finishInputs[0].status).toBe("disconnected");
    expect(fx.storage.finishInputs[0].content).toBe("parcial");
    expect(fx.storage.finishInputs[0].error).toEqual({
      code: "engineStopped",
      message: "El servicio gestionado se detuvo con la inferencia en curso.",
    });
  });

  it("el terminal se persiste una sola aunque el canal envíe dos", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);
    fx.transport.emit(delta("req-1", 2, "z"));
    fx.transport.emit(failed("req-1", "streamAborted", "primero"));
    fx.transport.emit(completed("req-1")); // terminal duplicado: descartado en memoria
    await drain();

    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    expect(fx.storage.finishInputs[0].status).toBe("failed");
    expect(fx.storage.finishInputs[0].error).toEqual({
      code: "streamAborted",
      message: "primero",
    });
  });

  it("el terminal pre-ack se persiste al confirmarse, sin perder el parcial", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    const send = persistentSend(fx);
    await drain(); // gate superado: el turno ya existe en memoria y en el almacén
    expect(fx.transport.sendInputs).toHaveLength(1);

    fx.transport.resolveSend("req-1");
    fx.transport.emit(delta("req-1", 2, "previo"));
    fx.transport.emit(failed("req-1", "streamAborted", "cierre pre-ack"));
    await send;
    await drain();

    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    expect(fx.storage.finishInputs[0].status).toBe("failed");
    expect(fx.storage.finishInputs[0].content).toBe("previo");
    expect(fx.storage.finishInputs[0].error).toEqual({
      code: "streamAborted",
      message: "cierre pre-ack",
    });
  });

  it("los eventos tardíos de una petición terminada no escriben en el almacén", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx);
    fx.transport.emit(delta("req-1", 2, "final"));
    fx.transport.emit(completed("req-1"));
    await drain();
    const callsAfterTerminal = fx.storage.calls.length;

    fx.transport.emit(delta("req-1", 3, "tardío"));
    fx.transport.emit(completed("req-1"));
    await drain();

    expect(fx.storage.calls.length).toBe(callsAfterTerminal); // ninguna escritura nueva
    expect(fx.storage.finishInputs[0].content).toBe("final"); // intacta
  });

  it("el fallo de un grupo de progreso no mata el stream y el terminal reintroduce los datos", async () => {
    const fx = createPersistentFixture();
    fx.storage.failCall("saveProgress", 1, storageErr("grupo de progreso"));
    fx.controller.createConversation();
    await ackTurn(fx);

    for (let index = 2; index <= PROGRESS_FLUSH_EVERY + 1; index += 1) {
      fx.transport.emit(delta("req-1", index, "x"));
    }
    await drain();
    // El fallo se declara pero no aborta la inferencia en memoria.
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1);
    expect(fx.controller.getSnapshot().persistence.lastFailure).toMatchObject({
      operation: "saveProgress",
      messageId: fx.assistantIds()[0],
    });
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(0);

    fx.transport.emit(completed("req-1"));
    await drain();
    // La escritura terminal lleva el contenido COMPLETO: el progreso perdido
    // queda reintroducido (sin reintento inmediato del grupo).
    expect(fx.storage.callsOf("saveProgress")).toHaveLength(1); // sin reintento
    expect(fx.storage.finishInputs[0].content).toBe("x".repeat(PROGRESS_FLUSH_EVERY));

    // El arranque del siguiente turno, al superar el gate, limpia el último
    // fallo: `lastFailure` describe el estado actual, no el histórico.
    const send2 = persistentSend(fx, "siguiente");
    await drain();
    expect(fx.controller.getSnapshot().persistence.lastFailure).toBeNull();
    fx.transport.resolveSend("req-2");
    await send2;
  });

  it("el fallo del terminal se declara sin reintento: terminal vivo en memoria", async () => {
    const fx = createPersistentFixture();
    fx.storage.failCall("finishMessage", 1, storageErr("cierre terminal"));
    fx.controller.createConversation();
    await ackTurn(fx);
    fx.transport.emit(completed("req-1"));
    await drain();

    // Divergencia DECLARADA: fase terminal en memoria, posiblemente no terminal
    // en el almacén (reconciliación: 2.1E.3B.6.4). Un solo intento, sin reintentos.
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1);
    await drain();
    expect(fx.storage.callsOf("finishMessage")).toHaveLength(1); // jamás un segundo reintento
    expect(fx.controller.getSnapshot().persistence.lastFailure).toMatchObject({
      operation: "finishMessage",
      messageId: fx.assistantIds()[0],
    });
    const message = lastAssistant(fx.activeConversation().messages);
    expect(message?.phase).toBe("completed"); // la UI no se queda colgada
  });
});

describe("persistencia: metadatos y ciclo de vida", () => {
  it("el renombrado se propaga una sola vez por título (sin renombres redundantes)", async () => {
    const fx = createPersistentFixture();
    const conversation = fx.controller.createConversation();
    await ackTurn(fx, "hola");
    fx.transport.emit(completed("req-1"));
    await drain();
    // Título derivado del primer mensaje, propagado al almacén tras el `create`.
    expect(fx.storage.renameInputs).toEqual([
      { conversationId: conversation.id, title: "hola" },
    ]);

    fx.controller.renameConversation(conversation.id, "Nuevo nombre");
    await drain();
    expect(fx.storage.renameInputs).toEqual([
      { conversationId: conversation.id, title: "hola" },
      { conversationId: conversation.id, title: "Nuevo nombre" },
    ]);
    // Mismo título otra vez: ningún rename adicional (no se escribe sin necesidad).
    fx.controller.renameConversation(conversation.id, "Nuevo nombre");
    await drain();
    expect(fx.storage.renameInputs).toHaveLength(2);
  });

  it("el borrado elimina en el almacén después de la memoria (orden declarado)", async () => {
    const fx = createPersistentFixture();
    const conversation = fx.controller.createConversation();
    await ackTurn(fx);
    fx.transport.emit(completed("req-1"));
    await drain();

    fx.controller.deleteConversation(conversation.id);
    // Primero la memoria: el snapshot local ya no la muestra.
    expect(fx.controller.getSnapshot().conversations).toHaveLength(0);
    await drain();
    expect(fx.storage.callsOf("deleteConversation")).toHaveLength(1);
    expect(fx.storage.callsOf("deleteConversation")[0].args[0]).toBe(conversation.id);
    // Última operación recibida: coherente con el orden declarado.
    expect(fx.storage.calls[fx.storage.calls.length - 1].operation).toBe("deleteConversation");
  });

  it("la borrada con inferencia en curso no se elimina en ninguna capa", async () => {
    const fx = createPersistentFixture();
    const conversation = fx.controller.createConversation();
    persistentSend(fx);
    await drain(); // turno en vuelo, sin ack

    expect(() => fx.controller.deleteConversation(conversation.id)).toThrow(
      ConversationControllerError,
    );
    await drain();
    expect(fx.storage.callsOf("deleteConversation")).toHaveLength(0);
    expect(fx.controller.getSnapshot().conversations).toHaveLength(1);
  });

  it("sin hidratación (3B.6.4): el controlador nunca consulta el almacén", async () => {
    const fx = createPersistentFixture();
    fx.controller.createConversation();
    await ackTurn(fx, "primera");
    fx.transport.emit(delta("req-1", 2, "ya"));
    fx.transport.emit(completed("req-1"));
    await drain();

    const operations = [...new Set(fx.storage.calls.map((call) => call.operation))].sort();
    // Solo escrituras: jamás `status`, `listConversations` ni `getConversation`.
    // Este bloque introduce el puerto; la lectura corresponde a 2.1E.3B.6.4.
    // (`renameConversation` aparece porque el título derivado del primer
    // mensaje diverge del con el que nació la creación anticipada.)
    expect(operations).toEqual([
      "appendMessage",
      "createConversation",
      "finishMessage",
      "renameConversation",
    ]);
  });

  it("el segundo turno no reescribe la conversación ni repite pares de mensajes", async () => {
    const fx = createPersistentFixture();
    const conversation = fx.controller.createConversation();
    await ackTurn(fx, "primera");
    fx.transport.emit(completed("req-1"));
    await drain();

    await ackTurn(fx, "segunda", "req-2");
    fx.transport.emit(completed("req-2"));
    await drain();

    const appends = fx.storage.callsOf("appendMessage").map(
      (call) => call.args[1] as NewMessageInputDto,
    );
    expect(fx.storage.callsOf("createConversation")).toHaveLength(1); // jamás un duplicado
    expect(appends).toHaveLength(4);
    expect(appends.map((input) => input.role)).toEqual(["user", "assistant", "user", "assistant"]);
    expect(appends[0].content).toBe("primera");
    expect(appends[2].content).toBe("segunda");
    expect(appends[1].id).not.toBe(appends[3].id); // ids distintos por turno
    // Cada turno cerró SU mensaje, con el id exacto recibido en el append.
    const assistantIds = fx.assistantIds();
    expect(fx.storage.callsOf("finishMessage").map((call) => call.args[0])).toEqual(assistantIds);
    // Y el título sigue sin requerir renombres (ya estaba derivado).
    expect(fx.storage.renameInputs).toEqual([
      { conversationId: conversation.id, title: "primera" },
    ]);
  });
});
