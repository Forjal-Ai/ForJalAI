/**
 * T0.I1 — Protección obligatoria del historial:fail-fast declarado del
 * `ConversationController` (`storageGateMissing`).
 *
 * Defecto que estas pruebas fijan: el controlador PODÍA construirse con un
 * puerto de persistencia y SIN una puerta de historial funcional. En ese
 * estado un controlador persistido iniciaba turnos sobre un histórico cuya
 * fiabilidad nadie había declarado (no hidratar, en lectura, registro ausente,
 * admisión rechazada, candidatos de reconciliación o lectura fallida).
 *
 * Contrato (T0.I1):
 * - Tipos: `ConversationControllerOptions` es una unión discriminada por
 *   `storage`; la rama persistida exige `historyGate: HistoryGate`. La prueba
 *   negativa de compilador vive en `historyGateGuard.types.ts` (la verifica
 *   `tsc`, no Vitest).
 * - Runtime: el constructor rechaza con `storageGateMissing` (error tipado
 *   `ConversationControllerError`) toda construcción con puerto cuya puerta
 *   no sea REALMENTE una función —se comprueba `typeof`, no «distinto de
 *   null»: un cast o un llamador JS pueden mentir—. La validación ocurre
 *   antes de suscribirse al canal: una construcción rechazada no deja
 *   efectos.
 * - Modo memoria conservado: sin puerto nada se persiste y
 *   `persistence.enabled` lo declara; la puerta sigue siendo opcional (un
 *   hidratador sin puerto puede cablearse para declarar
 *   `historyStorageUnavailable`, composición existente de T3).
 *
 * Los stubs que AUTORIZAN el envío (`() => null`) viven solo en los fixtures
 * de este archivo: no son el mecanismo de composición de producción.
 */

import { describe, expect, it } from "vitest";
import {
  ConversationController,
  ConversationControllerError,
  type ConversationControllerOptions,
  type HistoryGate,
  type HistoryVerdict,
} from "../inferenceController";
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
  StorageStatusDto,
} from "../storage";
import { FakeTransport, flush } from "./inferenceTestKit";

/* ─────────────── Puerto falso mínimo de registro ─────────────── */

/**
 * Puerto de persistencia mínimo para el contrato de construcción: registra
 * CADA llamada y responde con DTOs válidos en el camino feliz. No guioniza
 * reglas del almacén: eso pertenece a las suites de identidad y persistencia;
 * aquí solo se observa SI y CUÁNDO se escribe.
 */
class RecordingStoragePort implements ConversationStoragePort {
  readonly calls: { operation: string }[] = [];

  private record(operation: string): void {
    this.calls.push({ operation });
  }

  countOf(operation: string): number {
    return this.calls.filter((call) => call.operation === operation).length;
  }

  status = async (): Promise<StorageStatusDto> => {
    this.record("status");
    return { available: true, schemaVersion: 1, error: null };
  };

  listConversations = async (): Promise<ConversationSummaryDto[]> => {
    this.record("listConversations");
    return [];
  };

  getConversation = async (): Promise<ConversationWithMessagesDto | null> => {
    this.record("getConversation");
    return null;
  };

  createConversation = async (
    input: NewConversationInputDto,
  ): Promise<ConversationRecordDto> => {
    this.record("createConversation");
    return {
      id: input.id,
      title: input.title,
      systemPrompt: input.systemPrompt,
      profileId: input.profileId,
      modelId: input.modelId,
      createdAtMs: input.createdAtMs,
      updatedAtMs: input.updatedAtMs,
    };
  };

  renameConversation = async (): Promise<boolean> => {
    this.record("renameConversation");
    return true;
  };

  deleteConversation = async (): Promise<boolean> => {
    this.record("deleteConversation");
    return true;
  };

