/**
 * Pruebas de regresión del panel experimental (T0.I3.3-D).
 *
 * Alcance DECLARADO: se ejercita el panel REAL (ciclo de vida del turno,
 * gates de los controles, correlación de eventos por `requestId`, recarga del
 * historial, lista de recuperables) con el stack completo de su capa de
 * estado bajo StrictMode y DOS sustitutos controlados:
 *
 * - el IPC de Tauri (`invoke` + `Channel`) guionizado en memoria: ninguna
 *   base real, ningún motor real, ningún comando de producción;
 * - el backend falso replica el comportamiento observable de la ruta
 *   experimental para las operaciones del contrato (par de mensajes del
 *   turno, rastreo por par, veredicto de abandono, reconciliación preservante).
 *
 * Las GARANTÍAS de dominio (autoridad, admisión, terminal, persistencia
 * incremental, reconciliación) viven en Rust y se demuestran en
 * `src-tauri/src/experimental/tests.rs`. Aquí se fija el contrato de la
 * INTERFAZ: los controles reflejan el estado real de la operación.
 */

import { StrictMode } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// El IPC de Tauri se sustituye por un backend guionizado (invoke + Channel).
const { invokeMock, channelCallbacks } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  channelCallbacks: [] as Array<(message: unknown) => void>,
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class FakeChannel {
    constructor(onMessage: (message: unknown) => void) {
      channelCallbacks.push(onMessage);
    }
    toJSON(): string {
      return `__CHANNEL__:${channelCallbacks.length - 1}`;
    }
  },
}));

import { ExperimentalPanel } from "../ExperimentalPanel";
import type {
  ConversationRecordDto,
  MessageRecordDto,
  StoredMessageStatusDto,
} from "../../../lib/storage";
import {
  cancelled,
  completed,
  delta,
  failed,
  started,
} from "../../../lib/__tests__/inferenceTestKit";

/* ─────────────── Backend experimental falso (en memoria) ─────────────── */

interface StoredConversation {
  record: ConversationRecordDto;
  messages: MessageRecordDto[];
}

interface FakeState {
  calls: Array<{ command: string; args: Record<string, unknown> }>;
  conversations: Map<string, StoredConversation>;
  /** Guiones de rechazo (null = la operación tiene éxito). */
  beginReject: { code: string; message: string } | null;
  confirmReject: { code: string; message: string } | null;
  abandonReject: { code: string; message: string } | null;
  reconcileReject: { code: string; message: string } | null;
  cancelOutcome: "cancelled" | "alreadyCompleted";
  requestSeq: number;
  seqCounter: number;
}

function makeConversation(id: string, now: number): ConversationRecordDto {
  return {
    id,
    title: `Conversación ${id.slice(0, 8)}`,
    systemPrompt: null,
    profileId: null,
    modelId: null,
    createdAtMs: now,
    updatedAtMs: now,
  };
}

function makeMessage(
  overrides: Partial<MessageRecordDto> &
    Pick<MessageRecordDto, "id" | "conversationId" | "role">,
): MessageRecordDto {
  return {
    seq: 0,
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
    createdAtMs: Date.now(),
    ...overrides,
  };
}

function createFakeState(): FakeState {
  return {
    calls: [],
    conversations: new Map(),
    beginReject: null,
    confirmReject: null,
    abandonReject: null,
    reconcileReject: null,
    cancelOutcome: "cancelled",
    requestSeq: 0,
    seqCounter: 0,
  };
}

/** IPC falso: enruta cada comando al comportamiento de la ruta experimental
 *  que replica (par del turno, sellado del requestId, veredicto de abandono,
 *  reconciliación preservante). Ninguna prueba toca el backend real. */
