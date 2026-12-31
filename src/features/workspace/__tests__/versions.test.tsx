/**
 * T8 · fase 1c — Una pregunta puede tener varias versiones: «Editar y
 * reenviar», «Contestar otra vez» y «Contestar con…». Ninguna se pierde y solo
 * viaja al modelo la rama que se ve.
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
import {
  ChatApp,
  GPT,
  MODEL,
  QWEN,
  SLOW,
  box,
  go,
  messages,
  openConversation,
  send,
  sendButton,
  type,
  wait,
} from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.seed("a", "Una", 3);
});
afterEach(() => app.close());

const articles = () => within(messages()).getAllByRole("article");
/** Lo que se lee, sin botones ni horas. */
const seen = () =>
  articles().map((item) => item.querySelector(".law-workspace__message-body")!.textContent);
const button = (at: number, name: string) =>
  within(articles()[at]!).queryByRole<HTMLButtonElement>("button", { name });
const press = (at: number, name: string) => fireEvent.click(button(at, name)!);
const arrows = (at: number) => articles()[at]!.querySelector(".law-versions")?.textContent ?? null;
/** Lo que se pidió a Rust en el último envío. */
function lastSent() {
  const input = app.sent().pop()!;
  const user = input.userMessage as { content: string; follows: { after: string | null } };
  return {
    profile: input.profileId,
    after: user.follows.after,
    text: user.content,
    history: (input.messages as { content: string }[]).map((message) => message.content),
  };
}
async function openUna(): Promise<void> {
  await app.open();
  await openConversation("Una");
  await screen.findByText("Respuesta 3", undefined, SLOW);
  await waitFor(() => expect(button(5, "Contestar otra vez")?.disabled).toBe(false), SLOW);
}
/** Espera a que termine la respuesta que se acaba de pedir. */
async function answered(turns: number): Promise<void> {
  await waitFor(
    () => expect(app.ipc.callCount("protected_turn_confirm")).toBe(turns),
    SLOW,
  );
  await screen.findByRole("button", { name: "Enviar" }, SLOW);
  await waitFor(() => expect(button(1, "Contestar otra vez")?.disabled).toBe(false), SLOW);
}
const SEEDED = ["Pregunta 1", "Respuesta 1", "Pregunta 2", "Respuesta 2", "Pregunta 3", "Respuesta 3"];
/** Lo que contesta el motor de las pruebas. */
const NEW_ANSWER = "Hola, mundo protegido.";

