/**
 * T8 · fase 1b — «Instrucciones de esta conversación»: se ven y se cambian
 * junto al título, igual en Sencillo y en Avanzado, y viajan desde la
 * siguiente pregunta.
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

import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { ChatApp, SLOW, go, openConversation, send, sendButton, type, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
});
afterEach(() => app.close());

const header = () => document.querySelector<HTMLElement>(".law-chat__header")!;
const toggle = (name: string) => within(header()).findByRole("button", { name }, SLOW);
const panel = () => screen.queryByRole("dialog", { name: "Instrucciones de esta conversación" });
const field = () =>
  within(panel()!).getByRole<HTMLTextAreaElement>("textbox", {
    name: "Instrucciones de esta conversación",
  });
const press = (name: string) => fireEvent.click(within(panel()!).getByRole("button", { name }));
const write = (value: string) => fireEvent.change(field(), { target: { value } });
/** Las que viajaron con cada pregunta. */
const sentInstructions = () =>
  app.sent().map(
    (input) =>
      (input.messages as { role: string; content: string }[]).find((m) => m.role === "system")
        ?.content,
  );
const saved = (id: string) => app.ipc.conversation(id).systemPrompt;

describe("en una conversación guardada", () => {
  it("se ponen, valen desde la siguiente pregunta, se ven de un vistazo y siguen al reabrir", async () => {
    app.seed("a", "Una", 1);
    await app.open();
    await openConversation("Una");
    await app.ask("Antes");

    fireEvent.click(await toggle("Instrucciones"));
    expect(field().value).toBe("");
    expect(document.activeElement).toBe(field());
    write("Contesta en inglés.");
    press("Guardar");
    await toggle("Con instrucciones");
    expect(panel()).toBeNull();
    expect(saved("a")).toBe("Contesta en inglés.");

    await app.ask("Después");
    expect(sentInstructions()).toEqual([undefined, "Contesta en inglés."]);

    await app.restart();
    await openConversation("Una");
    fireEvent.click(await toggle("Con instrucciones"));
    expect(field().value).toBe("Contesta en inglés.");
  });

  it("«Quitar» las quita, y vacías es lo mismo que quitarlas", async () => {
    app.seed("a", "Una", 1);
    app.ipc.conversation("a").systemPrompt = "Sé breve.";
    await app.open();
    await openConversation("Una");
    fireEvent.click(await toggle("Con instrucciones"));
    press("Quitar");
    fireEvent.click(await toggle("Instrucciones"));
    expect(saved("a")).toBeNull();
    // Sin nada que quitar, el botón no sale.
    expect(within(panel()!).queryByRole("button", { name: "Quitar" })).toBeNull();

    write("Otra cosa");
    press("Guardar");
    fireEvent.click(await toggle("Con instrucciones"));
    write("   ");
    press("Guardar");
    await toggle("Instrucciones");
    expect(saved("a")).toBeNull();
    await app.ask("Hola");
    expect(sentInstructions()).toEqual([undefined]);
  });

  it("cambiarlas avisa de que el modelo lo vuelve a leer todo; en una vacía, no", async () => {
    const warning = /vuelve a leer la conversación/;
    app.seed("a", "Una", 1);
    await app.open();
    fireEvent.click(await toggle("Instrucciones"));
    expect(within(panel()!).queryByText(warning)).toBeNull();
    await openConversation("Una");
    // Es otra conversación: su panel empieza cerrado.
    expect(panel()).toBeNull();
    fireEvent.click(await toggle("Instrucciones"));
    expect(within(panel()!).getByText(warning)).toBeTruthy();
  });

  it("si no se pueden guardar lo dice, y lo escrito sigue ahí", async () => {
    app.seed("a", "Una", 1);
    app.intercept = (command) => {
      if (command !== "protected_conversation_instructions") return undefined;
      throw { code: "storageUnavailable", message: "no" };
    };
    await app.open();
    await openConversation("Una");
    fireEvent.click(await toggle("Instrucciones"));
    write("Contesta en inglés.");
    press("Guardar");
    expect((await within(panel()!).findByRole("alert")).textContent).toMatch(
      /^No se han podido guardar/,
    );
    expect(field().value).toBe("Contesta en inglés.");
    await toggle("Instrucciones");
    app.intercept = () => undefined;
    press("Guardar");
    await toggle("Con instrucciones");
  });

  it("con una respuesta en marcha se pueden escribir, y se guardan al terminar", async () => {
    app.useBase({ manualWorker: true });
    app.seed("a", "Una", 1);
    await app.open();
    await openConversation("Una");
    await send("Hola");
    await screen.findByRole("button", { name: "Detener" }, SLOW);
    fireEvent.click(await toggle("Instrucciones"));
    write("Sé breve.");
    const button = within(panel()!).getByRole<HTMLButtonElement>("button", { name: "Guardar" });
    expect(button.disabled).toBe(true);
    app.ipc.emitTerminalForActiveTurn("completed");
    await waitFor(() => expect(button.disabled).toBe(false), SLOW);
    press("Guardar");
    await toggle("Con instrucciones");
    expect(saved("a")).toBe("Sé breve.");
  });
});