async function fakeInvoke(
  state: FakeState,
  command: string,
  args: Record<string, unknown>,
): Promise<unknown> {
  state.calls.push({ command, args });
  // El IPC real nunca resuelve de forma sincrónica.
  await new Promise((resolve) => setTimeout(resolve, 0));
  const now = Date.now();
  switch (command) {
    case "experimental_status":
      return {
        route: "experimental-ipc",
        windowLabel: "experimental",
        eventDelivery: "ipc-channel",
        document: "active",
        legitimateUrl: "http://localhost:1420/",
        webviewDestroyedInvalidates: true,
        storageAvailable: true,
        storageSchemaVersion: 1,
        storageError: null,
        dbPath: "C:\\temp\\lawa-experimental-ipc\\run-x\\conversations.sqlite3",
        dbIsTemporary: true,
        // T0.I5: el contrato del estado declarado incluye el modo de
        // almacenamiento y la recuperación de arranque (campos obligatorios
        // de la guarda).
        storageMode: "temporary",
        startupRecovery: { state: "done", reconciledCount: 0, error: null },
        productionPersistenceDisabled: true,
        // T0.I4: el contrato del estado declarado incluye el perfil que la
        // ruta estampa en sus turnos (campo obligatorio de la guarda).
        turnProfileId: "experimental-test-engine",
        testEngine: { port: 43100, scenario: "stream" },
      };
    case "experimental_conversation_create": {
      const input = args.input as { id: string; title: string };
      if (state.conversations.has(input.id)) {
        throw { code: "conversationIdAlreadyExists", message: "ya existe" };
      }
      const conversation: StoredConversation = {
        record: { ...makeConversation(input.id, now), title: input.title },
        messages: [],
      };
      state.conversations.set(input.id, conversation);
      return { ...conversation.record };
    }
    case "experimental_conversation_get": {
      const conversation = state.conversations.get(
        args.conversationId as string,
      );
      if (conversation === undefined) return null;
      return {
        ...conversation.record,
        messages: conversation.messages.map((message) => ({ ...message })),
      };
    }
    case "experimental_turn_begin": {
      if (state.beginReject !== null) {
        throw { ...state.beginReject };
      }
      const input = args.input as {
        conversationId: string;
        userMessage: { id: string; content: string };
        assistantMessage: { id: string };
      };
      const conversation = state.conversations.get(input.conversationId);
      if (conversation === undefined) {
        throw { code: "conversationNotFound", message: "no existe" };
      }
      state.seqCounter += 1;
      conversation.messages.push(
        makeMessage({
          id: input.userMessage.id,
          conversationId: input.conversationId,
          role: "user",
          content: input.userMessage.content,
          seq: conversation.messages.length + 1,
          createdAtMs: now,
        }),
        makeMessage({
          id: input.assistantMessage.id,
          conversationId: input.conversationId,
          role: "assistant",
          status: "streaming",
          seq: conversation.messages.length + 1,
          createdAtMs: now,
        }),
      );
      state.requestSeq += 1;
      return { requestId: `inf-${state.requestSeq}` };
    }
    case "experimental_turn_confirm": {
      if (state.confirmReject !== null) {
        throw { ...state.confirmReject };
      }
      const input = args.input as {
        conversationId: string;
        requestId: string;
        messageId: string;
        finish: {
          status: StoredMessageStatusDto;
          content: string;
          reasoningContent: string | null;
          requestId: string | null;
          finishReason: string | null;
          error: { code: string; message: string } | null;
        };
      };
      const conversation = state.conversations.get(input.conversationId);
      const message = conversation?.messages.find(
        (candidate) => candidate.id === input.messageId,
      );
      if (message === undefined) {
        throw { code: "untrackedTurn", message: "par no rastreado" };
      }
      // El gateway sella con el id rastreado (el DTO lo ignora).
      message.status = input.finish.status;
      message.content = input.finish.content;
      if (input.finish.reasoningContent !== null) {
        message.reasoningContent = input.finish.reasoningContent;
      }
      message.requestId = input.requestId;
      if (input.finish.finishReason !== null) {
        message.finishReason = input.finish.finishReason;
      }
      if (input.finish.error !== null) {
        message.error = input.finish.error;
      }
      return { ...message };
    }
    case "experimental_turn_abandon": {
      if (state.abandonReject !== null) {
        throw { ...state.abandonReject };
      }
      const input = args.input as {
        conversationId: string;
        messageId: string;
      };
      const conversation = state.conversations.get(input.conversationId);
      const message = conversation?.messages.find(
        (candidate) => candidate.id === input.messageId,
      );
      if (message === undefined) {
        throw { code: "untrackedTurn", message: "par no rastreado" };
      }
      // Veredicto de la re-lectura: terminal = confirmada.
      const confirmed =
        message.status !== null &&
        ["completed", "cancelled", "failed", "disconnected"].includes(
          message.status,
        );
      return { record: { ...message }, confirmed };
    }
    case "experimental_turn_cancel":
      return {
        requestId: args.requestId as string,
        outcome: state.cancelOutcome,
      };
    case "experimental_turn_reconcile": {
      if (state.reconcileReject !== null) {
        throw { ...state.reconcileReject };
      }
      const input = args.input as {
        conversationId: string;
        messageId: string;
        outcome: {
          status: StoredMessageStatusDto;
          error: { code: string; message: string } | null;
        };
      };
      const conversation = state.conversations.get(input.conversationId);
      const message = conversation?.messages.find(
        (candidate) => candidate.id === input.messageId,
      );
      if (message === undefined) {
        throw { code: "messageNotFound", message: "no existe" };
      }
      if (message.role !== "assistant") {
        throw { code: "invalidInput", message: "no es del asistente" };
      }
      // Cierre preservante: sólo el desenlace; los datos almacenados se
      // conservan (COALESCE del store real).
      const alreadyTerminal =
        message.status !== null &&
        ["completed", "cancelled", "failed", "disconnected"].includes(
          message.status,
        );
      if (!alreadyTerminal) {
        message.status = input.outcome.status;
        if (input.outcome.error !== null) {
          message.error = input.outcome.error;
        }
        return { record: { ...message }, written: true };
      }
      return { record: { ...message }, written: false };
    }
    default:
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
  }
}