  appendMessage = async (
    conversationId: string,
    input: NewMessageInputDto,
  ): Promise<MessageRecordDto> => {
    this.record("appendMessage");
    return {
      id: input.id,
      conversationId,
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
  };

  saveProgress = async (
    messageId: string,
    input: MessageProgressInputDto,
  ): Promise<MessageRecordDto> => {
    this.record("saveProgress");
    return {
      id: messageId,
      conversationId: "",
      seq: 1,
      role: "assistant",
      content: input.content ?? "",
      reasoningContent: input.reasoningContent,
      status: input.status,
      requestId: null,
      profileId: null,
      modelId: null,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
      createdAtMs: 0,
    };
  };

  finishMessage = async (
    messageId: string,
    input: MessageFinishInputDto,
  ): Promise<MessageRecordDto> => {
    this.record("finishMessage");
    return {
      id: messageId,
      conversationId: "",
      seq: 1,
      role: "assistant",
      content: input.content,
      reasoningContent: input.reasoningContent,
      status: input.status,
      requestId: null,
      profileId: null,
      modelId: null,
      finishReason: input.finishReason,
      error: input.error,
      usage: input.usage,
      timings: input.timings,
      createdAtMs: 0,
    };
  };
}

/* ─────────────── Helper del rechazo declarado ─────────────── */

/**
 * La construcción debe fallar con el error tipado `storageGateMissing` y no
 * debe dejar efectos: la validación ocurre ANTES de abrir la suscripción al
 * canal, así que `subscribeCount` sigue en cero.
 *
 * Los objetos de opciones se proyectan con `as unknown as` a propósito: las
 * formas inválidas ya no compilan por tipos (lo verifica
 * `historyGateGuard.types.ts` con `tsc`); el cast reproduce aquí al llamador
 * JS o al cast mentiroso que la validación runtime debe frenar igual.
 */
function expectRejectedConstruction(
  transport: FakeTransport,
  options: ConversationControllerOptions,
): void {
  let thrown: unknown = null;
  try {
    new ConversationController(options);
  } catch (error) {
    thrown = error;
  }
  expect(thrown).toBeInstanceOf(ConversationControllerError);
  expect((thrown as ConversationControllerError).code).toBe("storageGateMissing");
  expect(transport.subscribeCount).toBe(0);
}

/* ─────────────── Positivo: el modo memoria se conserva ─────────────── */

describe("modo memoria (sin puerto)", () => {
  it("se construye sin storage ni historyGate y conserva el comportamiento 3B.4", async () => {
    const transport = new FakeTransport();
    const controller = new ConversationController({
      transport,
      profileId: "profile-a",
    });
    expect(controller.getSnapshot().persistence).toEqual({
      enabled: false,
      lastFailure: null,
    });

    controller.createConversation();
    const send = controller.sendMessage({ text: "hola" });
    transport.resolveSend("req-1");
    await send;

    const snapshot = controller.getSnapshot();
    expect(snapshot.persistence).toEqual({ enabled: false, lastFailure: null });
    const conversation = snapshot.conversations[0];
    expect(conversation.messages).toHaveLength(2);
    // Jamás se afirma «guardado» sin puerto.
    expect(conversation.persisted).toBe(false);
  });
});

/* ─────────── Positivo: persistido con puerta válida funciona ─────────── */

describe("modo persistido con historyGate válida", () => {
  it("consulta la puerta con el id exacto y deja pasar un envío autorizado", async () => {
    const transport = new FakeTransport();
    const port = new RecordingStoragePort();
    const consulted: string[] = [];
    // Stub que AUTORIZA el envío: fixture de prueba específico (T0.I1),
    // nunca mecanismo de composición de producción.
    const historyGate: HistoryGate = (conversationId) => {
      consulted.push(conversationId);
      return null;
    };
    const controller = new ConversationController({
      transport,
      profileId: "profile-a",
      storage: port,
      historyGate,
    });

    const conversation = controller.createConversation();
    // El `create` best-effort de `createConversation` resuelve y confirma.
    await flush();
    expect(port.countOf("createConversation")).toBe(1);
    expect(controller.getSnapshot().conversations[0].persisted).toBe(true);

    const send = controller.sendMessage({ text: "hola" });
    await flush();
    await flush();
    transport.resolveSend("req-1");
    await send;

    // La puerta se consultó con el id de la conversación, antes de escribir
    // el turno o llamar al motor; el turno autorizado progresa.
    expect(consulted).toEqual([conversation.id]);
    expect(transport.sendInputs).toHaveLength(1);
    // Garantías de persistencia existentes conservadas: un solo `create`
    // por conversación y los dos append del turno (usuario + asistente).
    expect(port.countOf("createConversation")).toBe(1);
    expect(port.countOf("appendMessage")).toBe(2);
  });
});

/* ─────────── Negativo runtime: fail-fast declarado al construir ─────────── */

describe("modo persistido sin puerta válida (runtime)", () => {
  it("rechaza la construcción con puerto y SIN historyGate", () => {
    const transport = new FakeTransport();
    expectRejectedConstruction(transport, {
      transport,
      profileId: "profile-a",
      storage: new RecordingStoragePort(),
    } as unknown as ConversationControllerOptions);
  });

  it("rechaza la construcción con puerto y historyGate null", () => {
    const transport = new FakeTransport();
    expectRejectedConstruction(transport, {
      transport,
      profileId: "profile-a",
      storage: new RecordingStoragePort(),
      historyGate: null,
    } as unknown as ConversationControllerOptions);
  });

  // «Tipo incorrecto en ejecución»: el valor NO es una función. Se comprueba
  // `typeof`, no «distinto de null»: cada uno de estos mentires debe
  // rechazarse con el mismo error declarado.
  const invalidGates: readonly [string, unknown][] = [
    ["string", "no-es-una-función"],
    ["number", 42],
    ["boolean", true],
    ["object", { sendVerdict: () => null }],
    ["undefined", undefined],
  ];
  for (const [label, gate] of invalidGates) {
    it(`rechaza la construcción con puerto y historyGate de tipo ${label}`, () => {
      const transport = new FakeTransport();
      expectRejectedConstruction(transport, {
        transport,
        profileId: "profile-a",
        storage: new RecordingStoragePort(),
        historyGate: gate,
      } as unknown as ConversationControllerOptions);
    });
  }
});

/* ─────────── La puerta que rechaza conserva el comportamiento ─────────── */

describe("puerta que rechaza un turno", () => {
  it("bloquea el envío con el veredicto declarado: cero escrituras y cero motor", async () => {
    const transport = new FakeTransport();
    const port = new RecordingStoragePort();
    let verdict: HistoryVerdict | null = {
      code: "historyNeedsReconciliation",
      message: "Hay turnos interrumpidos que reconciliar antes de escribir.",
    };
    const consulted: string[] = [];
    const controller = new ConversationController({
      transport,
      profileId: "profile-a",
      storage: port,
      historyGate: (conversationId) => {
        consulted.push(conversationId);
        return verdict;
      },
    });

    const conversation = controller.createConversation();
    await flush();
    // Base de escrituras: solo el `create` best-effort de la creación.
    const writesBefore = port.calls.length;
    expect(writesBefore).toBe(1);

    await expect(controller.sendMessage({ text: "hola" })).rejects.toMatchObject({
      code: "historyNeedsReconciliation",
      message: "Hay turnos interrumpidos que reconciliar antes de escribir.",
    });

    // CERO escrituras y CERO llamadas de inferencia por el envío bloqueado:
    // la puerta se consulta antes de ids, mensajes, almacén y motor.
    expect(port.calls.length).toBe(writesBefore);
    expect(transport.sendInputs).toHaveLength(0);
    expect(consulted).toEqual([conversation.id]);
    // La conversación no recibió el turno rechazado.
    expect(controller.getSnapshot().conversations[0].messages).toHaveLength(0);

    // Reservas conservadas: el bloqueo no reservó nada, así que el siguiente
    // envío con la puerta autorizada pasa el gate y persiste el turno.
    verdict = null;
    const send = controller.sendMessage({ text: "hola de nuevo" });
    await flush();
    await flush();
    expect(consulted).toEqual([conversation.id, conversation.id]);
    expect(transport.sendInputs).toHaveLength(1);
    expect(port.countOf("appendMessage")).toBe(2);
    transport.resolveSend("req-1");
    await send;
  });
});
