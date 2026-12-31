/**
 * T8 · fase 1a — Conversaciones largas: lo que el modelo ha dejado de leer se
 * dice donde ocurre, y siempre es lo que Rust ha enviado de verdad.
 */
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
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

import type { ContextReportDto } from "../../../lib/inference";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { SLOW, ChatApp, box, messages, openConversation, send, sendButton, type, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
/** Cuántos de los mensajes que se le mandan se queda Rust sin enviar. */
let omit: number;
let exact: boolean;

/** Lo que contesta Rust: quita los primeros y dice desde cuál ha enviado. */
const cut = (sent: { id?: string }[]): ContextReportDto => ({
  omitted: omit,
  firstReadId: omit > 0 ? (sent[omit]!.id ?? null) : null,
  inputTokens: 4_000,
  contextTokens: 8_192,
  exact,
});

beforeEach(() => {
  omit = 0;
  exact = true;
  app = new ChatApp(invokeMock, channels, { context: cut });
  app.seed("larga", "Larga", 40);
});
afterEach(() => app.close());

const line = () => screen.queryByText(/El modelo ya no lee/);
/** Lo que se lee en pantalla de cada mensaje y de la línea, en orden. */
const shown = () =>
  Array.from(messages().querySelectorAll(".law-workspace__message, .law-chat__cut")).map((item) =>
    item.classList.contains("law-chat__cut") ? "── corte ──" : (item.textContent ?? ""),
  );

describe("una conversación que ya no cabe", () => {
  it("con más de 32 respuestas sigue, y cada mensaje viaja con su identificador", async () => {
    await app.open();
    await openConversation("Larga");
    await app.ask("Otra más");
    const sent = app.sent()[0]!.messages as { id: string; role: string; content: string }[];
    expect(sent).toHaveLength(81);
    expect(sent[0]).toEqual({ id: "larga-m0", role: "user", content: "Pregunta 1" });
    expect(sent[79]).toEqual({ id: "larga-m79", role: "assistant", content: "Respuesta 40" });
    expect(sent[80]!.content).toBe("Otra más");
    expect(line()).toBeNull();
  });

  it("dice, encima del primero que lee, cuántos ha dejado de leer; la conversación sigue entera", async () => {
    omit = 24;
    await app.open();
    await openConversation("Larga");
    expect(line()).toBeNull();
    await app.ask("Otra más");
    expect(line()!.textContent).toBe(
      "El modelo ya no lee los 24 mensajes de arriba. Siguen guardados.",
    );
    const all = shown();
    expect(all).toHaveLength(83);
    expect(all.indexOf("── corte ──")).toBe(24);
    expect(all[25]).toContain("Pregunta 13");
    expect(app.ipc.conversations.get("larga")!.messages).toHaveLength(82);
  });

  it("la línea se mueve con la última pregunta, y se va si vuelve a caber", async () => {
    omit = 24;
    await app.open();
    await openConversation("Larga");
    await app.ask("Una");
    omit = 40;
    await app.ask("Dos");
    expect(shown().indexOf("── corte ──")).toBe(40);
    expect(line()!.textContent).toContain("los 40 mensajes de arriba");
    omit = 0; // Se ha cambiado a un modelo con más contexto.
    await app.ask("Tres");
    expect(line()).toBeNull();
  });

  it("cuenta también las que no viajaban por no haber terminado", async () => {
    app.seed("con-fallos", "Con fallos", 6);
    const rows = app.ipc.conversations.get("con-fallos")!.messages;
    rows[1]!.status = "cancelled"; // La primera respuesta se detuvo a mitad.
    omit = 4;
    await app.open();
    await openConversation("Con fallos");
    await app.ask("Otra más");
    // De los que viajan (sin el primer par) se quitan 4: en pantalla, 6 arriba.
    expect(shown().indexOf("── corte ──")).toBe(6);
    expect(line()!.textContent).toContain("los 6 mensajes de arriba");
  });

  it("si el motor no cuenta lo que ocupa, dice que es aproximado", async () => {
    omit = 24;
    exact = false;
    await app.open();
    await openConversation("Larga");
    await app.ask("Otra más");
    expect(line()!.textContent).toContain("El corte es aproximado");
  });

  it("no se avisa de que se llena: ahora puede seguir", async () => {
    app.seed("llena", "Llena", 3, {
      usage: { promptTokens: 7_000, completionTokens: 500, totalTokens: 7_500 },
    });
    await app.open();
    await openConversation("Llena");
    await waitFor(() => expect(box().disabled).toBe(false), SLOW);
    await wait(30);
    expect(screen.queryByText(/se está llenando|casi llena|recordar a la vez/)).toBeNull();
  });
});

describe("una pregunta que no cabe ella sola", () => {
  const tooLong = (command: string) => {
    if (command !== "protected_turn_begin") return undefined;
    throw { code: "questionTooLong", message: "8100 / 8192 tokens" };
  };

  it("no se corta ni se envía: dice qué se puede hacer, y repetirla no se ofrece", async () => {
    app.intercept = tooLong;
    await app.open();
    await send("Un texto enorme");
    const alert = await screen.findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain("Esta pregunta no cabe");
    expect(alert.textContent).toMatch(/archivo|trozos|Motores/);
    expect(alert.textContent).not.toMatch(/token/);
    expect(within(messages()).getByText("Un texto enorme")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Reintentar" })).toBeNull();
  });

  it("en Avanzado, con las cifras", async () => {
    setPreferences("es", "advanced");
    app.intercept = tooLong;
    await app.open();
    await send("Un texto enorme");
    expect((await screen.findByRole("alert", undefined, SLOW)).textContent).toContain(
      "8100 / 8192 tokens",
    );
  });
});

describe("una respuesta que se queda sin sitio", () => {
  it("dice que se corta ahí", async () => {
    app.seed("a", "Cortada", 1, { finishReason: "length" });
    app.seed("b", "Entera", 1);
    await app.open();
    await openConversation("Cortada");
    const notice = /^La respuesta se corta aquí/;
    expect(await screen.findByText(notice, undefined, SLOW)).toBeTruthy();
    await openConversation("Entera");
    expect(screen.queryByText(notice)).toBeNull();
  });

  it("si es lo más largo que se puede guardar, lo dice de otra manera", async () => {
    app.seed("a", "Larguísima", 1, { finishReason: "tooLong" });
    await app.open();
    await openConversation("Larguísima");
    expect(
      await screen.findByText(/es lo más largo que ForJalAI puede guardar/, undefined, SLOW),
    ).toBeTruthy();
    expect(screen.queryByText(/al modelo no le quedaba sitio/)).toBeNull();
  });
});

describe("a los 1.000 mensajes", () => {
  // Pintarlos cuesta: con un procesador de 6 núcleos y todas las pruebas a la vez, los 5 s de
  // fábrica se quedan cortos.
  const LONG = 15_000;

  it("lo dice, no deja enviar y no se pierde lo escrito", async () => {
    app.seed("llena", "Llena", 500);
    await app.open();
    await openConversation("Llena");
    const notice = await screen.findByText(/ha llegado a su máximo: 1000 mensajes/, undefined, SLOW);
    type("Una más");
    await wait(30);
    expect(sendButton().disabled).toBe(true);
    fireEvent.keyDown(box(), { key: "Enter" });
    await wait(30);
    expect(app.sent()).toHaveLength(0);
    expect(box().value).toBe("Una más");
    fireEvent.click(
      within(notice.closest(".law-chat__notice") as HTMLElement).getByRole("button", {
        name: "Nueva conversación",
      }),
    );
    expect(screen.queryByText(/ha llegado a su máximo/)).toBeNull();
  }, LONG);

  it("con 998 todavía cabe una pregunta y su respuesta", async () => {
    app.seed("casi", "Casi", 499);
    await app.open();
    await openConversation("Casi");
    await app.ask("La última");
    expect(await screen.findByText(/ha llegado a su máximo/, undefined, SLOW)).toBeTruthy();
  }, LONG);
});
