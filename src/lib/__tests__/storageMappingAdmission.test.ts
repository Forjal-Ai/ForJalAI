/**
 * Admisión de conversaciones leídas del almacén (Fase 2.1E.3B.6.4-A.1, B).
 *
 * Pruebas PURAS de `admitHydratedConversation`: no hay transporte falso ni IPC,
 * solo filas construidas a mano que se mapean con `mapStoredConversation` y se
 * someten a admisión. Lo que se fija es la frontera entre lo tolerable y lo que
 * no puede entrar en la historia operativa:
 *
 * - Un orden `seq` invertido se CORRIGE y se DECLARA: la conversación se admite.
 * - Todo lo demás es defecto bloqueante: id leído ≠ id pedido, mensajes de otra
 *   conversación, ids de mensaje repetidos, `seq` repetido, y estados
 *   incompatibles con el rol (asistente sin estado, usuario con estado).
 * - Un rechazo NO expone la conversación: no hay forma práctica de usar sus
 *   filas por accidente (ni historial, ni modelo, ni reconciliación).
 * - Un solo defecto mínimo rechaza la conversación ENTERA: no hay admisión
 *   parcial, porque media fila admisible ya sería un historial falso.
 * - Un estado no terminal válido (submitting/streaming/cancelling) sigue siendo
 *   candidato de reconciliación tras admitir, y su `phase` sigue siendo el valor
 *  leído: la admisión jamás inventa un estado ausente ni lo completa.
 * - Pureza: la entrada se congela y no se muta; los arrays del veredicto son
 *   copias, no referencias compartidas con el modelo leído.
 */

import { describe, expect, it } from "vitest";
import {
  admitHydratedConversation,
  assistantOf,
  mapStoredConversation,
  type AdmissionDefect,
  type HydratedConversationDto,
} from "../storageMapping";
import type { MessageRecordDto } from "../storage";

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

/** Conversación válida por defecto: un turno completo terminado. */
function validFixture(
  overrides: (Partial<MessageRecordDto> & Pick<MessageRecordDto, "id" | "seq" | "role">)[] = [],
  conversationOverrides: Partial<{ id: string; messages: MessageRecordDto[] }> = {},
) {
  return deepFreeze({
    id: conversationOverrides.id ?? "conv-1",
    title: "Revisión del informe",
    systemPrompt: null,
    profileId: "profile-a",
    modelId: null,
    createdAtMs: 1000,
    updatedAtMs: 9000,
    messages: [
      row({ id: "msg-1", seq: 1, role: "user", content: "hola" }),
      row({ id: "msg-2", seq: 2, role: "assistant", content: "respuesta", status: "completed" }),
      ...overrides.map((override) => row(override)),
    ],
    ...conversationOverrides,
  });
}

function admit(fixture: ReturnType<typeof validFixture>, requestedId = "conv-1") {
  return admitHydratedConversation(mapStoredConversation(fixture), requestedId);
}

function defectCodes(verdict: ReturnType<typeof admit>): AdmissionDefect["code"][] {
  if (verdict.admitted) return [];
  return verdict.defects.map((defect) => defect.code);
}

/** Estrecha el veredicto al caso rechazado (el compilador no deduce desde
 *  un `expect`, así que el propio veredicto lo afirma). */
function rejected(verdict: ReturnType<typeof admit>) {
  if (verdict.admitted) throw new Error("debería rechazarse");
  return verdict;
}

