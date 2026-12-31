/**
 * T10 · fase 2 — Compactar: cuando la conversación ya no cabe, el modelo la resume y lee el
 * resumen; y se puede pedir con un botón. Con la `App` real y Rust imitado: resumir de verdad
 * se prueba en Rust (`engines/chat_ipc/compact`).
 */
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, channels, heard } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  channels: {
    create: (_: (message: unknown) => void): { toJSON(): string } => ({ toJSON: () => "" }),
  },
  /** El último canal que se ha abierto. */
  heard: { tell: (_: unknown): void => undefined },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class {
    private readonly inner: { toJSON(): string };
    constructor(onmessage: (message: unknown) => void) {
      heard.tell = onmessage;
      this.inner = channels.create(onmessage);
    }
    toJSON(): string {
      return this.inner.toJSON();
    }
  },
}));

import type { SummaryDto } from "../../../lib/inference";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { ChatApp, SLOW, messages, openConversation, send, sendButton, type } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
let answers: Record<string, (args: Record<string, unknown>) => unknown>;
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

beforeEach(() => {
  answers = {};
  app = new ChatApp(invokeMock, channels, { manualWorker: true });
  app.contextTokens = 8_192;
  app.seed("larga", "Larga", 3);
  app.intercept = (command, args) => answers[command]?.(args);
  // «Detalles», donde está el botón, es de Avanzado.
  setPreferences("es", "advanced");
});
afterEach(() => {
  if (app.ipc.activeTurnRequestId !== null) app.ipc.emitTerminalForActiveTurn("completed");
  app.close();
});

const summary = (messageId: string, content = "Hablamos de **peras**."): SummaryDto => ({
  messageId,
  content,
  modelId: "m",
  createdAtMs: 1,
});
const note = () => screen.queryByText(/mensajes de arriba están resumidos/);
/** Detrás de cuántos mensajes está la nota. */
const place = () => {
  const items = Array.from(
    messages().querySelectorAll(".law-workspace__message, .law-chat__summary"),
  );
  return items.findIndex((item) => item.classList.contains("law-chat__summary"));
};
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });

describe("si no cabe, se resume sola", () => {
  it("dice que está resumiendo y después hasta dónde, con el resumen a la vista", async () => {
    await app.open();
    await openConversation("Larga");
    await send("Otra más");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    let index = 1_000;
    const emit = (event: Record<string, unknown>) =>
      app.ipc.emit(app.ipc.lastChannelIndex, {
        requestId: app.ipc.activeTurnRequestId,
        index: (index += 1),
        ...event,
      });
    emit({ type: "working", working: { stage: "summarizing", done: 30, total: 120 } });
    expect(await screen.findByText(/Releyendo la conversación para resumirla… 25 %/)).toBeTruthy();
    emit({ type: "working", working: { stage: "summarizing", done: 9, total: 0 } });
    expect(await screen.findByText("Resumiendo lo anterior para hacer sitio…")).toBeTruthy();
    emit({ type: "working", working: null });
    emit({ type: "summary", summary: summary("larga-m3") });
    await waitFor(() => expect(note()).not.toBeNull());
    expect(screen.queryByText("Resumiendo lo anterior para hacer sitio…")).toBeNull();
    expect(note()!.textContent).toContain("Los 4 mensajes de arriba");
    expect(place()).toBe(4);
    // El texto, con su formato. Y no se puede quitar mientras contesta.
    const details = note()!.closest("details")!;
    expect(details.querySelector("strong")!.textContent).toBe("peras");
    expect(button("Que los vuelva a leer enteros").disabled).toBe(true);
    // Lo de arriba sigue ahí.
    expect(messages().textContent).toContain("Pregunta 1");
  });

  it("al volver a abrirla sigue, y se puede quitar para que lo lea entero", async () => {
    app.ipc.conversations.get("larga")!.summaries = [summary("larga-m1"), summary("larga-m3")];
    answers.conversation_summary_remove = () => ({ value: null });
    await app.open();
    await openConversation("Larga");
    await waitFor(() => expect(place()).toBe(4), SLOW);
    fireEvent.click(button("Que los vuelva a leer enteros"));
    // Vuelve a valer el de antes.
    await waitFor(() => expect(place()).toBe(2));
    expect(calls("conversation_summary_remove")).toEqual([{ messageId: "larga-m3" }]);
  });
});

describe("«Compactar»", () => {
  it("manda la conversación entera, dice cómo va y no deja preguntar mientras", async () => {
    let finish = (_: SummaryDto) => undefined as void;
    answers.conversation_compact = () =>
      new Promise((resolve) => {
        finish = resolve;
      });
    await app.open();
    await openConversation("Larga");
    fireEvent.click(await screen.findByRole("button", { name: "Compactar" }, SLOW));
    const progress = await screen.findByText("Resumiendo lo anterior para hacer sitio…");
    const [{ input }] = calls("conversation_compact") as [{ input: Record<string, unknown> }];
    expect(input).toMatchObject({ conversationId: "larga", profileId: app.status.profileId });
    expect((input.messages as { id: string }[]).map(({ id }) => id)).toEqual(
      [0, 1, 2, 3, 4, 5].map((n) => `larga-m${n}`),
    );
    heard.tell({
      type: "working",
      requestId: "x",
      index: 1,
      working: { stage: "summarizing", done: 1, total: 2 },
    });
    await waitFor(() => expect(progress.textContent).toContain("50 %"));
    await type("¿Y ahora?");
    expect(sendButton().disabled).toBe(true);
    expect(button("Compactando…").disabled).toBe(true);
    finish(summary("larga-m3"));
    await waitFor(() => expect(place()).toBe(4));
    expect(sendButton().disabled).toBe(false);
  });

  it("se puede parar, y eso no es un error; lo que falla se dice", async () => {
    let fail = (_: unknown) => undefined as void;
    answers.conversation_compact = () =>
      new Promise((_, reject) => {
        fail = reject;
      });
    answers.conversation_compact_stop = () => {
      fail({ code: "cancelled", message: "Detenido." });
      return { value: null };
    };
    await app.open();
    await openConversation("Larga");
    fireEvent.click(await screen.findByRole("button", { name: "Compactar" }, SLOW));
    await screen.findByText("Resumiendo lo anterior para hacer sitio…");
    fireEvent.click(button("Cancelar"));
    await waitFor(() => expect(button("Compactar").disabled).toBe(false));
    expect(screen.queryByText(/No se ha podido compactar/)).toBeNull();
    expect(note()).toBeNull();

    answers.conversation_compact = () => {
      throw { code: "compactFailed", message: "x" };
    };
    fireEvent.click(button("Compactar"));
    const alert = await screen.findByText(/No se ha podido compactar/);
    expect(alert.textContent).toContain("no ha escrito ningún resumen");
  });

  it("sin nada nuevo que resumir no se puede", async () => {
    app.ipc.conversations.get("larga")!.summaries = [summary("larga-m5")];
    await app.open();
    await openConversation("Larga");
    await waitFor(() => expect(place()).toBe(6), SLOW);
    expect(button("Compactar").disabled).toBe(true);
    const panel = screen.getByRole("region", { name: "Detalles técnicos" });
    expect(within(panel).getByText(/Tus mensajes se quedan como están/)).toBeTruthy();
  });
});
