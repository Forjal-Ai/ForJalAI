/**
 * Pruebas del transporte IPC de la ruta protegida oficial (T0.I6).
 *
 * Alcance DECLARADO: este módulo prueba al ADAPTADOR protegido como MAPEADOR y
 * VALIDADOR del contrato (que elimina `sessionId`/`engineId`/`generation`,
 * CONSERVA el `profileId` gestionado, aplana `sendInput`, entrega el `Channel`
 * correcto por petición y valida las respuestas/eventos con guardas). Las
 * GARANTÍAS de dominio (autoridad, admisión, destino verificado contra el
 * supervisor, terminal, reconciliación) viven en Rust y se demuestran en
 * `src-tauri/src/protected/tests.rs`.
 *
 * El IPC de Tauri se sustituye por un doble (`FakeIpc`): ninguna prueba toca
 * `@tauri-apps/api/core` real ni lanza la app.
 *
 * Diferencia CLAVE con la ruta experimental: el mapeo de `turn.begin`
 * CONSERVA `sendInput.profileId` (el perfil gestionado que debe atender el
 * turno —lo verifica Rust contra el supervisor—), mientras que la experimental
 * lo ELIMINA (su destino es siempre el motor de pruebas).
 */

import { describe, expect, it } from "vitest";

import {
  isProtectedStatusDto,
  isStartupRecoveryDto,
  mapProtectedTurnAbandonArgs,
  mapProtectedTurnBeginArgs,
  mapProtectedTurnConfirmArgs,
  mapProtectedTurnReconcileArgs,
  protectedConversationCreate,
  protectedConversationDelete,
  protectedConversationGet,
  protectedConversationRename,
  protectedConversationsList,
  protectedStatus,
  ProtectedIpcError,
  ProtectedIpcTransport,
  ProtectedMappingError,
  type ProtectedIpc,
  type ProtectedStatusDto,
} from "../protectedIpc";
import { completed, delta, failed } from "./inferenceTestKit";

/* ─────────────── Doble del IPC de Tauri ─────────────── */

class FakeIpc implements ProtectedIpc {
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
      profileId: "basalt-managed",
      messages: [{ role: "user", content: "hola" }],
      model: null,
      stream: true,
    },
    ...overrides,
  };
}

