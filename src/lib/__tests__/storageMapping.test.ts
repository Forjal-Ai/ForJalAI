/**
 * Mapeo del almacén al modelo de conversaciones (Fase 2.1E.3B.6.4-A, T2).
 *
 * Son pruebas PURAS de `storageMapping.ts`: no hay transporte falso ni IPC,
 * solo filas del almacén construidas a mano con la forma exacta que declara
 * `storage.ts` (espejo de `src-tauri/src/storage/types.rs`). Lo que se fija:
 *
 * - Viajan TODOS los campos que el contrato sí transporta (ids, títulos,
 *   fechas, orden `seq`, roles, contenido, razonamiento, modelo/perfil,
 *   métricas, errores, motivo de cierre, `null` reales) y los estados
 *   terminales se conservan como terminales.
 * - Lo que el contrato NO transporta se declara ausente (`null`), nunca se
 *   rellena con un cero que parecería una medición.
 * - Un estado no terminal queda marcado como candidato de reconciliación sin
 *   afirmar que el turno siguiera vivo ni que el contenido esté completo.
 * - Las anomalías se enumeran en vez de corregirse en silencio.
 * - Pureza: la entrada se congela y no se muta; la salida no comparte
 *   referencias con ella.
 */

import { describe, expect, it } from "vitest";
import {
  assistantOf,
  isHydratedPhaseTerminal,
  mapStoredAssistantMessage,
  mapStoredConversation,
  mapStoredConversations,
  mapStoredMessage,
  mapStoredUserMessage,
  sortMessagesBySeq,
} from "../storageMapping";
import type { MessageRecordDto, StoredMessageStatusDto } from "../storage";

/** Congela en profundidad: si el mapeo escribiera sobre la entrada, el modo
 *  estricto lanzaría y la pureza quedaría rota en la propia prueba. */
function deepFreeze<T>(value: T): T {
  Object.freeze(value);
  for (const nested of Object.values(value as Record<string, unknown>)) {
    if (typeof nested === "object" && nested !== null) deepFreeze(nested);
  }
  return value;
}

/** Fila de mensaje con los `NULL` por defecto del store. */
function row(
  overrides: Partial<MessageRecordDto> & Pick<MessageRecordDto, "id" | "seq" | "role">,
): MessageRecordDto {
  return {
    conversationId: "conv-1",
    content: "",
    reasoningContent: null,
    status: null,
    requestId: null,
    profileId: null,
    modelId: null,
    finishReason: null,
    error: null,
    usage: null,
    timings: null,
    createdAtMs: 1000,
    ...overrides,
  };
}

/** Conversación con dos turnos completos (usuario + asistente terminal). */
function completedFixture() {
  return deepFreeze({
    id: "conv-1",
    title: "Revisión del informe",
    systemPrompt: "Eres un revisor.",
    profileId: "profile-a",
    modelId: "qwen3.8-flash",
    createdAtMs: 1000,
    updatedAtMs: 9000,
    messages: [
      row({ id: "msg-1", seq: 1, role: "user", content: "hola", createdAtMs: 2000 }),
      row({
        id: "msg-2",
        seq: 2,
        role: "assistant",
        content: "respuesta completa",
        reasoningContent: "razonamiento del motor",
        status: "completed",
        requestId: "req-1",
        profileId: "profile-a",
        modelId: "qwen3.8-flash",
        finishReason: "stop",
        usage: { promptTokens: 10, completionTokens: 20, totalTokens: 30 },
        timings: {
          promptMs: 100,
          promptPerSecond: 100,
          promptPerTokenMs: 10,
          predictedMs: 400,
          predictedPerSecond: 50,
          predictedPerTokenMs: 20,
        },
        createdAtMs: 2000,
      }),
    ],
  });
}

