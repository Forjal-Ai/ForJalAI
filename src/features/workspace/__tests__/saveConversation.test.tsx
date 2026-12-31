/**
 * T8 · fase 1b — «Guardar conversación…»: la interfaz pide a Rust el archivo,
 * con los textos en su idioma, y dice dónde ha quedado.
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
import { ChatApp, SLOW, openConversation, type, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.seed("a", "Una", 1);
});
afterEach(() => app.close());

const PATH = "C:\\Docs\\Una.md";
/** Lo que contesta Rust; `null` = se cerró el diálogo sin elegir. */
function rustAnswers(answer: () => unknown): void {
  app.intercept = (command) =>
    command === "protected_conversation_export" ? { value: answer() } : undefined;
}
const requests = () =>
  invokeMock.mock.calls
    .filter(([command]) => command === "protected_conversation_export")
    .map(([, args]) => (args as { request: Record<string, unknown> }).request);
async function save(title: string, language: "es" | "en" = "es"): Promise<void> {
  const [more, item] =
    language === "es"
      ? [`Más acciones para ${title}`, `Guardar la conversación ${title}`]
      : [`More actions for ${title}`, `Save the conversation ${title}`];
  fireEvent.click(await screen.findByRole("button", { name: more }, SLOW));
  fireEvent.click(await screen.findByRole("button", { name: item }));
}

describe("guardar una conversación", () => {
  it("está en su menú, no exige abrirla y dice dónde ha quedado", async () => {
    app.seed("b", "Otra", 1);
    rustAnswers(() => PATH);
    await app.open();
    await openConversation("Otra");
    await save("Una");
    const done = await screen.findByText(`Conversación guardada en ${PATH}`, undefined, SLOW);
    expect(done.getAttribute("role")).toBe("status");
    expect(requests()).toHaveLength(1);
    expect(requests()[0]).toMatchObject({
      conversationId: "a",
      dialogTitle: "Guardar conversación",
      untitled: "Conversación",
    });
    expect(Object.values(requests()[0]!.texts as object).every((text) => text !== "")).toBe(true);
    // Deja de decirlo al hacer otra cosa.
    await openConversation("Una");
    expect(screen.queryByText(/^Conversación guardada en/)).toBeNull();
  });

  it("cancelar el diálogo no dice nada", async () => {
    rustAnswers(() => null);
    await app.open();
    await save("Una");
    await wait(50);
    expect(screen.queryByText(/^Conversación guardada/)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("un fallo se dice con su motivo, y se puede repetir", async () => {
    let failing = true;
    app.intercept = (command) => {
      if (command !== "protected_conversation_export") return undefined;
      if (failing) throw { code: "conversation.export.write", params: { error: "disco lleno" } };
      return { value: PATH };
    };
    await app.open();
    await save("Una");
    const alert = await screen.findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toBe("No se ha podido guardar el archivo: disco lleno");
    failing = false;
    await save("Una");
    await screen.findByText(`Conversación guardada en ${PATH}`, undefined, SLOW);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("con el diálogo abierto no se abre otro", async () => {
    let choose: (path: string) => void = () => {};
    app.intercept = (command) =>
      command === "protected_conversation_export"
        ? new Promise((resolve) => (choose = (path) => resolve({ value: path })))
        : undefined;
    await app.open();
    await save("Una");
    await waitFor(() => expect(requests()).toHaveLength(1));
    fireEvent.click(screen.getByRole("button", { name: "Más acciones para Una" }));
    const item = screen.getByRole<HTMLButtonElement>("button", {
      name: "Guardar la conversación Una",
    });
    expect(item.disabled).toBe(true);
    // Mientras tanto se sigue escribiendo.
    type("sigo");
    choose(PATH);
    await screen.findByText(`Conversación guardada en ${PATH}`, undefined, SLOW);
    expect(requests()).toHaveLength(1);
  });

  it("en inglés, los textos del archivo van en inglés", async () => {
    setPreferences("en", "simple");
    rustAnswers(() => PATH);
    await app.open("en");
    await save("Una", "en");
    await screen.findByText(`Conversation saved in ${PATH}`, undefined, SLOW);
    const texts = requests()[0]!.texts as Record<string, string>;
    expect(texts.you).toBe("You");
    expect(within(document.body).queryByText(/guardada/)).toBeNull();
  });

  it("una respuesta de Rust que no es una ruta se rechaza", async () => {
    rustAnswers(() => ({ path: PATH }));
    await app.open();
    await save("Una");
    expect(await screen.findByRole("alert", undefined, SLOW)).toBeTruthy();
  });
});