/* ─────────────── Ayudantes de la suite ─────────────── */

let state: FakeState;

beforeEach(() => {
  state = createFakeState();
  channelCallbacks.length = 0;
  invokeMock.mockReset();
  invokeMock.mockImplementation((command: string, args: Record<string, unknown>) =>
    fakeInvoke(state, command, args ?? {}),
  );
});

afterEach(() => {
  cleanup();
});

function renderPanel() {
  return render(
    <StrictMode>
      <ExperimentalPanel />
    </StrictMode>,
  );
}

/** Espera el estado declarado de la ruta (carga inicial). */
async function waitForRouteStatus(): Promise<void> {
  await waitFor(() => {
    expect(screen.getByText("experimental-ipc")).toBeDefined();
  });
}

async function clickButton(name: RegExp | string): Promise<void> {
  const button = screen.getByRole("button", { name });
  await waitFor(() => {
    expect(button).toBeDefined();
  });
  fireEvent.click(button);
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

/** Crea una conversación y espera su aviso. Devuelve su id. */
async function createConversation(): Promise<string> {
  await clickButton(/Crear conversación/);
  await waitFor(() => {
    expect(screen.getByText(/creada en la base temporal/)).toBeDefined();
  });
  const ids = [...state.conversations.keys()];
  expect(ids.length).toBeGreaterThan(0);
  return ids[ids.length - 1];
}

/** Inicia un turno y espera su admisión. Devuelve el `requestId`. */
async function beginTurn(): Promise<string> {
  await clickButton(/Iniciar turno/);
  await waitFor(() => {
    expect(screen.getByText(/Turno admitido/)).toBeDefined();
  });
  expect(state.requestSeq).toBeGreaterThan(0);
  return `inf-${state.requestSeq}`;
}

/** Entrega un evento por el canal del turno (el `Channel` lo creó el
 *  transporte en `turn.begin`). */
function emitEvent(event: unknown): void {
  expect(channelCallbacks.length).toBeGreaterThan(0);
  const callback = channelCallbacks[channelCallbacks.length - 1];
  act(() => {
    callback(event);
  });
}

function callCount(command: string): number {
  return state.calls.filter((call) => call.command === command).length;
}

/** Estado de habilitación de un control (botón/select): el proyecto no usa
 *  `@testing-library/jest-dom`; se comprueba la propiedad `disabled` real. */
function isDisabled(element: Element): boolean {
  return (element as HTMLButtonElement).disabled === true;
}

/* ─────────────── Creación y selección de conversaciones ─────────────── */

describe("conversaciones experimentales", () => {
  it("mantiene «Crear conversación» disponible tras crear la primera y permite seleccionar varias", async () => {
    renderPanel();
    await waitForRouteStatus();

    // La primera conversación se crea…
    const firstId = await createConversation();
    // …y el botón SIGUE disponible (defecto T0.I3.3-D: quedaba deshabilitado
    // tras la primera: `disabled={conversationId !== null}`).
    const createButton = screen.getByRole("button", {
      name: /Crear conversación/,
    });
    expect(isDisabled(createButton)).toBe(false);

    // Se crea una segunda y aparecen las dos en el selector.
    const secondId = await createConversation();
    expect(firstId).not.toBe(secondId);
    const select = screen.getByLabelText("Conversación");
    const options = within(select).getAllByRole("option");
    expect(options).toHaveLength(2);

    // Seleccionar la primera carga SU historial (la selección manual de
    // conversación funciona sobre el registro de la sesión).
    fireEvent.change(select, { target: { value: firstId } });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await waitFor(() => {
      const getCalls = state.calls.filter(
        (call) => call.command === "experimental_conversation_get",
      );
      expect(
        getCalls.some((call) => call.args.conversationId === firstId),
      ).toBe(true);
    });

    // Seleccionar la segunda también.
    fireEvent.change(select, { target: { value: secondId } });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await waitFor(() => {
      const getCalls = state.calls.filter(
        (call) => call.command === "experimental_conversation_get",
      );
      expect(
        getCalls.some((call) => call.args.conversationId === secondId),
      ).toBe(true);
    });
    expect(screen.getByText(secondId)).toBeDefined();
  });

  it("deshabilita crear y seleccionar conversaciones con operaciones incompatibles pendientes", async () => {
    renderPanel();
    await waitForRouteStatus();
    await createConversation();

    // Con un turno generando (operación incompatible pendiente), crear y
    // seleccionar quedan deshabilitados.
    await beginTurn();
    emitEvent(started("inf-1"));
    emitEvent(delta("inf-1", 1, "parcial"));
    await waitFor(() => {
      expect(
        isDisabled(screen.getByRole("button", { name: /Iniciar turno/ })),
      ).toBe(true);
    });
    expect(
      isDisabled(screen.getByRole("button", { name: /Crear conversación/ })),
    ).toBe(true);
    expect(isDisabled(screen.getByLabelText("Conversación"))).toBe(true);
  });
});

/* ─────────────── Ciclo de vida del turno: confirmar ─────────────── */

describe("confirmación terminal", () => {
  it("habilita los controles con el terminal observado y los deshabilita tras confirmar (sin duplicar la operación)", async () => {
    renderPanel();
    await waitForRouteStatus();
    await createConversation();
    const requestId = await beginTurn();
    emitEvent(started(requestId));
    emitEvent(delta(requestId, 1, "Hola"));
    emitEvent(completed(requestId));

    // Con el desenlace terminal observado: Confirmar/Abandonar disponibles,
    // Cancelar ya NO (la petición está finalizada).
    await waitFor(() => {
      expect(
        isDisabled(screen.getByRole("button", { name: /Confirmar terminal/ })),
      ).toBe(false);
    });
    expect(
      isDisabled(screen.getByRole("button", { name: /Abandonar/ })),
    ).toBe(false);
    expect(isDisabled(screen.getByRole("button", { name: /Cancelar/ }))).toBe(
      true,
    );

    // Doble clic dentro del mismo tick: la guarda de reentrancia SÍNCRONA
    // impide la operación duplicada (el estado `busy` se aplica en el
    // siguiente render; sin la guarda, dos clicks simultáneos lanzaban dos
    // confirmaciones —la segunda recibía `untrackedTurn`).
    const confirmButton = screen.getByRole("button", {
      name: /Confirmar terminal/,
    });
    fireEvent.click(confirmButton);
    fireEvent.click(confirmButton);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });

    await waitFor(() => {
      expect(screen.getByText(/Terminal confirmado/)).toBeDefined();
    });
    expect(callCount("experimental_turn_confirm")).toBe(1);

    // Tras confirmar: los controles del turno quedan deshabilitados (la
    // operación ya se realizó; repetirla provocaba `untrackedTurn`).
    expect(
      isDisabled(screen.getByRole("button", { name: /Confirmar terminal/ })),
    ).toBe(true);
    expect(isDisabled(screen.getByRole("button", { name: /Abandonar/ }))).toBe(
      true,
    );
    // Y la ruta queda disponible para un nuevo turno.
    expect(
      isDisabled(screen.getByRole("button", { name: /Iniciar turno/ })),
    ).toBe(false);
  });

  it("muestra el estado resuelto y el historial recargado tras confirmar", async () => {
    renderPanel();
    await waitForRouteStatus();
    const conversationId = await createConversation();
    const requestId = await beginTurn();
    emitEvent(started(requestId));
    emitEvent(delta(requestId, 1, "Hola"));
    emitEvent(completed(requestId));
    await clickButton(/Confirmar terminal/);
    await waitFor(() => {
      expect(screen.getByText(/resuelto: confirmado/)).toBeDefined();
    });
    // El historial se recargó desde la base: el mensaje asistente figura
    // terminal con su requestId sellado.
    await waitFor(() => {
      expect(screen.getAllByText("completed").length).toBeGreaterThan(0);
    });
    const getCalls = state.calls.filter(
      (call) => call.command === "experimental_conversation_get",
    );
    expect(
      getCalls.some((call) => call.args.conversationId === conversationId),
    ).toBe(true);
  });
});