describe("mapStoredConversation: campos que el contrato sí transporta", () => {
  it("conserva identidad, título, system, fechas y perfil tal como están", () => {
    const hydrated = mapStoredConversation(completedFixture());

    expect(hydrated.id).toBe("conv-1");
    expect(hydrated.title).toBe("Revisión del informe");
    // `systemPrompt` (almacén) → `system` (modelo interno): solo cambia el nombre.
    expect(hydrated.system).toBe("Eres un revisor.");
    expect(hydrated.createdAtMs).toBe(1000);
    expect(hydrated.updatedAtMs).toBe(9000);
    expect(hydrated.profileId).toBe("profile-a");
    expect(hydrated.modelId).toBe("qwen3.8-flash");
    // La fuente ES el almacén: la creación está confirmada por lectura.
    expect(hydrated.persisted).toBe(true);
  });

  it("viajan todos los campos de cada mensaje, en el orden seq del almacén", () => {
    const hydrated = mapStoredConversation(completedFixture());
    expect(hydrated.messages.map((message) => message.id)).toEqual(["msg-1", "msg-2"]);
    expect(hydrated.messages.map((message) => message.role)).toEqual(["user", "assistant"]);

    expect(hydrated.messages[0]).toEqual({
      id: "msg-1",
      role: "user",
      content: "hola",
      createdAtMs: 2000,
    });

    const asistente = assistantOf(hydrated.messages, 1);
    expect(asistente.content).toBe("respuesta completa");
    expect(asistente.reasoningContent).toBe("razonamiento del motor");
    expect(asistente.requestId).toBe("req-1");
    expect(asistente.profileId).toBe("profile-a");
    expect(asistente.phase).toBe("completed");
    expect(asistente.finishReason).toBe("stop");
    expect(asistente.usage).toEqual({
      promptTokens: 10,
      completionTokens: 20,
      totalTokens: 30,
    });
    expect(asistente.timings).toEqual({
      promptMs: 100,
      promptPerSecond: 100,
      promptPerTokenMs: 10,
      predictedMs: 400,
      predictedPerSecond: 50,
      predictedPerTokenMs: 20,
    });
  });

  it("ordena por seq una lista desordenada y lo DECLARA sin perder filas", () => {
    const fixture = deepFreeze({
      ...completedFixture(),
      messages: [
        row({ id: "msg-2", seq: 2, role: "assistant", status: "completed" }),
        row({ id: "msg-3", seq: 3, role: "user", content: "siguiente" }),
        row({ id: "msg-1", seq: 1, role: "user", content: "hola" }),
      ],
    });
    const hydrated = mapStoredConversation(fixture);

    expect(hydrated.messages.map((message) => message.id)).toEqual(["msg-1", "msg-2", "msg-3"]);
    expect(hydrated.anomalies).toEqual([
      { code: "messagesOutOfOrder", conversationId: "conv-1" },
    ]);
  });

  it("no muta la entrada aunque la lista llegue desordenada", () => {
    const original = [
      row({ id: "msg-2", seq: 2, role: "assistant", status: "completed" }),
      row({ id: "msg-1", seq: 1, role: "user", content: "hola" }),
    ];
    const frozen = deepFreeze(original);
    const before = JSON.parse(JSON.stringify(frozen));
    const sorted = sortMessagesBySeq(frozen);

    expect(sorted.map((message) => message.id)).toEqual(["msg-1", "msg-2"]);
    expect(sorted).not.toBe(frozen); // copia, nunca la misma referencia
    expect(frozen.map((message) => message.id)).toEqual(["msg-2", "msg-1"]);
    expect(frozen).toEqual(before);
  });

  it("una conversación vacía se mapea vacía, con la creación confirmada", () => {
    const hydrated = mapStoredConversation(
      deepFreeze({
        id: "conv-empty",
        title: "Sin mensajes",
        systemPrompt: null,
        profileId: null,
        modelId: null,
        createdAtMs: 5,
        updatedAtMs: 5,
        messages: [],
      }),
    );
    expect(hydrated.messages).toEqual([]);
    expect(hydrated.needsReconciliation).toEqual([]);
    expect(hydrated.anomalies).toEqual([]);
    expect(hydrated.system).toBeNull();
    expect(hydrated.profileId).toBeNull();
    expect(hydrated.persisted).toBe(true);
  });
});

