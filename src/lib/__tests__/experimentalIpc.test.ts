/**
 * Pruebas del transporte IPC experimental (T0.I3.3).
 *
 * Alcance DECLARADO: este módulo prueba al ADAPTADOR experimental como
 * MAPEADOR y VALIDADOR del contrato (que elimina `sessionId`/`engineId`/
 * `generation`, aplana `sendInput`, entrega el `Channel` correcto y valida las
 * respuestas/eventos con guardas). Las GARANTÍAS de dominio (autoridad,
 * admisión, terminal, reconciliación) viven en Rust y se demuestran en
 * `src-tauri/src/experimental/tests.rs`.
 *
 * El IPC de Tauri se sustituye por un doble (`FakeIpc`): ninguna prueba toca
 * `@tauri-apps/api/core` real ni lanza la app.
 */

import { afterEach, describe, expect, it } from "vitest";

import {
  EXPERIMENTAL_WINDOW_LABEL,
  ExperimentalIpcError,
  ExperimentalIpcTransport,
  ExperimentalMappingError,
  experimentalConversationCreate,
  experimentalConversationGet,
  experimentalStatus,
  isExperimentalStatusDto,
  isExperimentalWindow,
  mapTurnAbandonArgs,
  mapTurnBeginArgs,
  mapTurnConfirmArgs,
  mapTurnReconcileArgs,
  type ExperimentalIpc,
  type ExperimentalStatusDto,
} from "../experimentalIpc";
import { completed, delta, failed } from "./inferenceTestKit";

/* ─────────────── Doble del IPC de Tauri ─────────────── */

class FakeIpc implements ExperimentalIpc {
  readonly calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  private readonly channelCallbacks: Array<(message: unknown) => void> = [];
  result: unknown = null;
  rejection: unknown;

  async invoke(command: string, args: Record<string, unknown>): Promise<unknown> {
    this.calls.push({ command, args });
    if (this.rejection !== undefined) throw this.rejection;
    return this.result;
  }

  createChannel(onMessage: (message: unknown) => void): { toJSON(): string } {
    this.channelCallbacks.push(onMessage);
    const index = this.channelCallbacks.length - 1;
    return { toJSON: () => `__CHANNEL__:${index}` };
  }

  /** Simula la entrega de un evento por Rust por el canal `index`. */
  emit(index: number, message: unknown): void {
    this.channelCallbacks[index]?.(message);
  }

  lastCall(): { command: string; args: Record<string, unknown> } {
    const call = this.calls[this.calls.length - 1];
    expect(call, "se invocó algún comando").toBeDefined();
    return call!;
  }
}

/* ─────────────── Fábricas de parámetros del contrato del gateway ─────────────── */

function beginParams(overrides?: Record<string, unknown>): unknown {
  return {
    sessionId: "credencial-que-no-debe-viajar",
    engineId: "eng-1",
    generation: 7,
    conversationId: "conv-1",
    userMessage: { id: "msg-u", role: "user", content: "hola" },
    assistantMessage: { id: "msg-a", role: "assistant", content: "" },
    sendInput: {
      profileId: "",
      messages: [{ role: "user", content: "hola" }],
      model: null,
      stream: true,
    },
    ...overrides,
  };
}

function validStatus(overrides?: Partial<ExperimentalStatusDto>): ExperimentalStatusDto {
  return {
    route: "experimental-ipc",
    windowLabel: EXPERIMENTAL_WINDOW_LABEL,
    eventDelivery: "ipc-channel",
    document: "active",
    legitimateUrl: "http://localhost:1420/",
    webviewDestroyedInvalidates: true,
    storageAvailable: true,
    storageSchemaVersion: 1,
    storageError: null,
    dbPath: "C:\\temp\\lawa-experimental-ipc\\conversations.sqlite3",
    dbIsTemporary: true,
    storageMode: "temporary",
    startupRecovery: { state: "done", reconciledCount: 0, error: null },
    productionPersistenceDisabled: true,
    turnProfileId: "experimental-test-engine",
    testEngine: { port: 43100, scenario: "stream" },
    ...overrides,
  };
}

/* ─────────────── Detección de la ventana experimental ─────────────── */