/* ─────────────── Ciclo de vida del turno: abandonar + reconciliar ─────────────── */

describe("abandono de la escritura terminal", () => {
  it("deshabilita los controles tras abandonar, recarga el historial y ofrece el mensaje recuperable", async () => {
    renderPanel();
    await waitForRouteStatus();
    await createConversation();
    const requestId = await beginTurn();
    emitEvent(started(requestId));
    emitEvent(delta(requestId, 1, "Hola"));
    emitEvent(completed(requestId));

    // Doble clic simultáneo sobre Abandonar: una sola operación.
    const abandonButton = screen.getByRole("button", { name: /Abandonar/ });
    fireEvent.click(abandonButton);
    fireEvent.click(abandonButton);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await waitFor(() => {
      expect(
        screen.getByText(/Abandono: el mensaje sigue NO terminal/),
      ).toBeDefined();
    });
    expect(callCount("experimental_turn_abandon")).toBe(1);

    // Controles del turno deshabilitados tras el abandono.
    expect(
      isDisabled(screen.getByRole("button", { name: /Confirmar terminal/ })),
    ).toBe(true);
    expect(isDisabled(screen.getByRole("button", { name: /Abandonar/ }))).toBe(
      true,
    );

    // El historial YA NO queda desactualizado tras abandonar (defecto
    // T0.I3.3-D): se recargó desde la base y el mensaje figura NO terminal.
    await waitFor(() => {
      expect(screen.getAllByText("streaming").length).toBeGreaterThan(0);
    });

    // La selección de mensajes del asistente REALMENTE recuperables sustituye
    // la selección manual de identificadores: el mensaje abandonado (no
    // terminal) aparece en la lista de reconciliación con su acción.
    await waitFor(() => {
      expect(
        isDisabled(screen.getByRole("button", { name: /Reconciliar/ })),
      ).toBe(false);
    });
    await clickButton(/Reconciliar/);
    await waitFor(() => {
      expect(
        screen.getByText(/Reconciliación: terminal escrito/),
      ).toBeDefined();
    });
    expect(callCount("experimental_turn_reconcile")).toBe(1);
    // Tras reconciliar, el mensaje ya no es recuperable (quedó terminal).
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: /Reconciliar/ }),
      ).toBeNull();
    });
  });
});