describe("mapStoredConversation: estados terminales y no terminales", () => {
  const terminalStatuses: StoredMessageStatusDto[] = [
    "completed",
    "cancelled",
    "failed",
    "disconnected",
  ];

  it.each(terminalStatuses)("conserva %s como terminal, con su motivo y su error", (status) => {
    const fixture = deepFreeze({
      ...completedFixture(),
      messages: [
        row({
          id: "msg-x",
          seq: 1,
          role: "assistant",
          content: status === "completed" ? "entero" : "parcial",
          status,
          finishReason: status === "completed" ? "stop" : "interrupted",
          error: status === "failed" ? { code: "unreachable", message: "motor caído" } : null,
        }),
      ],
    });
    const hydrated = mapStoredConversation(fixture);
    const asistente = assistantOf(hydrated.messages, 0);

    expect(asistente.phase).toBe(status);
    expect(isHydratedPhaseTerminal(asistente.phase)).toBe(true);
    expect(asistente.finishReason).toBe(status === "completed" ? "stop" : "interrupted");
    expect(asistente.error).toEqual(
      status === "failed" ? { code: "unreachable", message: "motor caído" } : null,
    );
    expect(asistente.content).toBe(status === "completed" ? "entero" : "parcial");
    // Ningún terminal queda como candidato de reconciliación.
    expect(hydrated.needsReconciliation).toEqual([]);
    expect(hydrated.anomalies).toEqual([]);
  });

  it.each(["submitting", "streaming", "cancelling"] as const)(
    "declara %s candidato de reconciliación sin inventar su desenlace",
    (status) => {
      const fixture = deepFreeze({
        ...completedFixture(),
        messages: [
          row({
            id: "msg-live",
            seq: 1,
            role: "assistant",
            content: "texto parcial",
            status,
            requestId: "req-live",
          }),
        ],
      });
      const hydrated = mapStoredConversation(fixture);
      const asistente = assistantOf(hydrated.messages, 0);

      expect(hydrated.needsReconciliation).toEqual(["msg-live"]);
      expect(asistente.phase).toBe(status);
      expect(isHydratedPhaseTerminal(asistente.phase)).toBe(false);
      // El cierre no ocurrió: no hay motivo ni error que inventar.
      expect(asistente.finishReason).toBeNull();
      expect(asistente.error).toBeNull();
      // El contenido parcial se conserva tal cual: ni se completa ni se descarta.
      expect(asistente.content).toBe("texto parcial");
    },
  );

  it("mezcla turnos terminales e interrumpidos y solo marca los segundos", () => {
    const fixture = deepFreeze({
      ...completedFixture(),
      messages: [
        row({ id: "msg-1", seq: 1, role: "user", content: "a" }),
        row({ id: "msg-2", seq: 2, role: "assistant", status: "completed" }),
        row({ id: "msg-3", seq: 3, role: "user", content: "b" }),
        row({ id: "msg-4", seq: 4, role: "assistant", status: "streaming" }),
      ],
    });
    const hydrated = mapStoredConversation(fixture);

    // Solo mensajes de asistente: los usuario no tienen estado que reconciliar.
    expect(hydrated.needsReconciliation).toEqual(["msg-4"]);
    expect(hydrated.messages).toHaveLength(4);
  });
});