function validStatus(overrides?: Partial<ProtectedStatusDto>): ProtectedStatusDto {
  return {
    route: "protected-workspace",
    active: true,
    windowLabel: "main",
    eventDelivery: "ipc-channel",
    document: "active",
    webviewDestroyedInvalidates: true,
    // T0.I6-B: la recarga SÍ invalida la autoridad (declarado por Rust).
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

/* ─────────────── Guarda del estado declarado ─────────────── */

describe("isProtectedStatusDto", () => {
  it("reconoce un estado completo", () => {
    expect(isProtectedStatusDto(validStatus())).toBe(true);
  });

  it("rechaza formas incompletas o de tipo incorrecto", () => {
    expect(isProtectedStatusDto(null)).toBe(false);
    expect(isProtectedStatusDto({})).toBe(false);
    const invalid = (value: unknown): boolean => isProtectedStatusDto(value);
    expect(invalid({ ...validStatus(), document: 42 })).toBe(false);
    expect(invalid({ ...validStatus(), active: "true" })).toBe(false);
    expect(invalid({ ...validStatus(), storageMode: 42 })).toBe(false);
    expect(invalid({ ...validStatus(), storageError: { code: "x" } })).toBe(false);
    // T0.I6-A: la declaración de la recarga es obligatoria (una forma sin
    // ella no reconoce la política de documento completa).
    const withoutReloadDeclaration = { ...validStatus() } as Partial<ProtectedStatusDto>;
    delete withoutReloadDeclaration.reloadInvalidatesAuthority;
    expect(invalid(withoutReloadDeclaration)).toBe(false);
    expect(invalid({ ...validStatus(), reloadInvalidatesAuthority: "false" })).toBe(false);
    // La recuperación de arranque es obligatoria (campos omitidos o de forma
    // incorrecta se declaran).
    const withoutRecovery = { ...validStatus() } as Partial<ProtectedStatusDto>;
    delete withoutRecovery.startupRecovery;
    expect(invalid(withoutRecovery)).toBe(false);
    expect(invalid({ ...validStatus(), startupRecovery: { state: "done" } })).toBe(false);
    expect(
      invalid({
        ...validStatus(),
        startupRecovery: { state: "done", reconciledCount: 1.5, error: null },
      }),
    ).toBe(false);
  });

  it("acepta storageSchemaVersion/storageError nulos y modo inactivo", () => {
    expect(
      isProtectedStatusDto(
        validStatus({ storageSchemaVersion: null, storageError: null }),
      ),
    ).toBe(true);
    expect(isProtectedStatusDto(validStatus({ active: false, document: "inactive" }))).toBe(
      true,
    );
  });
});

describe("isStartupRecoveryDto", () => {
  it("reconoce los cuatro estados declarados", () => {
    expect(isStartupRecoveryDto({ state: "pending", reconciledCount: 0, error: null })).toBe(
      true,
    );
    expect(isStartupRecoveryDto({ state: "running", reconciledCount: 0, error: null })).toBe(
      true,
    );
    expect(isStartupRecoveryDto({ state: "done", reconciledCount: 3, error: null })).toBe(true);
    expect(
      isStartupRecoveryDto({
        state: "failed",
        reconciledCount: 1,
        error: { code: "storageOccupied", message: "ocupada" },
      }),
    ).toBe(true);
  });

  it("rechaza formas no reconocidas", () => {
    expect(isStartupRecoveryDto(null)).toBe(false);
    expect(isStartupRecoveryDto({ state: "done" })).toBe(false);
    expect(isStartupRecoveryDto({ state: "done", reconciledCount: 1.5, error: null })).toBe(
      false,
    );
    expect(
      isStartupRecoveryDto({ state: "failed", reconciledCount: 0, error: { code: "x" } }),
    ).toBe(false);
  });
});

/* ─────────────── Mapeo puro de argumentos ─────────────── */

describe("mapProtectedTurnBeginArgs", () => {
  it("elimina sessionId/engineId/generation, CONSERVA profileId y aplana sendInput", () => {
    const input = mapProtectedTurnBeginArgs(beginParams());
    expect(input).toEqual({
      conversationId: "conv-1",
      userMessage: { id: "msg-u", role: "user", content: "hola" },
      assistantMessage: { id: "msg-a", role: "assistant", content: "" },
      profileId: "basalt-managed",
      messages: [{ role: "user", content: "hola" }],
      model: null,
      stream: true,
    });
    // La credencial y los campos del harness NO aparecen en el mapeo.
    expect(input).not.toHaveProperty("sessionId");
    expect(input).not.toHaveProperty("engineId");
    expect(input).not.toHaveProperty("generation");
    // El perfil gestionado SÍ se conserva (diferencia clave con la ruta
    // experimental): lo verifica Rust contra el supervisor verificado.
    expect(input.profileId).toBe("basalt-managed");
  });

  it("profileId ausente/no-cadena se mapea a cadena vacía (el backend lo rechaza)", () => {
    const empty = mapProtectedTurnBeginArgs(
      beginParams({ sendInput: { messages: [], stream: false } }),
    );
    expect(empty.profileId).toBe("");
    expect(empty.stream).toBe(false);
  });

  it("rechaza entradas con forma inesperada", () => {
    expect(() => mapProtectedTurnBeginArgs(null)).toThrow(ProtectedMappingError);
    expect(() =>
      mapProtectedTurnBeginArgs(beginParams({ conversationId: 42 })),
    ).toThrow(ProtectedMappingError);
    expect(() =>
      mapProtectedTurnBeginArgs(beginParams({ userMessage: "no-es-objeto" })),
    ).toThrow(ProtectedMappingError);
  });
});

describe("mapProtectedTurnConfirmArgs / mapProtectedTurnAbandonArgs / mapProtectedTurnReconcileArgs", () => {
  it("confirm elimina sessionId y conserva el par + finish", () => {
    const args = mapProtectedTurnConfirmArgs({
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
    expect(args).not.toHaveProperty("sessionId");
  });

  it("abandon elimina sessionId", () => {
    const args = mapProtectedTurnAbandonArgs({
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
    const args = mapProtectedTurnReconcileArgs({
      sessionId: "credencial",
      conversationId: "conv-1",
      messageId: "msg-a",
      interruptedRequestId: null,
      outcome: { status: "failed", finishReason: "interrupted", error: null },
    });
    expect(args).toEqual({
      input: {
        conversationId: "conv-1",
        messageId: "msg-a",
        interruptedRequestId: null,
        outcome: { status: "failed", finishReason: "interrupted", error: null },
      },
    });
  });
});

/* ─────────────── Adaptador sobre el contrato del gateway ─────────────── */

describe("ProtectedIpcTransport", () => {
  it("turn.begin invoca protected_turn_begin con input plano, perfil y un Channel", async () => {
    const ipc = new FakeIpc();
    const transport = new ProtectedIpcTransport(ipc, () => {});
    await transport.invoke("turn.begin", beginParams());

    const call = ipc.lastCall();
    expect(call.command).toBe("protected_turn_begin");
    const args = call.args as {
      input: Record<string, unknown>;
      onEvent: { toJSON(): string };
    };
    expect(args.input).not.toHaveProperty("sessionId");
    expect(args.input).not.toHaveProperty("engineId");
    expect(args.input).not.toHaveProperty("generation");
    expect(args.input.conversationId).toBe("conv-1");
    expect(args.input.profileId).toBe("basalt-managed");
    // El canal se serializa al formato que parsea Rust (`__CHANNEL__:<id>`).
    expect(args.onEvent.toJSON()).toMatch(/^__CHANNEL__:\d+$/);
  });

  it("entrega los eventos válidos al callback y cuenta los descartados", async () => {
    const ipc = new FakeIpc();
    const received: string[] = [];
    const transport = new ProtectedIpcTransport(ipc, (event) => {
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
    const transport = new ProtectedIpcTransport(ipc, () => {});

    await transport.invoke("turn.confirm", {
      sessionId: "c",
      conversationId: "conv-1",
      requestId: "req-1",
      messageId: "msg-a",
      finish: { status: "completed" },
    });
    expect(ipc.lastCall().command).toBe("protected_turn_confirm");

    await transport.invoke("turn.abandon", {
      sessionId: "c",
      conversationId: "conv-1",
      requestId: "req-1",
      messageId: "msg-a",
    });
    expect(ipc.lastCall().command).toBe("protected_turn_abandon");

    await transport.invoke("turn.reconcile", {
      sessionId: "c",
      conversationId: "conv-1",
      messageId: "msg-a",
      interruptedRequestId: null,
      outcome: { status: "failed", finishReason: "interrupted", error: null },
    });
    expect(ipc.lastCall().command).toBe("protected_turn_reconcile");

    await transport.invoke("turn.cancel", { requestId: "req-1" });
    expect(ipc.lastCall().command).toBe("protected_turn_cancel");
    expect(ipc.lastCall().args).toEqual({ requestId: "req-1" });
  });

  it("rechaza operaciones inexistentes en la ruta protegida", async () => {
    const ipc = new FakeIpc();
    const transport = new ProtectedIpcTransport(ipc, () => {});
    await expect(transport.invoke("turn.inexistente", {})).rejects.toThrow(
      ProtectedIpcError,
    );
  });

  it("propaga el rechazo del IPC sin mapearlo", async () => {
    const ipc = new FakeIpc();
    ipc.rejection = { code: "protectedModeInactive", message: "modo inactivo" };
    const transport = new ProtectedIpcTransport(ipc, () => {});
    await expect(transport.invoke("turn.begin", beginParams())).rejects.toEqual({
      code: "protectedModeInactive",
      message: "modo inactivo",
    });
  });
});

/* ─────────────── Operaciones directas ─────────────── */

describe("operaciones directas", () => {
  it("protectedStatus valida la respuesta", async () => {
    const ipc = new FakeIpc();
    ipc.result = validStatus();
    const status = await protectedStatus(ipc);
    expect(ipc.lastCall().command).toBe("protected_status");
    expect(status.document).toBe("active");
    expect(status.active).toBe(true);
    // T0.I6-B: la política de documento se transporta tal cual la declara
    // Rust (la destrucción invalida; la recarga TAMBIÉN invalida: hook
    // global de carga de página sobre la ventana de producción).
    expect(status.webviewDestroyedInvalidates).toBe(true);
    expect(status.reloadInvalidatesAuthority).toBe(true);
  });

  it("protectedStatus declara una forma no reconocida", async () => {
    const ipc = new FakeIpc();
    ipc.result = { route: "protected-workspace" }; // incompleto
    await expect(protectedStatus(ipc)).rejects.toThrow(ProtectedIpcError);
  });

  it("protectedConversationCreate invoca el comando con input", async () => {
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
    const record = await protectedConversationCreate(ipc, {
      id: "conv-1",
      title: "t",
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1,
      updatedAtMs: 2,
    });
    expect(ipc.lastCall().command).toBe("protected_conversation_create");
    expect(record.id).toBe("conv-1");
  });

  it("protectedConversationGet devuelve null si la conversación no existe", async () => {
    const ipc = new FakeIpc();
    ipc.result = null;
    const result = await protectedConversationGet(ipc, "conv-1");
    expect(ipc.lastCall().command).toBe("protected_conversation_get");
    expect(ipc.lastCall().args).toEqual({ conversationId: "conv-1" });
    expect(result).toBeNull();
  });

  it("protectedConversationGet declara una forma no reconocida", async () => {
    const ipc = new FakeIpc();
    ipc.result = { id: "conv-1" }; // no es ConversationWithMessages
    await expect(protectedConversationGet(ipc, "conv-1")).rejects.toThrow(
      ProtectedIpcError,
    );
  });

  it("protectedConversationsList valida el arreglo de resúmenes", async () => {
    const ipc = new FakeIpc();
    ipc.result = [
      {
        id: "conv-1",
        title: "t",
        createdAtMs: 1,
        updatedAtMs: 2,
        messageCount: 3,
      },
    ];
    const list = await protectedConversationsList(ipc);
    expect(ipc.lastCall().command).toBe("protected_conversations_list");
    expect(list).toHaveLength(1);
    // Un elemento con forma inválida se declara.
    ipc.result = [{ id: "conv-1" }];
    await expect(protectedConversationsList(ipc)).rejects.toThrow(ProtectedIpcError);
  });

  it("protectedConversationRename/Borrado devuelven el booleano del store", async () => {
    const ipc = new FakeIpc();
    ipc.result = true;
    expect(await protectedConversationRename(ipc, "conv-1", "nuevo")).toBe(true);
    expect(ipc.lastCall().command).toBe("protected_conversation_rename");
    expect(ipc.lastCall().args).toEqual({ conversationId: "conv-1", newTitle: "nuevo" });

    expect(await protectedConversationDelete(ipc, "conv-1")).toBe(true);
    expect(ipc.lastCall().command).toBe("protected_conversation_delete");
    expect(ipc.lastCall().args).toEqual({ conversationId: "conv-1" });

    // Un resultado que no sea booleano se declara.
    ipc.result = "true";
    await expect(protectedConversationRename(ipc, "conv-1", "x")).rejects.toThrow(
      ProtectedIpcError,
    );
  });
});

/* Sanity: las fábricas de eventos del kit son eventos válidos (la guarda los
   acepta), lo que garantiza que el transporte los entrega. */
describe("guarda de eventos del kit", () => {
  it("delta/completed/failed son eventos reconocibles", async () => {
    const { isInferenceEvent } = await import("../inference");
    expect(isInferenceEvent(delta("req-1", 1, "x"))).toBe(true);
    expect(isInferenceEvent(completed("req-1"))).toBe(true);
    expect(isInferenceEvent(failed("req-1"))).toBe(true);
  });
});