describe("admitHydratedConversation: lo que se admite", () => {
  it("admite una conversación íntegra y la expone sin alterar", () => {
    const conversation = mapStoredConversation(validFixture());
    const verdict = admitHydratedConversation(conversation, "conv-1");

    expect(verdict.admitted).toBe(true);
    if (!verdict.admitted) throw new Error("debería admitirse");
    expect(verdict.conversation).toBe(conversation);
    expect(verdict.declared).toEqual([]);
    expect(verdict.conversation.messages.map((message) => message.id)).toEqual([
      "msg-1",
      "msg-2",
    ]);
  });

  it("admite una conversación vacía (leer una fila sin mensajes no es un defecto)", () => {
    const verdict = admit(
      validFixture([], { messages: [] }),
    );
    expect(verdict.admitted).toBe(true);
    if (!verdict.admitted) throw new Error("debería admitirse");
    expect(verdict.conversation.messages).toEqual([]);
    expect(verdict.conversation.needsReconciliation).toEqual([]);
  });

  it("un orden seq invertido se corrige y se declara, y la conversación se admite", () => {
    const verdict = admit(
      validFixture([], {
        messages: [
          row({ id: "msg-2", seq: 2, role: "assistant", status: "completed" }),
          row({ id: "msg-1", seq: 1, role: "user" }),
        ],
      }),
    );

    expect(verdict.admitted).toBe(true);
    if (!verdict.admitted) throw new Error("debería admitirse");
    expect(verdict.conversation.messages.map((message) => message.id)).toEqual([
      "msg-1",
      "msg-2",
    ]);
    expect(verdict.declared).toEqual([{ code: "messagesOutOfOrder", conversationId: "conv-1" }]);
    // La anomalía sigue declarada en el propio modelo leído (no se borra).
    expect(verdict.conversation.anomalies).toEqual(verdict.declared);
  });

  it.each(["submitting", "streaming", "cancelling"] as const)(
    "un estado no terminal %s admitido sigue siendo candidato de reconciliación",
    (status) => {
      const verdict = admit(validFixture([{ id: "msg-3", seq: 3, role: "assistant", status }]));

      expect(verdict.admitted).toBe(true);
      if (!verdict.admitted) throw new Error("debería admitirse");
      expect(verdict.conversation.needsReconciliation).toEqual(["msg-3"]);
      // `phase` es el valor leído, ni completado ni inventado.
      const assistant = assistantOf(verdict.conversation.messages, 2);
      expect(assistant.phase).toBe(status);
    },
  );
});

