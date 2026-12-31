/**
 * Decisión 199 — Un modelo de Strata que se va a leer del disco, o que deja el equipo sin memoria, se
 * pregunta antes de arrancarlo: por qué irá despacio, y arrancarlo igual, hacer sitio o elegir otro.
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

import roomGolden from "../../../lib/__tests__/fixtures/room.golden.json";
import checkGolden from "../../../lib/__tests__/fixtures/strata_profile_check.golden.json";
import { ui } from "../../../i18n/__tests__/englishKit";
import { LAST_LAUNCH_STORAGE_KEY } from "../../../lib/lastLaunch";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { ChatApp, MODEL, QWEN, SLOW, box, type, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const INKLING = "strata_inkling";
/** Con el nombre de su familia delante o sin él: depende de si ya se ha leído el catálogo. */
const INKLING_NAME = /GSQ-RCO-IQ3_S/;
const [fits, , , readsDisk] = checkGolden;
const TIGHT = "strataServe.slow.tightRam";
const DISK = "strataServe.slow.allOnDisk";
const slow = (code: string, params = {}) => ({ code: "slowStart", message: ui(code, params), issues: [] });

let app: ChatApp;
/** Lo que se ve del modelo antes de arrancarlo. */
let check: unknown;
/** Por qué no lo arranca Rust a la primera, y qué aviso le vale para hacerlo. */
let asks: ReturnType<typeof slow> | null;
/** Lo que se le ha mandado al arrancar. */
let started: Record<string, unknown>[];

beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.backend.profiles = [
    {
      schemaVersion: 1,
      createdAtMs: 1,
      updatedAtMs: 1,
      origin: "app",
      profile: {
        id: INKLING,
        name: "Inkling",
        installRoot: "C:\\motores\\strata",
        runConfig: "C:\\datos\\strata-inkling.json",
        family: "inkling-2-mini",
        model: "GSQ-RCO-IQ3_S",
        contextTokens: 32768,
        port: 8080,
        tuning: { expertVramGb: 4 },
      },
    },
  ];
  check = fits;
  asks = null;
  started = [];
  app.intercept = (command, args) => {
    switch (command) {
      case "room_programs":
        return roomGolden.room;
      case "strata_profile_check":
        // Con los ajustes del perfil: de ellos depende dónde acaba el modelo.
        expect(args.tuning).toEqual({ expertVramGb: 4 });
        return check;
      case "strata_service_start":
        started.push(args);
        if (asks !== null && args.accepted !== asks.message.code) throw asks;
        app.orders.push(`start ${String(args.profileId)}`);
        app.status = { ...app.loaded(INKLING), generation: app.status.generation + 1 };
        return app.status;
      default:
        return undefined;
    }
  };
});
afterEach(() => app.close());

const chip = () => screen.getByRole("status", { name: "Estado del chat" }).textContent ?? "";
async function choose(model: RegExp, language: "es" | "en" = "es"): Promise<void> {
  const [button, group] = language === "es" ? ["Motor y modelo", "Tus modelos"] : ["Engine and model", "Your models"];
  fireEvent.click(screen.getByRole("button", { name: button }));
  const list = await screen.findByRole("group", { name: group }, SLOW);
  fireEvent.click(within(list).getByRole("button", { name: model }));
}
const question = () => screen.findByRole("alert", undefined, SLOW);
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

/** Parado, y el último que se usó fue este. */
function stoppedWithInkling(): void {
  app.status = { ...app.status, state: "stopped", active: false, generation: 2, profileId: null };
  localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine: "strata", profileId: INKLING }));
}

