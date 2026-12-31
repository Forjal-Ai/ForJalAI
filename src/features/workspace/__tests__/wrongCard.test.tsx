/**
 * T11 · fase 2 — El motor instalado no es para la tarjeta de este equipo: el disco viene de otro
 * ordenador, o se ha cambiado la tarjeta. ForJalAI no lo arranca solo, dice por qué y lo cambia con
 * un botón, sin tocar los perfiles.
 */
import { cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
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

import cardFitGolden from "../../../lib/__tests__/fixtures/engine_card_fit.golden.json";
import catalogGolden from "../../../lib/__tests__/fixtures/engine_catalog_get.golden.json";
import installReportGolden from "../../../lib/__tests__/fixtures/engine_install_report.golden.json";
import prepareReportGolden from "../../../lib/__tests__/fixtures/engine_prepare_report.golden.json";
import { ui } from "../../../i18n/__tests__/englishKit";
import { LAST_LAUNCH_STORAGE_KEY } from "../../../lib/lastLaunch";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { ChatApp, GPT, MODEL, SLOW, box, type, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const RADEON = "AMD Radeon RX 6650 XT";
/** Un llama.cpp para NVIDIA en un equipo con una Radeon, como lo escribe Rust. */
const unused = { ...cardFitGolden[0]!, card: RADEON };

let app: ChatApp;
/** Lo que dice Rust del motor instalado. */
let fits: unknown[];
/** Cómo acaba la instalación: `null` = bien. */
let refusal: unknown;
/** Lo que se ha pedido sobre el motor, en orden. */
let asked: string[];

beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.status = { ...app.status, state: "stopped", active: false, generation: 0, profileId: null };
  localStorage.setItem(
    LAST_LAUNCH_STORAGE_KEY,
    JSON.stringify({ engine: "llama-cpp", profileId: GPT }),
  );
  fits = [unused];
  refusal = null;
  asked = [];
  app.intercept = (command, args) => {
    switch (command) {
      case "engine_card_fit":
        return { value: fits };
      case "llama_service_start":
        asked.push(args.automatic === true ? "arranca solo" : "arranca");
        if (args.automatic === true && fits.length > 0) {
          throw { code: "wrongCard", message: ui("llamaProfile.error.wrongCard"), issues: [] };
        }
        return undefined;
      case "supervisor_stop":
        asked.push("para");
        return undefined;
      case "engine_catalog_get":
        return { ...catalogGolden[0]!, engineId: "llama-cpp", releases: [] };
      case "engine_catalog_refresh":
        asked.push("consulta");
        return { ...catalogGolden[0]!, engineId: "llama-cpp" };
      case "engine_install":
        asked.push(`instala ${args.engineId} ${args.version} replace=${args.replace}`);
        if (refusal !== null) throw refusal;
        fits = [];
        return { ...installReportGolden, engineId: "llama-cpp", version: "1.2.0" };
      default:
        return undefined;
    }
  };
});
afterEach(() => app.close());

const yours = () => screen.findByRole("region", { name: "Tu motor" }, SLOW);
const swap = (name = "Cambiar al de tu tarjeta") =>
  screen.findByRole("button", { name }, SLOW);