describe("«Contestar otra vez»", () => {
  it("la primera respuesta no se pierde: las flechas van de una a otra", async () => {
    await openUna();
    expect(arrows(5)).toBeNull();
    press(5, "Contestar otra vez");
    await answered(1);
    // Nace del mismo punto, y la respuesta anterior no viaja.
    expect(lastSent()).toMatchObject({
      after: "a-m3",
      text: "Pregunta 3",
      history: ["Pregunta 1", "Respuesta 1", "Pregunta 2", "Respuesta 2", "Pregunta 3"],
    });
    expect(seen()).toEqual([...SEEDED.slice(0, 5), NEW_ANSWER]);
    expect(arrows(5)).toBe("2 de 2");
    expect(arrows(3)).toBeNull();
    expect(button(5, "Versión siguiente")!.disabled).toBe(true);

    press(5, "Versión anterior");
    await waitFor(() => expect(seen()).toEqual(SEEDED), SLOW);
    expect(arrows(5)).toBe("1 de 2");
    expect(button(5, "Versión anterior")!.disabled).toBe(true);
    // Lo siguiente sigue a la que se ve.
    await app.ask("Otra");
    expect(lastSent()).toMatchObject({ after: "a-m5", history: [...SEEDED, "Otra"] });

    await app.restart();
    await openConversation("Una");
    await waitFor(() => expect(seen()).toEqual([...SEEDED, "Otra", NEW_ANSWER]), SLOW);
    press(5, "Versión siguiente");
    await waitFor(() => expect(seen()).toEqual([...SEEDED.slice(0, 5), NEW_ANSWER]), SLOW);
    // Y una tercera: siguen estando todas.
    press(5, "Contestar otra vez");
    await answered(3);
    expect(arrows(5)).toBe("3 de 3");
    press(5, "Versión anterior");
    await waitFor(() => expect(arrows(5)).toBe("2 de 3"), SLOW);
  });

  it("a mitad de la conversación, lo que venía después se queda en la otra versión", async () => {
    await openUna();
    press(1, "Contestar otra vez");
    await answered(1);
    expect(lastSent()).toMatchObject({ after: null, history: ["Pregunta 1"] });
    expect(seen()).toEqual(["Pregunta 1", NEW_ANSWER]);
    press(1, "Versión anterior");
    await waitFor(() => expect(seen()).toEqual(SEEDED), SLOW);
  });

  it("si el envío se rechaza no cambia nada, y se dice", async () => {
    await openUna();
    app.intercept = (command) => {
      if (command !== "protected_turn_begin") return undefined;
      throw { code: "questionTooLong", message: "9000 / 8192 tokens" };
    };
    type("a medias");
    press(5, "Contestar otra vez");
    expect((await screen.findByRole("alert", undefined, SLOW)).textContent).toMatch(/no cabe/);
    expect(screen.queryByText(/tokens/)).toBeNull();
    expect(seen()).toEqual(SEEDED);
    expect(arrows(5)).toBeNull();
    expect(box().value).toBe("a medias");
    // Y se puede seguir.
    app.intercept = () => undefined;
    press(5, "Contestar otra vez");
    await answered(1);
    expect(arrows(5)).toBe("2 de 2");
  });

  it("espera a que termine la respuesta en marcha", async () => {
    app.useBase({ manualWorker: true });
    app.seed("a", "Una", 3);
    await openUna();
    press(5, "Contestar otra vez");
    await screen.findByRole("button", { name: "Detener" }, SLOW);
    for (const name of ["Contestar otra vez", "Contestar con…"]) {
      expect(button(1, name)!.disabled).toBe(true);
    }
    expect(button(0, "Editar y reenviar")!.disabled).toBe(true);
    expect(button(5, "Contestar otra vez")).toBeNull();
    app.ipc.emitTerminalForActiveTurn("completed");
    await answered(1);
  });

  it("una respuesta detenida conserva «Reintentar», que sigue añadiéndose detrás", async () => {
    app.useBase({ engineError: true });
    app.seed("a", "Una", 1);
    await app.open();
    await openConversation("Una");
    await send("Falla");
    const retry = await screen.findByRole("button", { name: "Reintentar" }, SLOW);
    expect(button(3, "Contestar otra vez")).toBeNull();
    fireEvent.click(retry);
    await waitFor(() => expect(app.sent()).toHaveLength(2), SLOW);
    const failed = app.ipc.calls.filter(({ command }) => command === "protected_turn_begin")[0]!;
    const { id } = (failed.args.input as { assistantMessage: { id: string } }).assistantMessage;
    expect(lastSent()).toMatchObject({ after: id, text: "Falla" });
    await waitFor(() => expect(articles()).toHaveLength(6), SLOW);
  });

  it("cuando un envío normal se rechaza, el siguiente va detrás de lo último guardado", async () => {
    await openUna();
    app.intercept = (command) => {
      if (command !== "protected_turn_begin") return undefined;
      throw { code: "unreachable", message: "x" };
    };
    await send("No llega");
    await waitFor(() => expect(articles()).toHaveLength(8), SLOW);
    app.intercept = () => undefined;
    await app.ask("Sí llega");
    expect(lastSent()).toMatchObject({ after: "a-m5" });
  });
});