describe("un modelo que se va a leer del disco", () => {
  beforeEach(() => {
    check = readsDisk;
    asks = slow(DISK);
  });

  it("lo pregunta antes de quitar el que hay", async () => {
    await app.open();
    await waitFor(() => expect(chip()).toContain(MODEL[QWEN]!), SLOW);
    type("a medias");
    await choose(INKLING_NAME);
    const text = (await question()).textContent!;
    expect(text).toContain("todavía no se ha cargado");
    expect(text).toContain("casi todo se leerá del disco mientras escribe");
    // No es un fallo, y el que había sigue ahí.
    expect(text).not.toContain("No se ha podido");
    expect(screen.queryByRole("button", { name: "Reintentar" })).toBeNull();
    await wait(40);
    expect(app.orders).toEqual([]);
    expect(started).toEqual([]);
    expect(chip()).toContain(MODEL[QWEN]!);
    expect(box().value).toBe("a medias");
  });

  it("se puede arrancar igual, y ya no vuelve a preguntarlo", async () => {
    await app.open();
    await choose(INKLING_NAME);
    await question();
    press("Arrancarlo igual");
    await waitFor(() => expect(app.orders).toEqual(["stop", `start ${INKLING}`]), SLOW);
    expect(started).toEqual([{ profileId: INKLING, accepted: DISK }]);
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull(), SLOW);

    // Otro día: del disco igual, pero ya se sabe. Arranca solo, como los demás.
    app.status = { ...app.status, state: "stopped", active: false, generation: 0, profileId: null };
    await app.restart();
    await waitFor(() => expect(app.orders).toHaveLength(3), SLOW);
    expect(app.orders[2]).toBe(`start ${INKLING}`);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("al abrir ForJalAI no arranca solo: espera a que se diga que sí", async () => {
    stoppedWithInkling();
    app.status = { ...app.status, generation: 0 };
    await app.open();
    await waitFor(() => expect(started).toHaveLength(1), SLOW);
    await wait(60);
    expect(app.orders).toEqual([]);
    expect(screen.queryByRole("alert")).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: /^Cargar/ }, SLOW));
    await question();
    press("Arrancarlo igual");
    await waitFor(() => expect(app.orders).toEqual([`start ${INKLING}`]), SLOW);
  });

  it("también se puede elegir otro, o dejarlo", async () => {
    await app.open();
    await choose(INKLING_NAME);
    await question();
    press("Elegir otro");
    expect(await screen.findByRole("group", { name: "Tus modelos" }, SLOW)).toBeTruthy();
    press("Cerrar");
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(started).toEqual([]);
  });
});

describe("un modelo que deja el equipo casi sin memoria", () => {
  beforeEach(() => {
    asks = slow(TIGHT, { neededGb: 10.5, freeGb: 7.6 });
    stoppedWithInkling();
  });

  it("lo dice, ofrece hacer sitio y se puede arrancar igual", async () => {
    await app.open();
    fireEvent.click(await screen.findByRole("button", { name: /^Cargar/ }, SLOW));
    expect((await question()).textContent).toContain("hacen falta unos 10,5 GB de memoria libre y ahora hay 7,6 GB");
    press("Hacer sitio");
    expect(await screen.findByText(/Faltan 2,9 GB de memoria libre/, undefined, SLOW)).toBeTruthy();
    press("Arrancarlo igual");
    await waitFor(() => expect(app.orders).toEqual([`start ${INKLING}`]), SLOW);
    expect(started.map((args) => args.accepted)).toEqual([undefined, TIGHT]);
  });

  it("si se pregunta al enviar, lo escrito se queda en la caja y no se manda nada", async () => {
    await app.open();
    type("¿Qué es un volcán?");
    fireEvent.click(await screen.findByRole("button", { name: /^Cargar .* y enviar$/ }, SLOW));
    expect((await question()).textContent).toContain("Cabe muy justo");
    await wait(60);
    expect(box().value).toBe("¿Qué es un volcán?");
    expect(app.sent()).toEqual([]);
    expect(app.orders).toEqual([]);
  });

  it("haber aceptado eso no vale para otra cosa", async () => {
    await app.open();
    fireEvent.click(await screen.findByRole("button", { name: /^Cargar/ }, SLOW));
    await question();
    asks = slow(DISK);
    press("Arrancarlo igual");
    await waitFor(async () => expect((await question()).textContent).toContain("se leerá del disco"), SLOW);
    expect(app.orders).toEqual([]);
  });

  it("si no llega ni a caber, es un fallo y no se ofrece arrancarlo igual", async () => {
    asks = {
      code: "insufficientMemory",
      message: ui("strataServe.error.ramShort", { neededGb: 7, freeGb: 5.5 }),
      issues: [],
    };
    await app.open();
    fireEvent.click(await screen.findByRole("button", { name: /^Cargar/ }, SLOW));
    const text = (await question()).textContent!;
    expect(text).toContain("No se ha podido cargar");
    expect(text).toContain("necesita al menos 7 GB de memoria libre y ahora hay 5,5 GB");
    expect(screen.queryByRole("button", { name: "Arrancarlo igual" })).toBeNull();
    press("Hacer sitio");
    expect(await screen.findByText(/Faltan 1,5 GB de memoria libre/, undefined, SLOW)).toBeTruthy();
  });

  it("en inglés", async () => {
    setPreferences("en", "simple");
    await app.open("en");
    fireEvent.click(await screen.findByRole("button", { name: /^Load/ }, SLOW));
    expect((await question()).textContent).toContain("about 10.5 GB of free memory, and there are 7.6 GB now");
    press("Start it anyway");
    await waitFor(() => expect(app.orders).toEqual([`start ${INKLING}`]), SLOW);
  });
});
