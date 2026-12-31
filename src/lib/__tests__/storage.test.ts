/**
 * Pruebas de regresión del contrato IPC de almacenamiento (Fase 2.1E.3B.6.3,
 * bloque A).
 *
 * Los fixtures son payloads JSON **reales**: cadenas que se parsean tal cual
 * llegan por `invoke`, construidas campo a campo desde la serialización de
 * `src-tauri/src/storage/types.rs` y `ipc.rs` (decisión 37). Las aserciones de
 * `storage/ipc_tests.rs` son la fuente de verdad: si Rust renombra un campo,
 * aquí falla la guard; si TypeScript cambia lo que lee, falla aquí. La única
 * fuente de verdad es el JSON del cable.
 *
 * Regla deliberately estricta: una clave `Option` **siempre viaja** (`null`
 * explícito). Una clave ausente se rechaza, no se interpreta como `null`. Así,
 * la regresión snake_case de la decisión 35 se detecta en esta capa y no en
 * la UI.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un guion controlado; `isTauriRuntime`
// también, para poder probar la puerta de indisponibilidad del puerto.
const { invokeMock, runtimeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  runtimeMock: { value: true },
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("../engine", () => ({
  isTauriRuntime: () => runtimeMock.value,
}));

import {
  asStorageError,
  createTauriStoragePort,
  isConversationRecordDto,
  isConversationSummaryDto,
  isConversationWithMessagesDto,
  isMessageRecordDto,
  isStoredErrorDto,
  isStoredMessageStatus,
  isStoredTimingsDto,
  isStoredUsageDto,
  isStorageCommandError,
  isStorageStatusDto,
  isTerminalStoredStatus,
  StorageTransportError,
  storageConversationCreate,
  storageConversationDelete,
  storageConversationGet,
  storageConversationRename,
  storageConversationsList,
  storageMessageAppend,
  storageMessageFinish,
  storageMessageProgress,
  storageStatus,
} from "../storage";
import type {
  NewConversationInputDto,
  NewMessageInputDto,
  MessageFinishInputDto,
  MessageProgressInputDto,
} from "../storage";

/** JSON del cable, parseado tal y como lo entrega Tauri. */
function wire(payload: string): unknown {
  return JSON.parse(payload);
}

/* ─────────────── Fixtures reales (espejo de la serialización Rust) ─────────────── */

/** `StorageStatusDto` con la base operativa (opciones viajan como `null`). */
const STATUS_DISPONIBLE =
  '{"available":true,"schemaVersion":1,"error":null}';

/** `StorageStatusDto` con apertura fallida: código estable, sin rutas. */
const STATUS_CORRUPTO =
  '{"available":false,"schemaVersion":null,"error":{"code":"corrupted","message":"La base de conversaciones está dañada y no se ha modificado."}}';

/** `ConversationSummary` (camelCase siempre, contadores enteros). */
const SUMMARY =
  '{"id":"c-1","title":"Conversación con ñ y 🧩","createdAtMs":1795899167000,"updatedAtMs":1795900000000,"messageCount":4}';

/** `ConversationRecord` completo (las tres `Option` viajan, aunque nulas). */
const CONVERSATION_FULL =
  '{"id":"c-2","title":"Sistema activo","systemPrompt":"Sistema: sé claro 🙂","profileId":"perfil-ñ","modelId":"Qwen3.8-Flash-Next UD-IQ2_XS 🧩","createdAtMs":1795899167000,"updatedAtMs":1795900000000}';

const CONVERSATION_MINIMA =
  '{"id":"c-3","title":"Sin metadatos","systemPrompt":null,"profileId":null,"modelId":null,"createdAtMs":1,"updatedAtMs":1}';