describe("«Editar y reenviar»", () => {
  it("lleva la pregunta al cuadro y guarda la original, sin perder lo que se escribía", async () => {
    await openUna();
    type("a medias");
    press(2, "Editar y reenviar");
    expect(box().value).toBe("Pregunta 2");
    expect(document.activeElement).toBe(box());
    expect(screen.getByText(/^Estás cambiando una pregunta/)).toBeTruthy();
    // Se ve cuál es y qué va a quedar en la otra versión.
    expect(articles().map((item) => item.className.includes("--aside"))).toEqual(
      [false, false, false, true, true, true],
    );
    type("Pregunta 2 bis");
    fireEvent.click(sendButton());
    await answered(1);
    expect(lastSent()).toMatchObject({
      after: "a-m1",
      history: ["Pregunta 1", "Respuesta 1", "Pregunta 2 bis"],
    });
    expect(seen()).toEqual(["Pregunta 1", "Respuesta 1", "Pregunta 2 bis", NEW_ANSWER]);
    expect(arrows(3)).toBe("2 de 2");
    expect(box().value).toBe("a medias");
    expect(screen.queryByText(/^Estás cambiando/)).toBeNull();
    press(3, "Versión anterior");
    await waitFor(() => expect(seen()).toEqual(SEEDED), SLOW);
    // Al cambiarla otra vez se parte de la original, no de lo ya enviado.
    press(2, "Editar y reenviar");
    expect(box().value).toBe("Pregunta 2");
  });

  it("«Cancelar» lo deja todo como estaba", async () => {
    await openUna();
    type("a medias");
    press(4, "Editar y reenviar");
    type("otra cosa");
    const notice = screen.getByText(/^Estás cambiando una pregunta/).parentElement!;
    fireEvent.click(within(notice).getByRole("button", { name: "Cancelar" }));
    expect(box().value).toBe("a medias");
    expect(seen()).toEqual(SEEDED);
    expect(app.sent()).toEqual([]);
    // Al volver a pulsarlo empieza de nuevo por la original.
    press(4, "Editar y reenviar");
    expect(box().value).toBe("Pregunta 3");
  });

  it("conserva los adjuntos, y se pueden quitar", async () => {
    const attached =
      "Mira esto\n\nArchivo adjunto: a.rs\n```rust\nfn a() {}\n```\n\nArchivo adjunto: b.txt\n```text\nhola\n```";
    app.seed("a", "Una", 3);
    app.ipc.conversations.get("a")!.messages[4]!.content = attached;
    await openUna();
    press(4, "Editar y reenviar");
    expect(box().value).toBe("Mira esto");
    const list = screen.getByRole("list", { name: "Adjuntos" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(2);
    fireEvent.click(within(list).getByRole("button", { name: /b\.txt/ }));
    type("Mira esto otro");
    fireEvent.click(sendButton());
    await answered(1);
    expect(lastSent().text).toBe("Mira esto otro\n\nArchivo adjunto: a.rs\n```rust\nfn a() {}\n```");
  });

  it("si se rechaza, sigue editando con lo escrito y el motivo", async () => {
    await openUna();
    app.intercept = (command) => {
      if (command !== "protected_turn_begin") return undefined;
      throw { code: "questionTooLong", message: "9000 / 8192 tokens" };
    };
    press(2, "Editar y reenviar");
    type("Pregunta larguísima");
    fireEvent.click(sendButton());
    expect((await screen.findByRole("alert", undefined, SLOW)).textContent).toMatch(/no cabe/);
    expect(box().value).toBe("Pregunta larguísima");
    expect(screen.getByText(/^Estás cambiando una pregunta/)).toBeTruthy();
    expect(seen()).toEqual(SEEDED);
  });

  it("sigue ahí al salir del chat, y en otra conversación no estorba", async () => {
    app.seed("b", "Otra", 1);
    await openUna();
    press(2, "Editar y reenviar");
    type("a medio cambiar");
    await go("Ajustes");
    await go("Chat");
    await waitFor(() => expect(box().value).toBe("a medio cambiar"), SLOW);
    await openConversation("Otra");
    expect(box().value).toBe("");
    expect(screen.queryByText(/^Estás cambiando/)).toBeNull();
    await openConversation("Una");
    expect(box().value).toBe("a medio cambiar");
  });

  it("al ver otra versión, donde esa pregunta no está, deja de editarla", async () => {
    await openUna();
    press(1, "Contestar otra vez");
    await answered(1);
    press(0, "Editar y reenviar");
    press(1, "Versión anterior");
    await waitFor(() => expect(seen()).toEqual(SEEDED), SLOW);
    expect(box().value).toBe("");
    expect(screen.queryByText(/^Estás cambiando/)).toBeNull();
  });
});

describe("«Contestar con…»", () => {
  const choose = async (at: number, model: string) => {
    press(at, "Contestar con…");
    const item = await within(articles()[at]!).findByRole(
      "button",
      { name: new RegExp(`^${model}`) },
      SLOW,
    );
    fireEvent.click(item);
  };

  it("carga el otro modelo y contesta él, una sola vez", async () => {
    await openUna();
    await choose(5, MODEL[GPT]!);
    await screen.findByText(/cuando esté listo/i, undefined, SLOW);
    // Mientras carga, la conversación no cambia.
    expect(seen()).toEqual(SEEDED);
    await answered(1);
    expect(app.orders).toEqual(["stop", `start ${GPT}`]);
    expect(lastSent()).toMatchObject({ profile: GPT, after: "a-m3", text: "Pregunta 3" });
    expect(app.sent()).toHaveLength(1);
    expect(arrows(5)).toBe("2 de 2");
    expect(screen.queryByText(/cuando esté listo/i)).toBeNull();
    press(5, "Versión anterior");
    await waitFor(() => expect(seen()).toEqual(SEEDED), SLOW);
  });

  it("si el otro no arranca, no se crea nada y se dice", async () => {
    app.intercept = (command) => {
      if (command !== "llama_service_start") return undefined;
      throw { code: "launch", message: "no cabe en la memoria" };
    };
    await openUna();
    await choose(5, MODEL[GPT]!);
    await screen.findByText(/no cabe en la memoria/, undefined, SLOW);
    // En el acto: si se vuelve a cargar algo, aquella petición ya no cuenta.
    await wait(100);
    expect(screen.queryByText(/cuando esté listo/i)).toBeNull();
    expect(seen()).toEqual(SEEDED);
    expect(arrows(5)).toBeNull();
    // Al volver a cargar otro modelo, aquella petición ya no sale.
    app.intercept = () => undefined;
    fireEvent.click(await screen.findByRole("button", { name: `Volver a ${MODEL[QWEN]}` }, SLOW));
    await waitFor(() => expect(button(5, "Contestar otra vez")?.disabled).toBe(false), SLOW);
    await wait(50);
    expect(app.sent()).toEqual([]);
  });

  it("se puede cancelar mientras carga", async () => {
    let ready = false;
    app.intercept = (command) =>
      command === "supervisor_status" && app.status.state === "starting" && !ready
        ? app.status
        : undefined;
    await openUna();
    await choose(5, MODEL[GPT]!);
    const notice = (await screen.findByText(/cuando esté listo/i, undefined, SLOW)).parentElement!;
    // Primero, esa pregunta: mientras espera no se envía otra cosa.
    type("Otra");
    expect(sendButton().disabled).toBe(true);
    fireEvent.click(within(notice).getByRole("button", { name: "Cancelar" }));
    ready = true;
    await waitFor(() => expect(button(5, "Contestar otra vez")?.disabled).toBe(false), SLOW);
    await wait(50);
    expect(app.sent()).toEqual([]);
  });

  it("también sin ningún modelo cargado", async () => {
    app.status = { ...app.loaded(QWEN), state: "stopped", active: false, profileId: null };
    await app.open();
    await openConversation("Una");
    await screen.findByText("Respuesta 3", undefined, SLOW);
    expect(button(5, "Contestar otra vez")!.disabled).toBe(true);
    await choose(5, MODEL[GPT]!);
    await answered(1);
    expect(app.orders).toEqual([`start ${GPT}`]);
    expect(arrows(5)).toBe("2 de 2");
  });
});

describe("lo que se guarda con cada respuesta", () => {
  it("al reabrir se ve desde dónde leyó y cuánto pensó", async () => {
    const saved = app.ipc.conversations.get("a")!.messages;
    saved[5] = { ...saved[5]!, unreadMessages: 4, thinking: "off" };
    await openUna();
    const line = screen.getByText(/^El modelo ya no lee los 4 mensajes/).closest("p")!;
    expect(line.nextElementSibling).toBe(articles()[4]);
    expect(within(articles()[5]!).getByText("sin pensar")).toBeTruthy();
    expect(within(articles()[3]!).queryByText("sin pensar")).toBeNull();
  });

  it("las versiones que no se ven cuentan para el máximo de la conversación", async () => {
    const { messages: rows } = app.ipc.conversations.get("a")!;
    // Mil mensajes: 6 a la vista y el resto en otra versión de la primera.
    const other = Array.from({ length: 994 }, (_, index) => ({
      ...rows[index % 2]!,
      id: `otra-${index}`,
      seq: 7 + index,
    }));
    app.ipc.conversations.set("a", {
      ...app.ipc.conversations.get("a")!,
      messages: [...rows, ...other],
      parents: new Map([["otra-0", null]]),
      visible: "a-m5",
    });
    await app.open();
    await openConversation("Una");
    await screen.findByText(/ha llegado a su máximo/, undefined, SLOW);
    expect(seen()).toEqual(SEEDED);
    expect(button(5, "Contestar otra vez")!.disabled).toBe(true);
    expect(button(4, "Editar y reenviar")!.disabled).toBe(true);
    // Verlas sí se puede.
    expect(button(1, "Versión siguiente")!.disabled).toBe(false);
  });

  it("igual en Avanzado", async () => {
    setPreferences("es", "advanced");
    await openUna();
    press(5, "Contestar otra vez");
    await answered(1);
    expect(arrows(5)).toBe("2 de 2");
  });
});