describe("isExperimentalWindow", () => {
  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it("devuelve false sin backend Tauri (navegador puro)", () => {
    expect(isExperimentalWindow()).toBe(false);
  });

  it("devuelve true solo con la etiqueta de la ventana experimental", () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: EXPERIMENTAL_WINDOW_LABEL } },
    };
    expect(isExperimentalWindow()).toBe(true);
  });

  it("devuelve false con otra etiqueta (ventana de producción)", () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" } },
    };
    expect(isExperimentalWindow()).toBe(false);
  });

  it("devuelve false si falta la metadata (forma inesperada)", () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    expect(isExperimentalWindow()).toBe(false);
  });
});

/* ─────────────── Guarda del estado declarado ─────────────── */

describe("isExperimentalStatusDto", () => {
  it("reconoce un estado completo", () => {
    expect(isExperimentalStatusDto(validStatus())).toBe(true);
  });

  it("rechaza formas incompletas o de tipo incorrecto", () => {
    expect(isExperimentalStatusDto(null)).toBe(false);
    expect(isExperimentalStatusDto({})).toBe(false);
    // Formas inválidas construidas a propósito (el tipado las rechazaría):
    // se pasa `unknown` para ejercitar la guarda en tiempo de ejecución.
    const invalid = (value: unknown): boolean => isExperimentalStatusDto(value);
    expect(invalid({ ...validStatus(), document: 42 })).toBe(false);
    expect(invalid({ ...validStatus(), testEngine: { port: 1 } })).toBe(false);
    expect(
      invalid({ ...validStatus(), storageError: { code: "x" } }),
    ).toBe(false);
    // T0.I4: el perfil declarado de los turnos es obligatorio (una regresión
    // snake_case o un campo omitido se declara, no se rellena).
    const withoutProfile = { ...validStatus() } as Partial<ExperimentalStatusDto>;
    delete withoutProfile.turnProfileId;
    expect(invalid(withoutProfile)).toBe(false);
    expect(invalid({ ...validStatus(), turnProfileId: 42 })).toBe(false);
    // T0.I5: el modo de almacenamiento y la recuperación de arranque son
    // obligatorios (campos omitidos o de forma incorrecta se declaran).
    const withoutMode = { ...validStatus() } as Partial<ExperimentalStatusDto>;
    delete withoutMode.storageMode;
    expect(invalid(withoutMode)).toBe(false);
    expect(invalid({ ...validStatus(), storageMode: 42 })).toBe(false);
    const withoutRecovery = { ...validStatus() } as Partial<ExperimentalStatusDto>;
    delete withoutRecovery.startupRecovery;
    expect(invalid(withoutRecovery)).toBe(false);
    expect(invalid({ ...validStatus(), startupRecovery: { state: "done" } })).toBe(false);
    expect(
      invalid({
        ...validStatus(),
        startupRecovery: { state: "done", reconciledCount: 1.5, error: null },
      }),
    ).toBe(false);
    expect(
      invalid({
        ...validStatus(),
        startupRecovery: { state: "failed", reconciledCount: 0, error: { code: "x" } },
      }),
    ).toBe(false);
  });

  it("acepta storageSchemaVersion/storageError nulos", () => {
    expect(
      isExperimentalStatusDto(
        validStatus({ storageSchemaVersion: null, storageError: null }),
      ),
    ).toBe(true);
  });

  it("acepta el modo persistente y la recuperación de arranque en curso (T0.I5)", () => {
    expect(
      isExperimentalStatusDto(
        validStatus({
          storageMode: "persistent",
          dbIsTemporary: false,
          startupRecovery: { state: "running", reconciledCount: 0, error: null },
        }),
      ),
    ).toBe(true);
  });
});

/* ─────────────── Mapeo puro de argumentos ─────────────── */