describe("mapStoredConversation: lo que el contrato no transporta", () => {
  it("las observaciones del cliente son null, nunca 0", () => {
    const hydrated = mapStoredConversation(completedFixture());
    const asistente = assistantOf(hydrated.messages, 1);

    // Un `0` aquí parecería «0 deltas medidos» o «el turno duró 0 ms».
    expect(asistente.clientStartedAtMs).toBeNull();
    expect(asistente.clientEndedAtMs).toBeNull();
    expect(asistente.deltaCount).toBeNull();
    expect(asistente.cancelUncertain).toBeNull();
    expect(asistente.eventsDropped).toBeNull();
  });

  it("los null reales del almacén se conservan como null", () => {
    const fixture = deepFreeze({
      ...completedFixture(),
      messages: [
        row({
          id: "msg-plain",
          seq: 1,
          role: "assistant",
          content: "sin métricas",
          status: "completed",
        }),
      ],
    });
    const asistente = assistantOf(mapStoredConversation(fixture).messages, 0);

    expect(asistente.reasoningContent).toBeNull();
    expect(asistente.requestId).toBeNull();
    expect(asistente.profileId).toBeNull();
    expect(asistente.usage).toBeNull();
    expect(asistente.timings).toBeNull();
    expect(asistente.error).toBeNull();
    expect(asistente.meta).toBeNull();
  });

  it("meta se reconstruye desde modelId y solo aporta el modelo conocido", () => {
    const asistente = assistantOf(mapStoredConversation(completedFixture()).messages, 1);
    // El escritor guarda `message.meta?.model ?? null`: ida y vuelta exacta.
    expect(asistente.meta).toEqual({ chatId: null, model: "qwen3.8-flash", created: null });
  });

  it("mapStoredMessage lanza ante un rol que el contrato no define", () => {
    const broken = {
      ...row({ id: "msg-x", seq: 1, role: "user" }),
      role: "system",
    } as unknown as MessageRecordDto;
    expect(() => mapStoredMessage(broken)).toThrow(/rol de mensaje no reconocido/);
  });

  it("los mapeos sueltos de fila devuelven el mismo modelo que el conversacional", () => {
    const fixture = completedFixture();
    const hydrated = mapStoredConversation(fixture);
    expect(mapStoredUserMessage(fixture.messages[0])).toEqual(hydrated.messages[0]);
    expect(mapStoredAssistantMessage(fixture.messages[1])).toEqual(hydrated.messages[1]);
  });
});

describe("mapStoredConversation: anomalías declaradas, jamás corregidas", () => {
  it("declara el asistente sin estado y lo deja candidato de reconciliación", () => {
    const fixture = deepFreeze({
      ...completedFixture(),
      messages: [row({ id: "msg-lost", seq: 1, role: "assistant", content: "¿?" })],
    });
    const hydrated = mapStoredConversation(fixture);

    expect(hydrated.anomalies).toEqual([
      { code: "assistantStatusMissing", conversationId: "conv-1", messageId: "msg-lost" },
    ]);
    const asistente = assistantOf(hydrated.messages, 0);
    expect(asistente.phase).toBeNull();
    expect(isHydratedPhaseTerminal(asistente.phase)).toBe(false);
    // La fila no se descarta: el contenido recuperable sigue visible.
    expect(asistente.content).toBe("¿?");
    expect(hydrated.needsReconciliation).toEqual(["msg-lost"]);
  });

  it("declara el usuario con estado y lo omite del modelo (no tiene fase)", () => {
    const fixture = deepFreeze({
      ...completedFixture(),
      messages: [
        row({ id: "msg-user", seq: 1, role: "user", content: "hola", status: "streaming" }),
      ],
    });
    const hydrated = mapStoredConversation(fixture);

    expect(hydrated.anomalies).toEqual([
      {
        code: "userWithStatus",
        conversationId: "conv-1",
        messageId: "msg-user",
        status: "streaming",
      },
    ]);
    // El modelo de usuario no tiene fase: el dato imposible se declara, no se
    // propaga ni se convierte en un turno de asistente.
    expect(hydrated.messages[0]).toEqual({
      id: "msg-user",
      role: "user",
      content: "hola",
      createdAtMs: 1000,
    });
    expect(hydrated.needsReconciliation).toEqual([]);
  });

  it("declara las filas de otra conversación, los seq repetidos y los ids repetidos", () => {
    const fixture = deepFreeze({
      ...completedFixture(),
      messages: [
        row({ id: "msg-1", seq: 1, role: "user", content: "propio" }),
        row({
          id: "msg-foreign",
          seq: 2,
          role: "user",
          content: "ajeno",
          conversationId: "conv-2",
        }),
        row({ id: "msg-1", seq: 2, role: "assistant", status: "completed" }),
      ],
    });
    const hydrated = mapStoredConversation(fixture);
    const codes = hydrated.anomalies.map((anomaly) => anomaly.code);

    expect(codes).toContain("messageFromOtherConversation");
    expect(codes).toContain("duplicateSeq");
    expect(codes).toContain("duplicateMessageId");
    // Nada se descarta ni se renumera: las tres filas siguen en el modelo.
    expect(hydrated.messages).toHaveLength(3);
    expect(hydrated.anomalies.find((anomaly) => anomaly.code === "duplicateSeq")).toEqual({
      code: "duplicateSeq",
      conversationId: "conv-1",
      seq: 2,
      messageIds: ["msg-foreign", "msg-1"],
    });
    // El orden entre empates es el de llegada (sort estable), y queda declarado.
    expect(hydrated.messages.map((message) => message.id)).toEqual([
      "msg-1",
      "msg-foreign",
      "msg-1",
    ]);
  });
});