/* ─────────────── Ciclo de vida del turno: cancelar ─────────────── */

describe("cancelación", () => {
  it("se solicita una sola vez (doble clic) y queda deshabilitada sobre peticiones finalizadas", async () => {
    renderPanel();
    await waitForRouteStatus();
    await createConversation();
    const requestId = await beginTurn();
    emitEvent(started(requestId));
    emitEvent(delta(requestId, 1, "Hola"));

    // Generando: Cancelar disponible.
    await waitFor(() => {
      expect(
        isDisabled(screen.getByRole("button", { name: /Cancelar/ })),
      ).toBe(false);
    });

    // Doble clic simultáneo: una sola cancelación (la duplicación sobre una
    // petición finalizada clasificaba `requestUnknown`).
    const cancelButton = screen.getByRole("button", { name: /Cancelar/ });
    fireEvent.click(cancelButton);
    fireEvent.click(cancelButton);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    await waitFor(() => {
      expect(screen.getByText(/Cancelación SOLICITADA/)).toBeDefined();
    });
    expect(callCount("experimental_turn_cancel")).toBe(1);

    // Solicitada: el botón queda deshabilitado (ya no se puede duplicar la
    // solicitud mientras el worker desmonta).
    expect(
      isDisabled(
        screen.getByRole("button", { name: /Cancelación solicitada/ }),
      ),
    ).toBe(true);

    // La petición finaliza (terminal `cancelled` tras el desmontaje real):
    // el control de cancelación sigue deshabilitado (la petición está
    // finalizada; su etiqueta refleja la solicitud emitida) y los controles
    // del turno se habilitan.
    emitEvent(cancelled(requestId));
    await waitFor(() => {
      expect(
        isDisabled(
          screen.getByRole("button", { name: /Confirmar terminal/ }),
        ),
      ).toBe(false);
    });
    expect(isDisabled(screen.getByRole("button", { name: /Cancel/ }))).toBe(
      true,
    );
  });
});