/** `MessageRecord` de usuario: sin turno de inferencia ⇒ `status` = `null`. */
const MESSAGE_USER =
  '{"id":"m-1","conversationId":"c-2","seq":1,"role":"user","content":"¿Por qué? — Ñoño 🇪🇸 🚀 你好 ∧ ¬p → q","reasoningContent":null,"status":null,"requestId":null,"profileId":null,"modelId":null,"finishReason":null,"error":null,"usage":null,"timings":null,"createdAtMs":1795899167000}';

/** `MessageRecord` de asistente cerrado, con todas las métricas informadas. */
const MESSAGE_ASSISTANT_DONE =
  '{"id":"m-2","conversationId":"c-2","seq":2,"role":"assistant","content":"Respuesta final con emoji 🎉","reasoningContent":"Razonó en español: «primero ñ, luego emoji 🧠»","status":"completed","requestId":"req-🔤","profileId":"perfil-ñ","modelId":"basalt/qwen-ñ","finishReason":"stop","error":null,"usage":{"promptTokens":5,"completionTokens":7,"totalTokens":12},"timings":{"promptMs":12.5,"promptPerSecond":400,"promptPerTokenMs":2.5,"predictedMs":1536,"predictedPerSecond":26,"predictedPerTokenMs":38.5},"createdAtMs":1795899168000}';

/** `MessageRecord` de asistente en vuelo: parcial, sin cierre ni métricas. */
const MESSAGE_ASSISTANT_STREAMING =
  '{"id":"m-3","conversationId":"c-2","seq":3,"role":"assistant","content":"Contenido parcial 🧩","reasoningContent":"Razonamiento previo","status":"streaming","requestId":"req-1","profileId":null,"modelId":null,"finishReason":null,"error":null,"usage":null,"timings":null,"createdAtMs":1795899169000}';

/** `MessageRecord` fallido: error terminal estructurado, contenido parcial. */
const MESSAGE_ASSISTANT_FAILED =
  '{"id":"m-4","conversationId":"c-2","seq":4,"role":"assistant","content":"Parcial antes del fallo","reasoningContent":null,"status":"failed","requestId":null,"profileId":null,"modelId":null,"finishReason":null,"error":{"code":"engineDisconnected","message":"El motor cerró la conexión a mitad del turno"},"usage":null,"timings":null,"createdAtMs":1795899170000}';

/** `ConversationWithMessages` con `#[serde(flatten)]`: registro y `messages`
 *  conviven en el mismo nivel, igual que emite `serde`. */
const CONVERSATION_WITH_MESSAGES = JSON.stringify({
  ...JSON.parse(CONVERSATION_FULL),
  messages: [
    JSON.parse(MESSAGE_USER),
    JSON.parse(MESSAGE_ASSISTANT_DONE),
  ],
});

/* ─────────────── Variantes con el contrato roto (snake_case / claves ausentes) ─────────────── */

const STATUS_SNAKE = '{"available":true,"schema_version":1,"error":null}';
const STATUS_SIN_CLAVE = '{"available":true}';

const SUMMARY_SNAKE =
  '{"id":"c-1","title":"t","created_at_ms":1,"updated_at_ms":2,"message_count":3}';

const CONVERSATION_SNAKE =
  '{"id":"c-1","title":"t","system_prompt":null,"profile_id":null,"model_id":null,"created_at_ms":1,"updated_at_ms":2}';

const MESSAGE_SNAKE =
  '{"id":"m-1","conversation_id":"c-1","seq":1,"role":"user","content":"hola","reasoning_content":null,"status":null,"request_id":null,"profile_id":null,"model_id":null,"finish_reason":null,"error":null,"usage":null,"timings":null,"created_at_ms":1}';

/** La peor variante: parte camelCase, parte snake_case. Ninguna clave nueva
 *  (en minúsculas puras) puede suplantar a la forma real. */
const MESSAGE_CONTRATO_ROTO =
  '{"id":"m-1","conversationId":"c-1","seq":1,"role":"user","content":"hola","reasoning_content":null,"status":null,"request_id":null,"profile_id":null,"model_id":null,"finish_reason":null,"error":null,"usage":null,"timings":null,"createdAtMs":1}';