describe("pureza del mapeo", () => {
  it("no comparte referencias con la entrada: mutar la salida no toca las filas", () => {
    const fixture = completedFixture();
    const hydrated = mapStoredConversation(fixture);

    const asistente = assistantOf(hydrated.messages, 1);
    expect(asistente.usage).not.toBeNull();
    asistente.usage!.promptTokens = 999;
    asistente.meta = null;

    expect(fixture.messages[1].usage).toEqual({
      promptTokens: 10,
      completionTokens: 20,
      totalTokens: 30,
    });
    // Y dos mapeos sucesivos son independientes entre sí.
    const again = assistantOf(mapStoredConversation(fixture).messages, 1);
    expect(again.usage?.promptTokens).toBe(10);
    expect(again.meta).toEqual({ chatId: null, model: "qwen3.8-flash", created: null });
  });

  it("es determinista: dos mapeos de la misma entrada son estructuralmente iguales", () => {
    const fixture = completedFixture();
    expect(mapStoredConversation(fixture)).toEqual(mapStoredConversation(fixture));
  });

  it("mapStoredConversations conserva el orden y aísla las anomalías por conversación", () => {
    const broken = deepFreeze({
      id: "conv-2",
      title: "Interrumpida",
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1,
      updatedAtMs: 2,
      messages: [
        row({
          id: "m-1",
          seq: 1,
          role: "assistant",
          status: "streaming",
          conversationId: "conv-2",
        }),
      ],
    });
    const hydrated = mapStoredConversations([completedFixture(), broken]);

    expect(hydrated.map((conversation) => conversation.id)).toEqual(["conv-1", "conv-2"]);
    expect(hydrated[0].needsReconciliation).toEqual([]);
    expect(hydrated[0].anomalies).toEqual([]);
    expect(hydrated[1].needsReconciliation).toEqual(["m-1"]);
    expect(hydrated[1].anomalies).toEqual([]);
    expect(hydrated[1].messages).toHaveLength(1);
  });

  it("isHydratedPhaseTerminal no da por terminal un estado ausente", () => {
    expect(isHydratedPhaseTerminal("completed")).toBe(true);
    expect(isHydratedPhaseTerminal("cancelled")).toBe(true);
    expect(isHydratedPhaseTerminal("failed")).toBe(true);
    expect(isHydratedPhaseTerminal("disconnected")).toBe(true);
    expect(isHydratedPhaseTerminal("submitting")).toBe(false);
    expect(isHydratedPhaseTerminal("streaming")).toBe(false);
    expect(isHydratedPhaseTerminal("cancelling")).toBe(false);
    expect(isHydratedPhaseTerminal(null)).toBe(false);
  });
});