describe("mapTurnBeginArgs", () => {
  it("elimina sessionId/engineId/generation y aplana sendInput", () => {
    const input = mapTurnBeginArgs(beginParams());
    expect(input).toEqual({
      conversationId: "conv-1",
      userMessage: { id: "msg-u", role: "user", content: "hola" },
      assistantMessage: { id: "msg-a", role: "assistant", content: "" },
      messages: [{ role: "user", content: "hola" }],
      model: null,
      stream: true,
    });
    // La credencial y los campos del harness NO aparecen en el mapeo.
    expect(input).not.toHaveProperty("sessionId");
    expect(input).not.toHaveProperty("engineId");
    expect(input).not.toHaveProperty("generation");
  });

  it("elimina profileId en todo caso (el destino es siempre el motor de pruebas, T0.I3.3-A)", () => {
    // profileId vacío: el destino es el motor de pruebas local (Rust resuelve
    // el puerto); el adaptador nunca aporta perfil.
    const empty = mapTurnBeginArgs(beginParams());
    expect(empty).not.toHaveProperty("profileId");

    // profileId del contrato antiguo (resolución por supervisor): se ELIMINA
    // —la ruta experimental no resuelve perfiles ni motores de producción y
    // el backend rechazaría un profileId no vacío de forma explícita—.
    const managed = mapTurnBeginArgs(
      beginParams({
        sendInput: { profileId: "perfil-real", messages: [], stream: false },
      }),
    );
    expect(managed).not.toHaveProperty("profileId");
    expect(managed.stream).toBe(false);
  });

  it("rechaza entradas con forma inesperada", () => {
    expect(() => mapTurnBeginArgs(null)).toThrow(ExperimentalMappingError);
    expect(() =>
      mapTurnBeginArgs(beginParams({ conversationId: 42 })),
    ).toThrow(ExperimentalMappingError);
    expect(() =>
      mapTurnBeginArgs(beginParams({ userMessage: "no-es-objeto" })),
    ).toThrow(ExperimentalMappingError);
  });
});

describe("mapTurnConfirmArgs / mapTurnAbandonArgs / mapTurnReconcileArgs", () => {
  it("confirm elimina sessionId y conserva el par + finish", () => {
    const args = mapTurnConfirmArgs({
      sessionId: "credencial",
      conversationId: "conv-1",
      requestId: "req-1",
      messageId: "msg-a",
      finish: { status: "completed" },
    });
    expect(args).toEqual({
      input: {
        conversationId: "conv-1",
        requestId: "req-1",
        messageId: "msg-a",
        finish: { status: "completed" },
      },
    });
  });

  it("abandon elimina sessionId", () => {
    const args = mapTurnAbandonArgs({
      sessionId: "credencial",
      conversationId: "conv-1",
      requestId: "req-1",
      messageId: "msg-a",
    });
    expect(args).toEqual({
      input: { conversationId: "conv-1", requestId: "req-1", messageId: "msg-a" },
    });
  });

  it("reconcile elimina sessionId y conserva outcome", () => {
    const args = mapTurnReconcileArgs({
      sessionId: "credencial",
      conversationId: "conv-1",
      messageId: "msg-a",
      interruptedRequestId: null,
      outcome: { status: "disconnected", finishReason: null, error: null },
    });
    expect(args).toEqual({
      input: {
        conversationId: "conv-1",
        messageId: "msg-a",
        interruptedRequestId: null,
        outcome: { status: "disconnected", finishReason: null, error: null },
      },
    });
  });
});

/* ─────────────── Adaptador sobre el contrato del gateway ─────────────── */