describe("en una conversación nueva", () => {
  it("se escriben antes de la primera pregunta y nacen con ella", async () => {
    await app.open();
    fireEvent.click(await toggle("Instrucciones"));
    write("Contesta en inglés.");
    press("Guardar");
    await toggle("Con instrucciones");
    // Aún no se ha creado nada.
    expect(app.ipc.callCount("protected_conversation_create")).toBe(0);
    await go("Ajustes");
    await go("Chat");
    await toggle("Con instrucciones");

    await app.ask("Hola");
    expect(sentInstructions()).toEqual(["Contesta en inglés."]);
    const id = String(app.sent()[0]!.conversationId);
    expect(saved(id)).toBe("Contesta en inglés.");
    await toggle("Con instrucciones");

    // La siguiente conversación nueva empieza sin ellas.
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    await toggle("Instrucciones");
    await app.ask("Otra");
    expect(sentInstructions()[1]).toBeUndefined();
  });
});

describe("el panel", () => {
  it("igual en Avanzado", async () => {
    setPreferences("es", "advanced");
    app.seed("a", "Una", 1);
    await app.open();
    await openConversation("Una");
    fireEvent.click(await toggle("Instrucciones"));
    write("Sé breve.");
    press("Guardar");
    await toggle("Con instrucciones");
    expect(saved("a")).toBe("Sé breve.");
  });

  it("dice cuánto queda y no deja pasar del máximo, sin recortar lo escrito", async () => {
    app.seed("a", "Una", 1);
    await app.open();
    await openConversation("Una");
    fireEvent.click(await toggle("Instrucciones"));
    write("ñ".repeat(4_000));
    expect(within(panel()!).getByText("4000 de 4000 caracteres")).toBeTruthy();
    const button = within(panel()!).getByRole<HTMLButtonElement>("button", { name: "Guardar" });
    expect(button.disabled).toBe(false);
    write("ñ".repeat(4_001));
    expect(button.disabled).toBe(true);
    expect(field().value).toHaveLength(4_001);
    // Un emoji es un carácter, igual que lo cuenta Rust.
    write("😀".repeat(4_000));
    expect(button.disabled).toBe(false);
  });

  it("cerrarlo sin guardar no pierde lo escrito, tampoco al enviar o al salir del chat", async () => {
    app.seed("a", "Una", 1);
    await app.open();
    await openConversation("Una");
    fireEvent.click(await toggle("Instrucciones"));
    write("A medias");
    fireEvent.keyDown(document, { key: "Escape" });
    expect(panel()).toBeNull();
    expect(document.activeElement).toBe(await toggle("Instrucciones"));
    await app.ask("Hola");
    expect(sentInstructions()).toEqual([undefined]);
    await go("Ajustes");
    await go("Chat");
    fireEvent.click(await toggle("Instrucciones"));
    expect(field().value).toBe("A medias");
    // «Cancelar» sí lo descarta.
    press("Cancelar");
    expect(panel()).toBeNull();
    fireEvent.click(await toggle("Instrucciones"));
    expect(field().value).toBe("");
    expect(app.ipc.callCount("protected_conversation_instructions")).toBe(0);
  });

  it("pulsar fuera lo cierra, y Enter dentro es otra línea", async () => {
    await app.open();
    fireEvent.click(await toggle("Instrucciones"));
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(panel()).not.toBeNull();
    fireEvent.mouseDown(document.body);
    await waitFor(() => expect(panel()).toBeNull());
  });

  it("sin poder guardar conversaciones, no se ofrece", async () => {
    app.useBase({
      statusOverrides: {
        storageAvailable: false,
        storageError: { code: "corrupted", message: "x" },
      },
    });
    await app.open();
    await screen.findByText(/No se puede acceder a las conversaciones/, undefined, SLOW);
    await wait(30);
    expect(within(header()).queryByRole("button", { name: "Instrucciones" })).toBeNull();
    type("algo");
    expect(sendButton().disabled).toBe(true);
  });
});