describe("un motor que no es para la tarjeta", () => {
  it("no arranca solo al abrir, y «Tu motor» dice por qué", async () => {
    await app.open();
    await swap();
    await wait(80);
    expect(asked).toEqual(["arranca solo"]);
    expect(app.orders).toEqual([]);
    const text = (await yours()).textContent;
    expect(text).toContain("Tu motor no usa la tarjeta gráfica");
    expect(text).toContain(`Es para tarjetas NVIDIA, y la de este equipo es una ${RADEON}`);
    expect(text).toContain("Se descargan 586,1 MiB.");
    expect(text).toContain("Tus modelos y perfiles se quedan como están.");
    // No es un fallo que haya que cerrar.
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("si es el único y nunca se ha usado, tampoco", async () => {
    localStorage.removeItem(LAST_LAUNCH_STORAGE_KEY);
    app.backend.llamaProfiles = app.backend.llamaProfiles.slice(0, 1);
    await app.open();
    await swap();
    await wait(80);
    expect(asked).toEqual(["arranca solo"]);
    expect(app.orders).toEqual([]);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("se cambia desde ahí y arranca lo que se quería usar", async () => {
    await app.open();
    fireEvent.click(await swap());
    await waitFor(() => expect(app.orders).toEqual([`start ${GPT}`]), SLOW);
    expect(asked).toEqual([
      "arranca solo",
      "consulta",
      "instala llama-cpp 1.2.0 replace=true",
      "arranca",
    ]);
    await waitFor(
      () => expect(screen.queryByRole("button", { name: "Cambiar al de tu tarjeta" })).toBeNull(),
      SLOW,
    );
  });

  it("si el cambio falla, lo dice, y se puede arrancar así", async () => {
    refusal = { code: "cardNotSeen", message: ui("install.error.cardNotSeen") };
    await app.open();
    fireEvent.click(await swap());
    const alert = await within(await yours()).findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain("no se ha cambiado nada");
    expect(app.orders).toEqual([]);
    // Se puede volver a intentar, o arrancarlo como está.
    expect((await swap()).hasAttribute("disabled")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: `Cargar ${MODEL[GPT]}` }));
    await waitFor(() => expect(app.orders).toEqual([`start ${GPT}`]), SLOW);
  });

  it("si hay uno mejor para la tarjeta, se ofrece sin impedir nada", async () => {
    fits = [{ ...unused, problem: "slower", madeFor: null, downloadBytes: null }];
    app.intercept = ((before) => (command, args) =>
      command === "llama_service_start" ? undefined : before(command, args))(app.intercept);
    // Parado a mano: el de siempre arranca solo.
    app.status = { ...app.status, generation: 2 };
    await app.open();
    const text = (await yours()).textContent;
    await waitFor(async () =>
      expect((await yours()).textContent).toContain(`Hay una versión hecha para tu ${RADEON}`),
    );
    expect(text).not.toContain("solo con el procesador");
    expect(screen.queryByText(/Se descargan/)).toBeNull();
  });

  it("con el motor que toca no se dice nada", async () => {
    fits = [];
    await app.open();
    await waitFor(() => expect(app.orders).toEqual([`start ${GPT}`]), SLOW);
    expect(asked).toEqual(["arranca solo"]);
    expect(screen.queryByText(/no usa la tarjeta/)).toBeNull();
  });

  it("en inglés", async () => {
    cleanup();
    setPreferences("en", "simple");
    await app.open("en");
    await swap("Switch to the one for your card");
    const text = (await screen.findByRole("region", { name: "Your engine" }, SLOW)).textContent;
    expect(text).toContain(`It is for NVIDIA cards, and this computer's card is ${RADEON}`);
  });
});

/** Strata es un programa que vale para todas las tarjetas, y aparte baja el motor de cada una: con
 *  el de la anterior no arranca, ni siquiera más despacio. */
describe("Strata sin el motor de la tarjeta", () => {
  const INKLING = "strata_inkling";
  const missing = { ...cardFitGolden[2]!, card: RADEON };
  /** Lo que queda por resolver después de «Preparar». */
  let after: unknown[];

  beforeEach(() => {
    localStorage.setItem(
      LAST_LAUNCH_STORAGE_KEY,
      JSON.stringify({ engine: "strata", profileId: INKLING }),
    );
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
          model: "gsq-rco-iq3_s",
          contextTokens: 32768,
          port: 8080,
          tuning: {},
        },
      },
    ];
    fits = [unused, missing];
    after = [unused];
    app.intercept = (command, args) => {
      switch (command) {
        case "engine_card_fit":
          return { value: fits };
        case "strata_service_start":
          asked.push("arranca");
          if (fits.includes(missing)) {
            throw { code: "wrongCard", message: ui("strataServe.error.wrongCard"), issues: [] };
          }
          app.orders.push(`start ${String(args.profileId)}`);
          return { ...app.status, state: "starting", active: true, generation: 1, profileId: INKLING };
        case "engine_prepare":
          asked.push(`prepara ${String(args.installationId)}`);
          if (refusal !== null) throw refusal;
          fits = after;
          return { ...prepareReportGolden, engineId: "strata", ready: true };
        default:
          return undefined;
      }
    };
  });

  const get = (name = "Descargar el de tu tarjeta") => swap(name);

  it("lo dice en vez de intentarlo, y no ofrece arrancarlo así", async () => {
    await app.open();
    await get();
    await wait(80);
    expect(app.orders).toEqual([]);
    const text = (await yours()).textContent;
    expect(text).toContain("A Strata le falta el motor de tu tarjeta");
    expect(text).toContain(`El que hay es para otra tarjeta, y la de este equipo es una ${RADEON}`);
    expect(text).toContain("Lo descarga Strata de su sitio oficial.");
    // Lo del otro motor no viene a cuento aquí.
    expect(text).not.toContain("solo con el procesador");
    expect(screen.queryByRole("button", { name: /^Cargar/ })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("si aun así se envía algo, sigue el aviso con su botón y lo escrito no se pierde", async () => {
    await app.open();
    await get();
    type("¿Estás ahí?");
    fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(asked).toEqual(["arranca", "arranca"]), SLOW);
    await wait(80);
    expect((await get()).hasAttribute("disabled")).toBe(false);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(box().value).toBe("¿Estás ahí?");
    expect(app.sent()).toEqual([]);
  });

  it("lo baja Strata con un clic, y arranca lo que se quería usar", async () => {
    await app.open();
    fireEvent.click(await get());
    await waitFor(() => expect(app.orders).toEqual([`start ${INKLING}`]), SLOW);
    expect(asked).toEqual(["arranca", `prepara ${missing.installationId}`, "arranca"]);
  });

  it("si al acabar sigue sin él, lo cuenta y no arranca", async () => {
    after = fits;
    await app.open();
    fireEvent.click(await get());
    const alert = await within(await yours()).findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain("sigue sin motor para esta tarjeta");
    expect(app.orders).toEqual([]);
    expect((await get()).hasAttribute("disabled")).toBe(false);
  });

  it("si falla, dice por qué y se puede repetir", async () => {
    refusal = { code: "networkUnavailable", message: ui("prepare.error.noBundledRuntime") };
    await app.open();
    fireEvent.click(await get());
    await within(await yours()).findByRole("alert", undefined, SLOW);
    expect(app.orders).toEqual([]);
    refusal = null;
    fireEvent.click(await get());
    await waitFor(() => expect(app.orders).toEqual([`start ${INKLING}`]), SLOW);
  });

  it("en inglés", async () => {
    cleanup();
    setPreferences("en", "simple");
    await app.open("en");
    await get("Download the one for your card");
    const text = (await screen.findByRole("region", { name: "Your engine" }, SLOW)).textContent;
    expect(text).toContain("Strata is missing the engine for your card");
  });
});
