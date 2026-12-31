/**
 * Memoria en disco (T12) en el Chat: qué conversación se le dice a Rust que está abierta, y lo que
 * se cuenta de ella en «Detalles». Guardar y recuperar se prueba en Rust (`engines/disk_memory`).
 */
import { act, fireEvent, renderHook, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, channels } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  channels: {
    create: (_: (message: unknown) => void): { toJSON(): string } => ({ toJSON: () => "" }),
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class {
    private readonly inner: { toJSON(): string };
    constructor(onmessage: (message: unknown) => void) {
      this.inner = channels.create(onmessage);
    }
    toJSON(): string {
      return this.inner.toJSON();
    }
  },
}));

import type { ConversationMemoryDto } from "../../../lib/diskMemory";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { KEPT_MS, SETTLED_MS, useDiskMemory, type DiskMemoryOptions } from "../useDiskMemory";
import { ChatApp, SLOW, openConversation, send, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
let about: ConversationMemoryDto;
/** Lo que tarda Rust en recuperarla. */
let recall: () => Promise<void>;
const opened = () =>
  invokeMock.mock.calls
    .filter(([command]) => command === "conversation_opened")
    .map(([, args]) => (args as { conversationId: string | null }).conversationId);
const last = () => opened()[opened().length - 1];
const settled = () => wait(SETTLED_MS + 100);

beforeEach(() => {
  about = { works: true, bytes: null, recoveredMs: null, rereadMs: null };
  recall = async () => undefined;
  app = new ChatApp(invokeMock, channels, { manualWorker: true });
  app.seed("a", "Una", 1);
  app.seed("b", "Otra", 1);
  app.intercept = async (command) => {
    if (command === "conversation_opened") {
      await recall();
      return { value: null };
    }
    return command === "conversation_memory" ? about : undefined;
  };
  setPreferences("es", "advanced");
});
afterEach(() => {
  if (app.ipc.activeTurnRequestId !== null) app.ipc.emitTerminalForActiveTurn("completed");
  app.close();
});

const facts = () => {
  const section = screen.getByRole("region", { name: "Conversación" });
  return within(section)
    .queryAllByRole("definition")
    .map((value) => `${value.previousElementSibling?.textContent}: ${value.textContent}`);
};

describe("qué conversación está abierta", () => {
  it("se dice al pararse en una, no en cada una por la que se pasa", async () => {
    await app.open();
    await openConversation("Una");
    await settled();
    expect(last()).toBe("a");
    const before = opened().length;
    await openConversation("Otra");
    await openConversation("Una");
    await openConversation("Otra");
    await settled();
    expect(opened().slice(before)).toEqual(["b"]);
  });

  it("una nueva también cuenta: la anterior se deja", async () => {
    await app.open();
    await openConversation("Una");
    await settled();
    fireEvent.click(screen.getAllByRole("button", { name: /Nueva conversación/ })[0]!);
    await settled();
    expect(last()).toBeNull();
  });

  it("contestando no se dice nada; al acabar, sí", async () => {
    await app.open();
    await openConversation("Una");
    await settled();
    await send("Sigue");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    const before = opened().length;
    await settled();
    expect(opened()).toHaveLength(before);
    app.ipc.emitTerminalForActiveTurn("completed");
    await waitFor(() => expect(opened().length).toBeGreaterThan(before), SLOW);
    expect(last()).toBe("a");
  });

  it("sin motor no hay nada que recuperar", async () => {
    app.status = { ...app.status, state: "stopped", active: false, profileId: null };
    await app.open();
    await openConversation("Una");
    await settled();
    expect(opened()).toEqual([]);
  });

  it("si tarda se dice, y al acabar se quita", async () => {
    let finish = (): void => undefined;
    recall = () => new Promise((resolve) => (finish = resolve));
    await app.open();
    await openConversation("Una");
    await settled();
    expect(screen.queryByText("Recordando esta conversación…")).toBeNull();
    await screen.findByText("Recordando esta conversación…", undefined, SLOW);
    finish();
    await waitFor(() => expect(screen.queryByText("Recordando esta conversación…")).toBeNull(), SLOW);
  });
});

describe("Detalles", () => {
  it("dice si está guardada, y lo que ahorró al volver", async () => {
    await app.open();
    await openConversation("Una");
    await waitFor(() => expect(facts()).toEqual(["En disco: Sin guardar"]), SLOW);
    about = { works: true, bytes: 391e6, recoveredMs: 520, rereadMs: 8_210 };
    await openConversation("Otra");
    await waitFor(
      () =>
        expect(facts()).toEqual([
          "En disco: 391 MB",
          "Al volver: Recuperada en 520 ms (releerla, unos 8,2 s)",
        ]),
      SLOW,
    );
  });

  it("con un motor que no guarda, solo si ya había algo", async () => {
    about = { ...about, works: false };
    await app.open();
    await openConversation("Una");
    await settled();
    expect(facts()).toEqual([]);
    about = { ...about, bytes: 79e6 };
    await openConversation("Otra");
    await waitFor(() => expect(facts()).toEqual(["En disco: 79 MB"]), SLOW);
  });

  it("en Sencillo no se pregunta", async () => {
    setPreferences("es", "simple");
    await app.open();
    await openConversation("Una");
    await settled();
    expect(last()).toBe("a");
    expect(invokeMock.mock.calls.some(([command]) => command === "conversation_memory")).toBe(false);
  });
});

describe("el gancho", () => {
  const start = (): DiskMemoryOptions => ({
    enabled: true,
    engine: 3,
    conversationId: "a",
    answering: false,
    detailed: false,
  });
  const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
  const looks = () => invokeMock.mock.calls.filter(([command]) => command === "conversation_memory").length;
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("con otro arranque del motor se vuelve a decir", async () => {
    const view = renderHook((options: DiskMemoryOptions) => useDiskMemory(options), {
      initialProps: start(),
    });
    await pass(SETTLED_MS);
    expect(opened()).toEqual(["a"]);
    view.rerender({ ...start(), engine: null });
    await pass(SETTLED_MS * 3);
    expect(opened()).toEqual(["a"]);
    view.rerender({ ...start(), engine: 4 });
    await pass(SETTLED_MS);
    expect(opened()).toEqual(["a", "a"]);
    // También sin haberlo visto parado.
    view.rerender({ ...start(), engine: 5 });
    await pass(SETTLED_MS);
    expect(opened()).toEqual(["a", "a", "a"]);
    view.rerender({ ...start(), engine: 6, enabled: false });
    await pass(SETTLED_MS * 3);
    expect(opened()).toEqual(["a", "a", "a"]);
    view.unmount();
  });

  it("al acabar de recuperarla cuenta lo que ha ahorrado, y nunca lo de otra", async () => {
    let finish = (): void => undefined;
    recall = () => new Promise((resolve) => (finish = resolve));
    const view = renderHook((options: DiskMemoryOptions) => useDiskMemory(options), {
      initialProps: { ...start(), detailed: true },
    });
    await pass(SETTLED_MS);
    expect(view.result.current.about?.recoveredMs).toBeNull();
    about = { ...about, bytes: 391e6, recoveredMs: 520, rereadMs: 8_210 };
    await act(async () => finish());
    expect(view.result.current.about?.recoveredMs).toBe(520);
    // La otra aún no se sabe: no se enseña lo de esta.
    view.rerender({ ...start(), detailed: true, conversationId: "b" });
    expect(view.result.current.about).toBeNull();
    view.unmount();
  });

  it("vuelve a mirar cuando Rust ya la habrá guardado, y luego no hace nada más", async () => {
    const view = renderHook(() => useDiskMemory({ ...start(), detailed: true }));
    await pass(SETTLED_MS);
    const before = looks();
    expect(view.result.current.about).toEqual(about);
    about = { ...about, bytes: 391e6 };
    await pass(KEPT_MS);
    expect(looks()).toBe(before + 1);
    expect(view.result.current.about?.bytes).toBe(391e6);
    await pass(KEPT_MS * 10);
    expect(looks()).toBe(before + 1);
    view.unmount();
  });
});