/* ─────────────── Guards de DTOs de salida ─────────────── */

describe("guards de DTOs de almacenamiento (contrato camelCase real)", () => {
  it("acepta los status persistidos y los clasifica en terminales/no terminales", () => {
    const noTerminales = ["submitting", "streaming", "cancelling"] as const;
    const terminales = ["completed", "cancelled", "failed", "disconnected"] as const;
    for (const status of noTerminales) {
      expect(isStoredMessageStatus(status)).toBe(true);
      expect(isTerminalStoredStatus(status)).toBe(false);
    }
    for (const status of terminales) {
      expect(isStoredMessageStatus(status)).toBe(true);
      expect(isTerminalStoredStatus(status)).toBe(true);
    }
    // Mayúsculas o sinónimos no existen en el enum Rust (`rename_all = "lowercase"`).
    expect(isStoredMessageStatus("Completed")).toBe(false);
    expect(isStoredMessageStatus("done")).toBe(false);
    expect(isStoredMessageStatus(null)).toBe(false);
  });

  it("acepta el estado de almacenamiento disponible y el corrupto", () => {
    expect(isStorageStatusDto(wire(STATUS_DISPONIBLE))).toBe(true);
    expect(isStorageStatusDto(wire(STATUS_CORRUPTO))).toBe(true);
    expect(isStorageStatusDto(wire(STATUS_SNAKE))).toBe(false);
    expect(isStorageStatusDto(wire(STATUS_SIN_CLAVE))).toBe(false);
  });

  it("acepta los resúmenes y conversas completos, y rechaza snake_case", () => {
    expect(isConversationSummaryDto(wire(SUMMARY))).toBe(true);
    expect(isConversationSummaryDto(wire(SUMMARY_SNAKE))).toBe(false);
    expect(isConversationRecordDto(wire(CONVERSATION_FULL))).toBe(true);
    expect(isConversationRecordDto(wire(CONVERSATION_MINIMA))).toBe(true);
    expect(isConversationRecordDto(wire(CONVERSATION_SNAKE))).toBe(false);
  });

  it("acepta los cuatro mensajes reales y rechaza las dos variantes rotas", () => {
    for (const payload of [
      MESSAGE_USER,
      MESSAGE_ASSISTANT_DONE,
      MESSAGE_ASSISTANT_STREAMING,
      MESSAGE_ASSISTANT_FAILED,
    ]) {
      expect(isMessageRecordDto(wire(payload))).toBe(true);
    }
    expect(isMessageRecordDto(wire(MESSAGE_SNAKE))).toBe(false);
    expect(isMessageRecordDto(wire(MESSAGE_CONTRATO_ROTO))).toBe(false);
  });

  it("una clave `Option` ausente es un rechazo, nunca un `null` tolerado", () => {
    // Rust emite `"usage":null` siempre; si la clave no está, algo se rompió.
    const message = wire(MESSAGE_USER) as Record<string, unknown>;
    delete message.usage;
    expect(isMessageRecordDto(message)).toBe(false);
    const status = wire(STATUS_DISPONIBLE) as Record<string, unknown>;
    delete status.schemaVersion;
    expect(isStorageStatusDto(status)).toBe(false);
  });

  it("rechaza sub-objetos incompletos (usage/timings/error)", () => {
    expect(isStoredUsageDto({ promptTokens: 5, completionTokens: 7 })).toBe(false);
    expect(
      isStoredUsageDto({ promptTokens: 5, completionTokens: 7, totalTokens: 12 }),
    ).toBe(true);
    // timings: los seis camelCase viajan siempre (el objeto completo puede ser null).
    const timings = {
      promptMs: 1,
      promptPerSecond: null,
      promptPerTokenMs: null,
      predictedMs: null,
      predictedPerSecond: null,
    };
    expect(isStoredTimingsDto(timings)).toBe(false);
    expect(isStoredTimingsDto({ ...timings, predictedPerTokenMs: null })).toBe(true);
    expect(isStoredErrorDto({ code: "x", message: "y" })).toBe(true);
    expect(isStoredErrorDto({ code: "x" })).toBe(false);
    expect(isStorageCommandError({ code: "corrupted", message: "m" })).toBe(true);
  });

  it("rechaza status/roles inventados y un `error` sin forma", () => {
    const base = wire(MESSAGE_ASSISTANT_STREAMING) as Record<string, unknown>;
    expect(isMessageRecordDto({ ...base, status: "interrupted" })).toBe(false);
    expect(isMessageRecordDto({ ...base, role: "system" })).toBe(false);
    expect(isMessageRecordDto({ ...base, error: { code: "x" } })).toBe(false);
    expect(isMessageRecordDto({ ...base, error: "string" })).toBe(false);
  });

  it("el `flatten` de ConversationWithMessages exige registro válido y mensajes válidos", () => {
    expect(isConversationWithMessagesDto(wire(CONVERSATION_WITH_MESSAGES))).toBe(true);
    const record = wire(CONVERSATION_FULL) as Record<string, unknown>;
    // `messages` ausente: rechazo (flatten lo emite siempre).
    expect(isConversationWithMessagesDto(record)).toBe(false);
    expect(isConversationWithMessagesDto({ ...record, messages: [] })).toBe(true);
    expect(
      isConversationWithMessagesDto({ ...record, messages: [wire(MESSAGE_SNAKE)] }),
    ).toBe(false);
  });
});