describe("ExperimentalIpcTransport", () => {
  it("turn.begin invoca experimental_turn_begin con input plano y un Channel", async () => {
    const ipc = new FakeIpc();
    const transport = new ExperimentalIpcTransport(ipc, () => {});
    await transport.invoke("turn.begin", beginParams());

    const call = ipc.lastCall();
    expect(call.command).toBe("experimental_turn_begin");
    const args = call.args as {
      input: Record<string, unknown>;
      onEvent: { toJSON(): string };
    };
    expect(args.input).not.toHaveProperty("sessionId");
    expect(args.input.conversationId).toBe("conv-1");
    // El canal se serializa al formato que parsea Rust (`__CHANNEL__:<id>`).
    expect(args.onEvent.toJSON()).toMatch(/^__CHANNEL__:\d+$/);
  });

  it("entrega los eventos válidos al callback y cuenta los descartados", async () => {
    const ipc = new FakeIpc();
    const received: string[] = [];
    const transport = new ExperimentalIpcTransport(ipc, (event) => {
      received.push(event.type);
    });
    await transport.invoke("turn.begin", beginParams());

    ipc.emit(0, delta("req-1", 1, "parcial"));
    ipc.emit(0, completed("req-1"));
    ipc.emit(0, { type: "desconocido", requestId: "req-1" }); // forma inválida

    expect(received).toEqual(["delta", "completed"]);
    expect(transport.discarded).toBe(1);
  });

  it("turn.confirm/abandon/reconcile/cancel invocan sus comandos", async () => {
    const ipc = new FakeIpc();
    const transport = new ExperimentalIpcTransport(ipc, () => {});

    await transport.invoke("turn.confirm", {
      sessionId: "c",
      conversationId: "conv-1",
      requestId: "req-1",
      messageId: "msg-a",
      finish: { status: "completed" },
    });
    expect(ipc.lastCall().command).toBe("experimental_turn_confirm");

    await transport.invoke("turn.abandon", {
      sessionId: "c",
      conversationId: "conv-1",
      requestId: "req-1",
      messageId: "msg-a",
    });
    expect(ipc.lastCall().command).toBe("experimental_turn_abandon");

    await transport.invoke("turn.reconcile", {
      sessionId: "c",
      conversationId: "conv-1",
      messageId: "msg-a",
      interruptedRequestId: null,
      outcome: { status: "disconnected", finishReason: null, error: null },
    });
    expect(ipc.lastCall().command).toBe("experimental_turn_reconcile");

    await transport.invoke("turn.cancel", { requestId: "req-1" });
    expect(ipc.lastCall().command).toBe("experimental_turn_cancel");
    expect(ipc.lastCall().args).toEqual({ requestId: "req-1" });
  });

  it("rechaza operaciones inexistentes en la ruta experimental", async () => {
    const ipc = new FakeIpc();
    const transport = new ExperimentalIpcTransport(ipc, () => {});
    await expect(transport.invoke("turn.inexistente", {})).rejects.toThrow(
      ExperimentalIpcError,
    );
  });

  it("propaga el rechazo del IPC sin mapearlo", async () => {
    const ipc = new FakeIpc();
    ipc.rejection = { code: "authorityPending", message: "documento pendiente" };
    const transport = new ExperimentalIpcTransport(ipc, () => {});
    await expect(transport.invoke("turn.begin", beginParams())).rejects.toEqual({
      code: "authorityPending",
      message: "documento pendiente",
    });
  });
});

/* ─────────────── Operaciones directas ─────────────── */

describe("operaciones directas", () => {
  it("experimentalStatus valida la respuesta", async () => {
    const ipc = new FakeIpc();
    ipc.result = validStatus();
    const status = await experimentalStatus(ipc);
    expect(ipc.lastCall().command).toBe("experimental_status");
    expect(status.document).toBe("active");
  });

  it("experimentalStatus declara una forma no reconocida", async () => {
    const ipc = new FakeIpc();
    ipc.result = { route: "experimental-ipc" }; // incompleto
    await expect(experimentalStatus(ipc)).rejects.toThrow(ExperimentalIpcError);
  });

  it("experimentalConversationCreate invoca el comando con input", async () => {
    const ipc = new FakeIpc();
    ipc.result = {
      id: "conv-1",
      title: "t",
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1,
      updatedAtMs: 2,
    };
    const record = await experimentalConversationCreate(ipc, {
      id: "conv-1",
      title: "t",
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1,
      updatedAtMs: 2,
    });
    expect(ipc.lastCall().command).toBe("experimental_conversation_create");
    expect(record.id).toBe("conv-1");
  });

  it("experimentalConversationGet devuelve null si la conversación no existe", async () => {
    const ipc = new FakeIpc();
    ipc.result = null;
    const result = await experimentalConversationGet(ipc, "conv-1");
    expect(ipc.lastCall().command).toBe("experimental_conversation_get");
    expect(ipc.lastCall().args).toEqual({ conversationId: "conv-1" });
    expect(result).toBeNull();
  });

  it("experimentalConversationGet declara una forma no reconocida", async () => {
    const ipc = new FakeIpc();
    ipc.result = { id: "conv-1" }; // no es ConversationWithMessages
    await expect(experimentalConversationGet(ipc, "conv-1")).rejects.toThrow(
      ExperimentalIpcError,
    );
  });
});

/* Sanity: las fábricas de eventos del kit son eventos válidos (la guarda los
   acepta), lo que garante que el transporte los entrega. */
describe("guarda de eventos del kit", () => {
  it("delta/completed/failed son eventos reconocibles", async () => {
    const { isInferenceEvent } = await import("../inference");
    expect(isInferenceEvent(delta("req-1", 1, "x"))).toBe(true);
    expect(isInferenceEvent(completed("req-1"))).toBe(true);
    expect(isInferenceEvent(failed("req-1"))).toBe(true);
  });
});