describe("admitHydratedConversation: lo que se rechaza", () => {
  it("rechaza una fila cuyo id no es el que se pidió, y declara ambos ids", () => {
    const verdict = admit(validFixture(), "conv-otro");

    expect(verdict.admitted).toBe(false);
    if (verdict.admitted) throw new Error("debería rechazarse");
    expect(verdict.requestedId).toBe("conv-otro");
    expect(verdict.conversationId).toBe("conv-1");
    expect(verdict.defects).toEqual([
      { code: "conversationIdMismatch", conversationId: "conv-1", requestedId: "conv-otro" },
    ]);
  });

  it("rechaza un mensaje que pertenece a otra conversación", () => {
    const verdict = admit(validFixture([{ id: "msg-9", seq: 3, role: "user", conversationId: "conv-2" }]));

    expect(verdict.admitted).toBe(false);
    if (verdict.admitted) throw new Error("debería rechazarse");
    expect(verdict.defects).toEqual([
      {
        code: "messageFromOtherConversation",
        conversationId: "conv-1",
        messageId: "msg-9",
        recordConversationId: "conv-2",
      },
    ]);
  });

  it("rechaza ids de mensaje repetidos (la clave primaria del store no lo permite)", () => {
    const verdict = admit(
      validFixture([], {
        messages: [
          row({ id: "msg-1", seq: 1, role: "user" }),
          row({ id: "msg-1", seq: 2, role: "assistant", status: "completed" }),
        ],
      }),
    );

    expect(defectCodes(verdict)).toEqual(["duplicateMessageId"]);
  });

  it("rechaza seq repetidos: el orden entre esas filas no está definido", () => {
    const verdict = admit(
      validFixture([], {
        messages: [
          row({ id: "msg-1", seq: 1, role: "user" }),
          row({ id: "msg-2", seq: 1, role: "user" }),
        ],
      }),
    );

    expect(verdict.admitted).toBe(false);
    expect(rejected(verdict).defects).toEqual([
      { code: "duplicateSeq", conversationId: "conv-1", seq: 1, messageIds: ["msg-1", "msg-2"] },
    ]);
  });

  it("rechaza un asistente sin estado (la regla del store exige estado por rol)", () => {
    const verdict = admit(
      validFixture([], {
        messages: [row({ id: "msg-1", seq: 1, role: "assistant", status: null })],
      }),
    );

    expect(verdict.admitted).toBe(false);
    expect(rejected(verdict).defects).toEqual([
      { code: "assistantStatusMissing", conversationId: "conv-1", messageId: "msg-1" },
    ]);
  });

  it("rechaza un usuario con estado (el rol usuario no admite estado)", () => {
    const verdict = admit(
      validFixture([], {
        messages: [row({ id: "msg-1", seq: 1, role: "user", status: "completed" })],
      }),
    );

    expect(verdict.admitted).toBe(false);
    expect(rejected(verdict).defects).toEqual([
      {
        code: "userWithStatus",
        conversationId: "conv-1",
        messageId: "msg-1",
        status: "completed",
      },
    ]);
  });

  it("un solo defecto mínimo rechaza la conversación entera (no hay admisión parcial)", () => {
    const verdict = admit(validFixture([{ id: "msg-3", seq: 3, role: "assistant", status: null }]));

    expect(verdict.admitted).toBe(false);
    if (verdict.admitted) throw new Error("debería rechazarse");
    expect(verdict.defects).toHaveLength(1);
    // Y no se filtra nada usable de la conversación: ni filas, ni candidatos.
    expect(verdict).not.toHaveProperty("conversation");
    expect(verdict).not.toHaveProperty("needsReconciliation");
    expect(JSON.stringify(verdict)).not.toContain("msg-2");
  });

  it("enumera TODOS los defectos, no solo el primero", () => {
    const verdict = admit(
      validFixture([], {
        messages: [
          row({ id: "msg-1", seq: 1, role: "assistant", status: null }),
          row({ id: "msg-2", seq: 1, role: "user", status: "completed" }),
          row({ id: "msg-2", seq: 2, role: "user", conversationId: "conv-3" }),
        ],
      }),
      "conv-4",
    );

    expect(verdict.admitted).toBe(false);
    if (verdict.admitted) throw new Error("debería rechazarse");
    expect(defectCodes(verdict).sort()).toEqual(
      [
        "conversationIdMismatch",
        "messageFromOtherConversation",
        "assistantStatusMissing",
        "duplicateSeq",
        "duplicateMessageId",
        "userWithStatus",
      ].sort(),
    );
    // Ninguna anomalía tolerable en este guion: el orden declarado queda vacío.
    expect(verdict.declared).toEqual([]);
  });
});

describe("admitHydratedConversation: pureza", () => {
  it("no muta el modelo leído (entrada congelada) y devuelve arrays propios", () => {
    const conversation: HydratedConversationDto = mapStoredConversation(
      validFixture([], {
        messages: [
          row({ id: "msg-2", seq: 2, role: "assistant", status: "completed" }),
          row({ id: "msg-1", seq: 1, role: "user" }),
        ],
      }),
    );
    const frozen = deepFreeze(conversation);
    const before = JSON.parse(JSON.stringify(frozen));

    const verdict = admitHydratedConversation(frozen, "conv-1");
    expect(verdict.admitted).toBe(true);
    if (!verdict.admitted) throw new Error("debería admitirse");
    expect(verdict.declared).not.toBe(frozen.anomalies);
    expect(frozen).toEqual(before);

    const rejected = admitHydratedConversation(frozen, "otra");
    expect(rejected.admitted).toBe(false);
    if (rejected.admitted) throw new Error("debería rechazarse");
    expect(rejected.defects).not.toBe(frozen.anomalies);
    expect(frozen).toEqual(before);
  });
});