/* ─────────────── Mapeo de rechazos ─────────────── */

describe("asStorageError", () => {
  it("conserva intacto el rechazo estructurado `{code,message}`", () => {
    const rejection = wire(
      '{"code":"conversationNotFound","message":"La conversación c-9 no existe."}',
    );
    expect(asStorageError(rejection)).toEqual({
      code: "conversationNotFound",
      message: "La conversación c-9 no existe.",
    });
  });

  it("un rechazo de texto plano se declara `ipcRejected`, sin inventar código de dominio", () => {
    expect(asStorageError("no such command")).toEqual({
      code: "ipcRejected",
      message: "no such command",
    });
    expect(asStorageError({ unexpected: true })).toEqual({
      code: "ipcRejected",
      message: "El puente IPC devolvió un error sin forma reconocible.",
    });
  });
});

/* ─────────────── Llamadas IPC: nombres, argumentos y validación ─────────────── */

const PROGRESION_VACIA: MessageProgressInputDto = {
  content: null,
  reasoningContent: null,
  status: null,
  requestId: null,
  profileId: null,
  modelId: null,
  usage: null,
  timings: null,
};

describe("llamadas IPC de almacenamiento", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    runtimeMock.value = true;
  });

  it("storage_status nunca recibe argumentos y valida la respuesta", async () => {
    invokeMock.mockResolvedValue(wire(STATUS_DISPONIBLE));
    await expect(storageStatus()).resolves.toEqual({
      available: true,
      schemaVersion: 1,
      error: null,
    });
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith("storage_status", undefined);
  });

  it("una respuesta con forma rechazada lanza StorageTransportError con el comando", async () => {
    invokeMock.mockResolvedValue(wire(STATUS_SNAKE));
    const error = await storageStatus().catch((err: unknown) => err);
    expect(error).toBeInstanceOf(StorageTransportError);
    expect((error as StorageTransportError).code).toBe("storageShapeRejected");
    expect((error as StorageTransportError).command).toBe("storage_status");
  });

  it("un rechazo IPC estructurado se propaga intacto (la UI reacciona por código)", async () => {
    const rejection = wire(
      '{"code":"terminalConflict","message":"El mensaje m-2 ya está cerrado."}',
    );
    invokeMock.mockRejectedValue(rejection);
    await expect(storageMessageProgress("m-2", PROGRESION_VACIA)).rejects.toEqual(
      rejection,
    );
  });

  it("los argumentos viajan con los nombres exactos de los comandos Rust", async () => {
    invokeMock.mockResolvedValue(null);
    await storageConversationGet("c-1");
    expect(invokeMock).toHaveBeenLastCalledWith("storage_conversation_get", {
      conversationId: "c-1",
    });

    invokeMock.mockResolvedValue(true);
    await storageConversationRename("c-1", "Nuevo título");
    expect(invokeMock).toHaveBeenLastCalledWith("storage_conversation_rename", {
      conversationId: "c-1",
      newTitle: "Nuevo título",
    });

    await storageConversationDelete("c-1");
    expect(invokeMock).toHaveBeenLastCalledWith("storage_conversation_delete", {
      conversationId: "c-1",
    });

    const newConversation: NewConversationInputDto = {
      id: "c-1",
      title: "t",
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1,
      updatedAtMs: 2,
    };
    invokeMock.mockResolvedValue(wire(CONVERSATION_MINIMA));
    await storageConversationCreate(newConversation);
    expect(invokeMock).toHaveBeenLastCalledWith("storage_conversation_create", {
      input: newConversation,
    });

    const newMessage: NewMessageInputDto = {
      id: "m-1",
      role: "assistant",
      content: "",
      reasoningContent: null,
      status: "submitting",
      requestId: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1,
    };
    invokeMock.mockResolvedValue(wire(MESSAGE_ASSISTANT_STREAMING));
    await storageMessageAppend("c-1", newMessage);
    expect(invokeMock).toHaveBeenLastCalledWith("storage_message_append", {
      conversationId: "c-1",
      input: newMessage,
    });

    const finish: MessageFinishInputDto = {
      status: "completed",
      content: "Final",
      reasoningContent: null,
      requestId: null,
      profileId: null,
      modelId: null,
      finishReason: "stop",
      error: null,
      usage: null,
      timings: null,
    };
    invokeMock.mockResolvedValue(wire(MESSAGE_ASSISTANT_DONE));
    await storageMessageFinish("m-1", finish);
    expect(invokeMock).toHaveBeenLastCalledWith("storage_message_finish", {
      messageId: "m-1",
      input: finish,
    });
  });

  it("storage_conversation_get devuelve `null` declarado cuando la conversación no existe", async () => {
    invokeMock.mockResolvedValue(null);
    await expect(storageConversationGet("c-perdida")).resolves.toBeNull();
  });

  it("rechaza un listado con cualquier elemento de forma inválida", async () => {
    invokeMock.mockResolvedValue([wire(SUMMARY), wire(SUMMARY_SNAKE)]);
    await expect(storageConversationsList()).rejects.toBeInstanceOf(
      StorageTransportError,
    );
    invokeMock.mockResolvedValue([]);
    await expect(storageConversationsList()).resolves.toEqual([]);
  });

  it("el puerto Tauri falla declarado fuera del escritorio, sin tocar invoke", async () => {
    runtimeMock.value = false;
    const port = createTauriStoragePort();
    await expect(port.status()).rejects.toEqual({
      code: "storageUnavailable",
      message:
        "El almacenamiento de conversaciones solo existe en la aplicación de escritorio.",
    });
    await expect(port.listConversations()).rejects.toEqual(
      expect.objectContaining({ code: "storageUnavailable" }),
    );
    await expect(port.getConversation("c-1")).rejects.toEqual(
      expect.objectContaining({ code: "storageUnavailable" }),
    );
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("el puerto Tauri delega en las llamadas validadas dentro del escritorio", async () => {
    invokeMock.mockResolvedValue(wire(STATUS_DISPONIBLE));
    const port = createTauriStoragePort();
    await expect(port.status()).resolves.toEqual({
      available: true,
      schemaVersion: 1,
      error: null,
    });
    expect(invokeMock).toHaveBeenCalledWith("storage_status", undefined);
  });
});