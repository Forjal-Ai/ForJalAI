/**
 * T8 · fase 1a — «Piensa: nada · normal · a fondo»: solo lo que cambia algo en
 * el modelo cargado, viaja con cada pregunta y no reinicia nada.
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

import { THINKING_STORAGE_KEY } from "../../../lib/thinking";
import { ChatApp, GPT, QWEN, SLOW, go, openConversation, send, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
});
afterEach(() => app.close());

const control = () => screen.queryByRole("button", { name: /^Piensa: / });
const shows = (name: string) =>
  waitFor(() => expect(control()?.textContent).toBe(`Piensa: ${name}`), SLOW);
/** Abre el control y devuelve sus opciones. */
function options(): HTMLElement[] {
  fireEvent.click(control()!);
  return within(screen.getByRole("radiogroup", { name: "Cuánto piensa antes de contestar" }))
    .getAllByRole("radio");
}
const names = (items: HTMLElement[]) =>
  items.map((item) => item.querySelector(".law-picker__name")!.textContent);
function choose(name: string): void {
  fireEvent.click(options().find((item) => names([item])[0] === name)!);
}
const levels = () => app.sent().map((input) => input.thinking);

describe("qué se ofrece", () => {
  it("con Qwen, apagarlo; «a fondo» no, porque es lo que ya hace", async () => {
    await app.open();
    await shows("normal");
    expect(names(options())).toEqual(["nada", "normal"]);
  });

  it("con gpt-oss, a fondo; «nada» no, porque seguiría pensando", async () => {
    app.status = app.loaded(GPT);
    await app.open();
    await shows("normal");
    expect(names(options())).toEqual(["normal", "a fondo"]);
  });

  it("si no hay nada que elegir, el control no sale", async () => {
    app.thinking = {};
    await app.open();
    await screen.findByText("Modelo disponible", undefined, SLOW);
    await wait(30);
    expect(control()).toBeNull();
    await app.ask("Hola");
    expect(levels()).toEqual([undefined]);
  });
});

describe("elegirlo", () => {
  it("viaja con cada pregunta desde la siguiente, sin reiniciar el motor", async () => {
    await app.open();
    await shows("normal");
    await app.ask("Una");
    choose("nada");
    await shows("nada");
    expect(screen.queryByRole("radiogroup")).toBeNull();
    await app.ask("Dos");
    choose("normal");
    await app.ask("Tres");
    // Lo normal no manda nada: la petición es la de siempre.
    expect(levels()).toEqual([undefined, "off", undefined]);
    expect("thinking" in app.sent()[0]!).toBe(false);
    expect(app.orders).toEqual([]);
  });

  it("«Reintentar» usa lo elegido ahora", async () => {
    app.useBase({ engineError: true });
    await app.open();
    await shows("normal");
    await send("Falla");
    const again = await screen.findByRole("button", { name: "Reintentar" }, SLOW);
    choose("nada");
    fireEvent.click(again);
    await waitFor(() => expect(levels()).toEqual([undefined, "off"]), SLOW);
  });

  it("se recuerda por modelo, también al reabrir la app", async () => {
    await app.open();
    await shows("normal");
    choose("nada");
    await app.restart();
    await shows("nada");
    // El otro modelo tiene lo suyo.
    app.status = app.loaded(GPT);
    await app.restart();
    await shows("normal");
    choose("a fondo");
    app.status = app.loaded(QWEN);
    await app.restart();
    await shows("nada");
  });

  it("lo recordado que ese modelo ya no admite no se envía", async () => {
    localStorage.setItem(THINKING_STORAGE_KEY, JSON.stringify({ [QWEN]: { level: "deep" } }));
    await app.open();
    await shows("normal");
    await app.ask("Hola");
    expect(levels()).toEqual([undefined]);
  });

  it("un recuerdo dañado cuenta como no tenerlo", async () => {
    for (const raw of ["no es json", "[]", "null", `{"${QWEN}":"off"}`, `{"${QWEN}":{"level":7}}`]) {
      localStorage.setItem(THINKING_STORAGE_KEY, raw);
      await app.restart();
      await shows("normal");
    }
  });

  it("con mensajes ya escritos avisa de que se vuelven a leer", async () => {
    const warning = /vuelve a leer la conversación/;
    app.seed("vieja", "Vieja", 2);
    await app.open();
    await shows("normal");
    options();
    expect(screen.queryByText(warning)).toBeNull();
    fireEvent.keyDown(document, { key: "Escape" });
    await openConversation("Vieja");
    options();
    expect(screen.getByText(warning)).toBeTruthy();
  });
});

describe("si el modelo piensa aunque se le pide que no", () => {
  it("lo dice y deja de ofrecerlo con ese modelo, para siempre", async () => {
    app.useBase({ thinksAnyway: true });
    await app.open();
    await shows("normal");
    choose("nada");
    await app.ask("Hola");
    expect(await screen.findByText(/ha pensado aunque se le pidió que no/, undefined, SLOW)).toBeTruthy();
    await waitFor(() => expect(control()).toBeNull(), SLOW);
    await app.ask("Otra");
    expect(levels()).toEqual(["off", undefined]);
    expect(screen.queryByText(/ha pensado aunque/)).toBeNull();
    await app.restart();
    await screen.findByText("Modelo disponible", undefined, SLOW);
    await wait(50);
    expect(control()).toBeNull();
  });

  it("si hace caso, no se dice nada y la opción sigue", async () => {
    await app.open();
    await shows("normal");
    choose("nada");
    await app.ask("Hola");
    await wait(30);
    expect(screen.queryByText(/ha pensado aunque/)).toBeNull();
    expect(control()).not.toBeNull();
  });

  it("pensar con lo normal no es un fallo", async () => {
    await app.open();
    await shows("normal");
    await app.ask("Hola");
    await wait(30);
    expect(screen.queryByText(/ha pensado aunque/)).toBeNull();
    await go("Ajustes");
    await go("Chat");
    await shows("normal");
  });
});