/* ─────────────── Admisión rechazada + errores de inferencia ─────────────── */

describe("admisión rechazada y errores", () => {
  it("conserva el turno anterior ante una admisión rechazada", async () => {
    renderPanel();
    await waitForRouteStatus();
    await createConversation();
    const requestId = await beginTurn();
    emitEvent(started(requestId));
    emitEvent(delta(requestId, 1, "Hola"));
    emitEvent(completed(requestId));
    await clickButton(/Confirmar terminal/);
    await waitFor(() => {
      expect(screen.getByText(/resuelto: confirmado/)).toBeDefined();
    });

    // El siguiente turno se rechaza (guion: `inferenceActive`).
    state.beginReject = {
      code: "inferenceActive",
      message: "Ya hay una inferencia en curso",
    };
    await clickButton(/Iniciar turno/);
    await waitFor(() => {
      expect(screen.getByRole("alert")).toBeDefined();
    });
    expect(screen.getByRole("alert").textContent).toContain("inferenceActive");

    // El turno anterior se CONSERVA: su identificador, su resolución y sus
    // controles (deshabilitados por estar resuelto) siguen en la vista.
    expect(screen.getByText(requestId)).toBeDefined();
    expect(screen.getByText(/resuelto: confirmado/)).toBeDefined();
    expect(
      isDisabled(screen.getByRole("button", { name: /Confirmar terminal/ })),
    ).toBe(true);
    // Y la ruta sigue disponible para reintentar (sin turno activo).
    expect(
      isDisabled(screen.getByRole("button", { name: /Iniciar turno/ })),
    ).toBe(false);
  });

  it("muestra el error de inferencia completo (código y mensaje del desenlace real)", async () => {
    renderPanel();
    await waitForRouteStatus();
    await createConversation();
    const requestId = await beginTurn();
    emitEvent(started(requestId));
    emitEvent(delta(requestId, 1, "Parcial "));
    emitEvent(failed(requestId, "streamAborted", "el flujo se abortó"));

    // El error de inferencia NO se limita al discriminante del terminal: se
    // muestra el código y el mensaje completos (defecto T0.I3.3-D).
    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toContain("streamAborted");
    });
    expect(screen.getByRole("alert").textContent).toContain(
      "el flujo se abortó",
    );
    // El parcial recibido se exhibe (contenido del turno).
    expect(screen.getByText(/Parcial/)).toBeDefined();
  });
});
