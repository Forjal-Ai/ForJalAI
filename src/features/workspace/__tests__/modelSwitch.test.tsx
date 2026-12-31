/**
 * T6 · fase 5d — Cambiar de modelo sin salir del chat, y escribir mientras se
 * carga. Se monta la `App` real con la ruta protegida; Rust es un doble que
 * lleva la cuenta de qué motor está en marcha y de lo que se le pide, en orden.
 */
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

import App from "../../../App";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { LAST_LAUNCH_STORAGE_KEY } from "../../../lib/lastLaunch";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../../lib/preferences";
import {
  resetProtectedModeForTests,
  resetProtectedRuntimeForTests,
} from "../../../lib/protectedWorkspaceStore";
import { SPEED_TEST_RUN_ID } from "../../../lib/speedTest";
import { expectedStart, recordStart } from "../../../lib/startTimes";
import type { SupervisorStatusDto } from "../../../lib/supervisor";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import roomGolden from "../../../lib/__tests__/fixtures/room.golden.json";
import checkGolden from "../../../lib/__tests__/fixtures/llama_profile_check.golden.json";
import diagnosticsGolden from "../../../lib/__tests__/fixtures/managed_run_diagnostics.golden.json";
import enginesListGolden from "../../../lib/__tests__/fixtures/engines_list.golden.json";
import performanceGolden from "../../../lib/__tests__/fixtures/performance_report.golden.json";
import systemFactsGolden from "../../../lib/__tests__/fixtures/system_facts_get.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { FakeProtectedIpc } from "../../../lib/__tests__/protectedWorkspaceTestKit";
import { FakeBackend, SLOW, setPreferences } from "../../downloads/__tests__/fakeBackend";
import { managedStatusFor, strataServiceFor } from "../../engine-studio/__tests__/engineHomeKit";
import { NO_DIAGNOSIS, NO_LOGS } from "../../system/__tests__/systemKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/** Los ids son los del golden de Rendimiento, que trae sus velocidades. */
const GPT = "llama_gpt";
const QWEN = "llama_mio";
const MODEL: Record<string, string> = { [GPT]: "gpt-oss-20b-MXFP4", [QWEN]: "Qwen3.8-27B-UD-Q4_K_M" };
const saved = (id: string, name: string) => ({
  schemaVersion: 1,
  createdAtMs: 1,
  updatedAtMs: 1,
  origin: "app",
  profile: { id, name, exePath: "C:\\l\\llama-server.exe", modelPath: `D:\\m\\${MODEL[id]}.gguf`, port: 8080, tuning: {} },
});

let ipc: FakeProtectedIpc;
let backend: FakeBackend;
let status: SupervisorStatusDto;
/** Lo que se le ha pedido al motor, en orden. */
let orders: string[];
let issues: unknown[];
let refusal: unknown;
/** El arranque aceptado termina así al siguiente vistazo. */
let outcome: "ready" | "error" | "loading";
/** Lo que se reconoce en los registros de la última ejecución. */
let diagnosis: unknown;
/** Lo que tarda Rust en aceptar un arranque (espera a que la tarjeta suelte su
 *  memoria). */
let accepting: Promise<void>;
/** Lo que tarda Rust en decir cómo está el motor. */
let looking: Promise<void>;
/** Turnos que Rust ha rechazado porque no había motor. */
let rejected: number;

const change = (next: Partial<SupervisorStatusDto>) => {
  status = { ...status, generation: status.generation + 1, ...next };
  return status;
};
const loaded = (profileId: string) =>
  supervisorStatus({ state: "ready", active: true, generation: 3, profileId });
const stopped = (generation: number) =>
  supervisorStatus({ state: "stopped", active: false, generation, profileId: null, pid: null, uptimeMs: null });

beforeEach(() => {
  localStorage.clear();
  setPreferences("es", "simple");
  resetProtectedModeForTests();
  resetProtectedRuntimeForTests();
  ipc = new FakeProtectedIpc();
  channels.create = (onMessage) => ipc.createChannel(onMessage);
  backend = new FakeBackend();
  backend.llamaProfiles = [saved(GPT, "gpt-oss en la tarjeta"), saved(QWEN, "Mi modelo")];
  status = loaded(QWEN);
  orders = [];
  issues = [];
  refusal = null;
  outcome = "ready";
  diagnosis = NO_DIAGNOSIS;
  accepting = Promise.resolve();
  looking = Promise.resolve();
  rejected = 0;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === "protected_turn_begin" && !status.active) {
      rejected += 1;
      throw { code: "noManagedService", message: "No hay ningún motor gestionado en ejecución" };
    }
    if (command.startsWith("protected_")) return ipc.invoke(command, args ?? {});
    switch (command) {
      case "engines_list":
        return enginesListGolden;
      case "system_facts_get":
        return systemFactsGolden[0];
      case "performance_report":
        return performanceGolden[0];
      case "managed_run_logs":
        return NO_LOGS;
      case "managed_run_diagnostics":
        return diagnosis;
      case "strata_service_status":
        return strataServiceFor(status, "strata");
      case "room_programs":
        return roomGolden.room;
      case "llama_profile_check":
        orders.push("check");
        return { ...checkGolden.ok, issues };
      case "supervisor_stop":
        orders.push("stop");
        return change({ state: "stopped", active: false, pid: null, uptimeMs: null });
      case "llama_service_start": {
        const profileId = String(args?.profileId);
        orders.push(`start ${profileId}`);
        await accepting;
        if (refusal !== null) throw refusal;
        return change({ state: "starting", active: true, profileId, pid: 9, uptimeMs: 100, lastError: null });
      }
      case "supervisor_status":
        await looking;
        if (status.state === "starting" && outcome === "ready") {
          status = { ...status, state: "ready", uptimeMs: 14_000 };
        }
        if (status.state === "starting" && outcome === "error") {
          status = {
            ...status,
            state: "error",
            active: false,
            lastError: { code: "common.data.literal", params: { text: "El motor se cerró al cargar." } },
          };
        }
        return status;
      case "managed_service_status": {
        const managed = { ...managedStatusFor(status, "strata"), engine: status.active ? "llama-cpp" : null };
        if (status.state !== "ready" || status.profileId === SPEED_TEST_RUN_ID) return managed;
        return {
          ...managed,
          port: 8080,
          url: "http://127.0.0.1:8080",
          httpStatus: 200,
          identity: "verified",
          serviceVerified: true,
          models: [
            {
              id: MODEL[status.profileId ?? ""],
              created: null,
              ownedBy: null,
              status: "loaded",
              asleep: false,
              contextTokens: 8192,
              inputModalities: ["text"],
              outputModalities: ["text"],
            },
          ],
        };
      }
      default:
        return backend.handle(command, args);
    }
  });
});
afterEach(() => {
  cleanup();
  backend.dropReplies();
  resetProtectedModeForTests();
  resetProtectedRuntimeForTests();
});

/* ─────────────── Lo que hace quien usa la app ─────────────── */

async function open(): Promise<void> {
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <ManagedEngineStatusProvider>
                <App />
              </ManagedEngineStatusProvider>
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  await go("Chat");
  await screen.findByRole("textbox", { name: "Mensaje" }, SLOW);
}
async function go(page: string): Promise<void> {
  const menu = (await screen.findAllByRole("navigation", undefined, SLOW))[0]!;
  fireEvent.click(within(menu).getByRole("button", { name: page }));
}
const box = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensaje" });
const type = (value: string) => fireEvent.change(box(), { target: { value } });
const enter = () => fireEvent.keyDown(box(), { key: "Enter" });
const chip = () => screen.getByRole("status", { name: "Estado del chat" }).textContent ?? "";
const chipSays = (text: string) => waitFor(() => expect(chip()).toContain(text), SLOW);
/** Abre el menú y devuelve la lista de modelos. */
async function menu(): Promise<HTMLElement> {
  fireEvent.click(screen.getByRole("button", { name: "Motor y modelo" }));
  return screen.findByRole("group", { name: "Tus modelos" }, SLOW);
}
const option = (list: HTMLElement, model: string) =>
  within(list).getByRole<HTMLButtonElement>("button", { name: new RegExp(model) });
async function choose(model: string): Promise<void> {
  fireEvent.click(option(await menu(), model));
}
const sent = () => ipc.calls.filter((call) => call.command === "protected_turn_begin");
const wait = (ms: number) => act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

/* ─────────────── La lista ─────────────── */

describe("la lista de modelos del chat", () => {
  it("dice cuál está cargado, con qué motor va cada uno y a qué velocidad ha respondido aquí", async () => {
    await open();
    await chipSays(MODEL[QWEN]!);
    const list = await menu();
    expect(option(list, MODEL[QWEN]!).getAttribute("aria-current")).toBe("true");
    expect(option(list, MODEL[QWEN]!).textContent).toContain("En uso");
    expect(option(list, MODEL[QWEN]!).disabled).toBe(true);
    // 60 tokens por segundo con respuestas de sobra; Qwen tiene 2 y hacen falta 3.
    await waitFor(() => expect(option(list, MODEL[GPT]!).textContent).toContain("llama.cpp · muy rápido"), SLOW);
    expect(option(list, MODEL[QWEN]!).textContent).toContain("sin medir");
    expect(list.textContent).not.toMatch(/tok\/s|perfil/);
  });

  it("en Avanzado, con su nombre y la cifra", async () => {
    setPreferences("es", "advanced");
    await open();
    const list = await menu();
    await waitFor(
      () => expect(option(list, MODEL[GPT]!).textContent).toContain("gpt-oss en la tarjeta · llama.cpp · 60 tok/s"),
      SLOW,
    );
  });

  it("dos configuraciones del mismo modelo se distinguen por su nombre", async () => {
    const twin = saved(GPT, "Con una capa en RAM");
    backend.llamaProfiles.push({ ...twin, profile: { ...twin.profile, id: "llama_gpt-2" } });
    await open();
    const list = await menu();
    expect(within(list).getAllByRole("button").map((item) => item.textContent)).toEqual([
      expect.stringContaining("gpt-oss en la tarjeta"),
      expect.not.stringContaining("Mi modelo"),
      expect.stringContaining("Con una capa en RAM"),
    ]);
  });

  it("con una respuesta en curso no se puede cambiar, y dice por qué", async () => {
    ipc = new FakeProtectedIpc({ manualWorker: true });
    await open();
    await chipSays(MODEL[QWEN]!);
    type("Cuéntame algo");
    enter();
    await screen.findByRole("button", { name: "Detener" }, SLOW);
    const list = await menu();
    expect(screen.getByText(/espera a que termine la respuesta o detenla/)).toBeTruthy();
    // Parar el motor cortaría la respuesta: lo que toca es «Detener».
    expect(screen.queryByRole("button", { name: "Parar el motor" })).toBeNull();
    expect(option(list, MODEL[GPT]!).disabled).toBe(true);
    fireEvent.click(option(list, MODEL[GPT]!));
    await wait(30);
    expect(orders).toEqual([]);
  });

  it("durante una prueba de velocidad, tampoco", async () => {
    status = loaded(SPEED_TEST_RUN_ID);
    await open();
    const list = await menu();
    expect(screen.getByText(/Hay una prueba de velocidad en marcha/)).toBeTruthy();
    expect(within(list).getAllByRole<HTMLButtonElement>("button").every((item) => item.disabled)).toBe(true);
  });

  it("lleva a Modelos y a Motores", async () => {
    await open();
    await menu();
    press("Añadir otro modelo");
    await screen.findByRole("tab", { name: "Catálogo" }, SLOW);
  });
});

/* ─────────────── El cambio ─────────────── */

describe("cambiar de modelo", () => {
  it("comprueba el nuevo, para el que hay y lo arranca, sin perder lo escrito", async () => {
    await open();
    await chipSays(MODEL[QWEN]!);
    type("a medias");
    await choose(MODEL[GPT]!);
    await chipSays(MODEL[GPT]!);
    await chipSays("Modelo disponible");
    expect(orders).toEqual(["check", "stop", `start ${GPT}`]);
    expect(box().value).toBe("a medias");
    expect(screen.queryByRole("alert")).toBeNull();
    // Y el siguiente «Arrancar de nuevo» es ya este.
    expect(JSON.parse(localStorage.getItem(LAST_LAUNCH_STORAGE_KEY)!)).toEqual({
      engine: "llama-cpp",
      profileId: GPT,
    });
    type("¿Quién eres?");
    enter();
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
  });

  it("entre que se para uno y arranca el otro sigue diciendo que está cambiando", async () => {
    let accept = (): void => undefined;
    accepting = new Promise((resolve) => (accept = resolve));
    await open();
    await chipSays(MODEL[QWEN]!);
    await choose(MODEL[GPT]!);
    await waitFor(() => expect(orders).toContain(`start ${GPT}`), SLOW);
    await wait(30);
    expect(chip()).toContain("Cambiando de modelo…");
    expect(chip()).toContain(MODEL[GPT]);
    expect(chip()).not.toContain("Motor detenido");
    await act(async () => accept());
    await chipSays("Modelo disponible");
  });

  it("dos clics seguidos hacen un solo cambio", async () => {
    await open();
    await chipSays(MODEL[QWEN]!);
    const target = option(await menu(), MODEL[GPT]!);
    fireEvent.click(target);
    fireEvent.click(target);
    await chipSays("Modelo disponible");
    await wait(30);
    expect(orders).toEqual(["check", "stop", `start ${GPT}`]);
  });

  it("si le falta un archivo, el que está cargado no se toca", async () => {
    issues = checkGolden.missing.issues;
    await open();
    await chipSays(MODEL[QWEN]!);
    await choose(MODEL[GPT]!);
    const alert = await screen.findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain(`No se ha podido cargar ${MODEL[GPT]}`);
    expect(orders).toEqual(["check"]);
    expect(chip()).toContain(MODEL[QWEN]);
    expect(within(alert).queryByRole("button", { name: /^Volver a/ })).toBeNull();
    fireEvent.click(within(alert).getByRole("button", { name: "Cerrar" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("si no arranca, dice por qué y se puede volver al de antes", async () => {
    refusal = { code: "notEnoughMemory", message: "No hay memoria libre suficiente.", issues: [] };
    await open();
    await chipSays(MODEL[QWEN]!);
    await choose(MODEL[GPT]!);
    const alert = await screen.findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain(`No se ha podido cargar ${MODEL[GPT]}. No hay memoria libre suficiente.`);
    expect(within(alert).getByRole("button", { name: "Reintentar" })).toBeTruthy();
    refusal = null;
    fireEvent.click(within(alert).getByRole("button", { name: `Volver a ${MODEL[QWEN]}` }));
    await chipSays(MODEL[QWEN]!);
    await chipSays("Modelo disponible");
    expect(orders).toEqual(["check", "stop", `start ${GPT}`, "check", `start ${QWEN}`]);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("si lo que falta es memoria, ahí mismo se puede hacer sitio (T12)", async () => {
    const asked = () => invokeMock.mock.calls.filter(([command]) => command === "room_programs").length;
    refusal = { code: "wrong", message: "Otra cosa.", issues: [] };
    await open();
    await chipSays(MODEL[QWEN]!);
    await choose(MODEL[GPT]!);
    const other = await screen.findByRole("alert", undefined, SLOW);
    expect(within(other).queryByRole("button", { name: "Hacer sitio" })).toBeNull();
    refusal = {
      code: "insufficientMemory",
      message: { code: "strataServe.error.insufficientMemory", params: { neededGb: 12.1, freeGb: 9.6 } },
      issues: [],
    };
    fireEvent.click(within(other).getByRole("button", { name: "Reintentar" }));
    const make = await screen.findByRole("button", { name: "Hacer sitio" }, SLOW);
    // Solo se mira al pedirlo.
    expect(asked()).toBe(0);
    fireEvent.click(make);
    expect(await screen.findByText(/Faltan 2,5 GB de memoria libre/)).toBeTruthy();
    const [studio] = within(screen.getByText(/Faltan 2,5 GB/).closest<HTMLElement>(".law-programs")!).getAllByRole("listitem");
    expect(studio!.textContent).toContain("Con este basta.");
    // El motivo sigue a la vista.
    expect(screen.getByRole("alert").textContent).toContain(`No se ha podido cargar ${MODEL[GPT]}`);
  });

  it("si el motor se cae al cargarlo, lee el motivo; lo que esperaba no sale ni se pierde", async () => {
    outcome = "error";
    await open();
    await chipSays(MODEL[QWEN]!);
    type("sigo aquí");
    await choose(MODEL[GPT]!);
    enter();
    const alert = await screen.findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain("El motor se cerró al cargar.");
    expect(within(alert).getByRole("button", { name: `Volver a ${MODEL[QWEN]}` })).toBeTruthy();
    expect(box().value).toBe("sigo aquí");
    expect(sent()).toHaveLength(0);
  });

  // T11: en vez de «el proceso terminó con el código 3221226505».
  it("si en los registros se reconoce el motivo, dice ese", async () => {
    outcome = "error";
    diagnosis = {
      ...diagnosticsGolden,
      findings: [{ ...diagnosticsGolden.findings[0]!, code: "CARD_NOT_RESPONDING", severity: "error" }],
    };
    await open();
    await chipSays(MODEL[QWEN]!);
    type("sigo aquí");
    await choose(MODEL[GPT]!);
    enter();
    const alert = await screen.findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain("La tarjeta gráfica no responde. Reinicia el equipo");
    expect(alert.textContent).not.toContain("El motor se cerró al cargar.");
    expect(within(alert).getByRole("button", { name: `Volver a ${MODEL[QWEN]}` })).toBeTruthy();
    expect(box().value).toBe("sigo aquí");
    expect(sent()).toHaveLength(0);
  });

  it("al reintentar una carga fallida, el fallo anterior no anula lo que se envía", async () => {
    outcome = "error";
    await open();
    await chipSays(MODEL[QWEN]!);
    await choose(MODEL[GPT]!);
    const alert = await screen.findByRole("alert", undefined, SLOW);
    let accept = (): void => undefined;
    accepting = new Promise((resolve) => (accept = resolve));
    outcome = "ready";
    type("A la segunda");
    fireEvent.click(within(alert).getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(orders.filter((order) => order === `start ${GPT}`)).toHaveLength(2), SLOW);
    enter();
    await wait(50);
    expect(screen.getByText("El mensaje saldrá en cuanto el modelo esté listo.")).toBeTruthy();
    await act(async () => accept());
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
  });

  it("lo que se envía al cambiar va al nuevo, nunca al que se está yendo", async () => {
    await open();
    await chipSays(MODEL[QWEN]!);
    type("¿Quién eres?");
    await choose(MODEL[GPT]!);
    enter();
    await wait(30);
    expect(sent()).toHaveLength(0);
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    expect(orders).toEqual(["check", "stop", `start ${GPT}`]);
    expect(status).toMatchObject({ state: "ready", profileId: GPT });
  });

  it("y si el nuevo no puede cargarse, tampoco acaba en el antiguo", async () => {
    issues = checkGolden.missing.issues;
    await open();
    await chipSays(MODEL[QWEN]!);
    type("Para el otro");
    await choose(MODEL[GPT]!);
    enter();
    const alert = await screen.findByRole("alert", undefined, SLOW);
    fireEvent.click(within(alert).getByRole("button", { name: "Cerrar" }));
    await wait(100);
    expect(sent()).toHaveLength(0);
    expect(box().value).toBe("Para el otro");
  });

  it("sigue adelante aunque se vaya a otra sección", async () => {
    await open();
    await chipSays(MODEL[QWEN]!);
    await choose(MODEL[GPT]!);
    await go("Ajustes");
    await waitFor(() => expect(orders).toContain(`start ${GPT}`), SLOW);
    await go("Chat");
    await chipSays(MODEL[GPT]!);
    await chipSays("Modelo disponible");
  });
});

/* ─────────────── Sin modelo cargado ─────────────── */

describe("sin ningún modelo cargado", () => {
  beforeEach(() => {
    status = stopped(2);
    localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine: "llama-cpp", profileId: GPT }));
  });

  it("ofrece cargar el último que se usó, o elegir otro", async () => {
    await open();
    await screen.findByRole("region", { name: "Tu motor" }, SLOW);
    expect(screen.getByText("Tu motor · parado")).toBeTruthy();
    press("Elegir otro");
    expect(await screen.findByRole("group", { name: "Tus modelos" }, SLOW)).toBeTruthy();
    press(`Cargar ${MODEL[GPT]}`);
    await chipSays("Modelo disponible");
    expect(orders).toEqual(["check", `start ${GPT}`]);
  });

  it("enviar lo carga y manda el mensaje cuando está listo, una sola vez", async () => {
    await open();
    type("¿Qué hora es?");
    await screen.findByRole("button", { name: `Cargar ${MODEL[GPT]} y enviar` }, SLOW);
    enter();
    enter();
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    await wait(50);
    expect(orders).toEqual(["check", `start ${GPT}`]);
    expect(sent()).toHaveLength(1);
    expect(box().value).toBe("");
  });

  it("desde que se pide, dice que está arrancando y no que está parado", async () => {
    let accept = (): void => undefined;
    accepting = new Promise((resolve) => (accept = resolve));
    await open();
    fireEvent.click(await screen.findByRole("button", { name: `Cargar ${MODEL[GPT]}` }, SLOW));
    await waitFor(() => expect(orders).toContain(`start ${GPT}`), SLOW);
    await wait(30);
    expect(chip()).toContain("Motor iniciándose…");
    expect(chip()).not.toContain("Cambiando de modelo");
    await act(async () => accept());
    await chipSays("Modelo disponible");
  });

  it("si no se recuerda ninguno, no elige por el usuario", async () => {
    localStorage.removeItem(LAST_LAUNCH_STORAGE_KEY);
    await open();
    fireEvent.click(await screen.findByRole("button", { name: "Elegir un modelo" }, SLOW));
    await screen.findByRole("group", { name: "Tus modelos" }, SLOW);
    type("hola");
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Enviar" }).disabled).toBe(true);
    enter();
    await wait(30);
    expect(orders).toEqual([]);
  });

  it("sin ninguna configuración guardada, lleva a preparar la primera", async () => {
    backend.llamaProfiles = [];
    await open();
    expect(await screen.findByText(/No hay ningún motor en marcha/, undefined, SLOW)).toBeTruthy();
    const notice = within(screen.getByRole("region", { name: "Composer" })).getByRole("note");
    fireEvent.click(within(notice).getByRole("button", { name: "Motores" }));
    await screen.findByText("Configurar y arrancar", undefined, SLOW);
  });
});

/* ─────────────── «Tu motor» y el arranque automático (T10, fase 2) ─────────────── */

describe("el motor arranca solo", () => {
  const remember = (profileId: string) =>
    localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine: "llama-cpp", profileId }));
  const onlyOne = () => (backend.llamaProfiles = [saved(GPT, "gpt-oss en la tarjeta")]);
  beforeEach(() => {
    status = stopped(0);
  });

  it("al abrir, el último que se usó; una sola vez, y el que se para a mano se queda parado", async () => {
    remember(GPT);
    await open();
    await chipSays("Modelo disponible");
    expect(orders).toEqual([`start ${GPT}`]);
    await menu();
    press("Parar el motor");
    await screen.findByText("Tu motor · parado", undefined, SLOW);
    await go("Ajustes");
    await go("Chat");
    await wait(80);
    expect(orders).toEqual([`start ${GPT}`, "stop"]);
  });

  it("si hay uno solo y no se ha usado nunca, al entrar en el Chat", async () => {
    onlyOne();
    await open();
    await chipSays("Modelo disponible");
    expect(orders).toEqual(["check", `start ${GPT}`]);
  });

  it("con varios y ninguno usado, no elige por el usuario", async () => {
    await open();
    await screen.findByRole("button", { name: "Elegir un modelo" }, SLOW);
    await wait(80);
    expect(orders).toEqual([]);
  });

  it("apagado en Ajustes, ni uno ni otro", async () => {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ ...JSON.parse(localStorage.getItem("law.preferences.v1")!), autoStart: false, autoStartChosen: true }),
    );
    onlyOne();
    await open();
    await screen.findByText("Tu motor · parado", undefined, SLOW);
    await wait(80);
    expect(orders).toEqual([]);
  });

  it("si en esta sesión ya hubo un motor, no arranca otro", async () => {
    status = stopped(2);
    onlyOne();
    await open();
    await screen.findByText("Tu motor · parado", undefined, SLOW);
    await wait(80);
    expect(orders).toEqual([]);
  });

  it("si el último no arranca, no lo intenta otra vez al entrar en el Chat", async () => {
    remember(GPT);
    onlyOne();
    refusal = { code: "launchFailed", message: "No cabe en la tarjeta." };
    await open();
    await screen.findByRole("region", { name: "Tu motor" }, SLOW);
    await go("Ajustes");
    await go("Chat");
    await wait(100);
    expect(orders).toEqual([`start ${GPT}`]);
  });

  it("si no se puede arrancar, lo dice y no lo vuelve a intentar", async () => {
    onlyOne();
    refusal = { code: "launchFailed", message: "No cabe en la tarjeta." };
    await open();
    const alert = await screen.findByRole("alert", undefined, SLOW);
    expect(alert.textContent).toContain("No cabe en la tarjeta.");
    await wait(80);
    expect(orders).toEqual(["check", `start ${GPT}`]);
    fireEvent.click(within(alert).getByRole("button", { name: "Cerrar" }));
    await wait(80);
    expect(orders).toEqual(["check", `start ${GPT}`]);
    expect(screen.getByRole("button", { name: `Cargar ${MODEL[GPT]}` })).toBeTruthy();
  });
});

describe("«Tu motor», en el Chat", () => {
  beforeEach(() => {
    status = stopped(2);
    localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine: "llama-cpp", profileId: GPT }));
  });

  it("dice el modelo, con qué motor y cuánto suele tardar; en marcha, desaparece", async () => {
    recordStart(GPT, 14_000);
    await open();
    const card = await screen.findByRole("region", { name: "Tu motor" }, SLOW);
    expect(card.textContent).toContain("parado");
    expect(card.textContent).toContain(MODEL[GPT]!);
    expect(card.textContent).toContain("llama.cpp");
    expect(card.textContent).toMatch(/14 s/);
    press(`Cargar ${MODEL[GPT]}`);
    await chipSays("Modelo disponible");
    expect(screen.queryByRole("region", { name: "Tu motor" })).toBeNull();
  });

  it("en Motores no sale", async () => {
    await open();
    await screen.findByRole("region", { name: "Tu motor" }, SLOW);
    await go("Motores");
    await screen.findByRole("combobox", { name: "Motor" }, SLOW);
    expect(screen.queryByText(/Tu motor/)).toBeNull();
  });
});

/* ─────────────── El motor se para solo ─────────────── */

/** Reproducido el 2026-12-22 con el motor real: con el modelo ya listo nadie
 *  volvía a mirarlo, y el chat seguía diciendo «Modelo disponible». */
describe("si el motor se para solo", () => {
  const die = () => {
    status = {
      ...status,
      state: "error",
      active: false,
      pid: null,
      uptimeMs: null,
      lastError: { code: "supervisor.last.endedReady", params: { pid: 9, code: 1 } },
    };
  };
  const created = () => ipc.calls.filter((call) => call.command === "protected_conversation_create");
  const looks = () => invokeMock.mock.calls.filter(([command]) => command === "supervisor_status").length;
  const comeBack = () => act(async () => void window.dispatchEvent(new Event("focus")));

  it("enviar lo vuelve a cargar y el mensaje sale, una sola vez y sin conversaciones de más", async () => {
    await open();
    await chipSays("Modelo disponible");
    die();
    type("¿Sigues ahí?");
    enter();
    enter();
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    await wait(50);
    expect(orders).toEqual(["check", `start ${QWEN}`]);
    expect(rejected).toBe(0);
    expect(sent()).toHaveLength(1);
    expect(created()).toHaveLength(1);
    expect(box().value).toBe("");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("mientras lo vuelve a cargar, el mensaje espera a la vista", async () => {
    let accept = (): void => undefined;
    accepting = new Promise((resolve) => (accept = resolve));
    await open();
    await chipSays("Modelo disponible");
    die();
    type("Espera aquí");
    enter();
    await waitFor(() => expect(orders).toContain(`start ${QWEN}`), SLOW);
    await wait(30);
    expect(screen.getByText("El mensaje saldrá en cuanto el modelo esté listo.")).toBeTruthy();
    expect(box().value).toBe("Espera aquí");
    expect(created()).toHaveLength(0);
    await act(async () => accept());
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
  });

  it("si tampoco se puede volver a cargar, lo dice, no insiste y no se pierde lo escrito", async () => {
    outcome = "error";
    await open();
    await chipSays("Modelo disponible");
    die();
    type("No me pierdas");
    enter();
    await screen.findByText(new RegExp(`No se ha podido cargar ${MODEL[QWEN]}`), undefined, SLOW);
    await wait(100);
    expect(orders).toEqual(["check", `start ${QWEN}`]);
    expect(sent()).toHaveLength(0);
    expect(created()).toHaveLength(0);
    expect(box().value).toBe("No me pierdas");
  });

  it("a mitad de una respuesta: deja de darlo por disponible y ofrece cargarlo", async () => {
    ipc = new FakeProtectedIpc({ manualWorker: true });
    await open();
    await chipSays("Modelo disponible");
    type("Cuéntame algo");
    enter();
    await screen.findByRole("button", { name: "Detener" }, SLOW);
    die();
    act(() => ipc.emitTerminalForActiveTurn("failed", { code: "disconnected", message: "corte" }));
    const alert = await screen.findByText(new RegExp(`${MODEL[QWEN]} se ha parado solo`), undefined, SLOW);
    expect(alert.textContent).not.toMatch(/PID|código/);
    expect(chip()).not.toContain("Modelo disponible");
    press(`Cargar ${MODEL[QWEN]}`);
    await chipSays("Modelo disponible");
    expect(orders).toEqual(["check", `start ${QWEN}`]);
    expect(screen.queryByText(/se ha parado solo/)).toBeNull();
  });

  it("también si la respuesta se corta antes de que el supervisor lo sepa", async () => {
    ipc = new FakeProtectedIpc({ manualWorker: true });
    await open();
    await chipSays("Modelo disponible");
    type("Cuéntame algo");
    enter();
    await screen.findByRole("button", { name: "Detener" }, SLOW);
    act(() => ipc.emitTerminalForActiveTurn("failed", { code: "disconnected", message: "corte" }));
    // Mira el proceso una vez por segundo: hasta entonces lo da por bueno.
    await wait(900);
    expect(chip()).toContain("Modelo disponible");
    die();
    expect(await screen.findByText(/se ha parado solo/, undefined, SLOW)).toBeTruthy();
    const seen = looks();
    await wait(2_000);
    expect(looks()).toBe(seen);
  });

  it("en Avanzado dice también cómo acabó", async () => {
    setPreferences("es", "advanced");
    await open();
    await chipSays("Modelo disponible");
    die();
    await comeBack();
    const notice = await screen.findByText(/se ha parado solo/, undefined, SLOW);
    expect(notice.textContent).toContain("PID 9");
  });

  it("al volver a la ventana se mira una vez; en reposo, ninguna", async () => {
    await open();
    await chipSays("Modelo disponible");
    await wait(100);
    const before = looks();
    die();
    await wait(300);
    expect(looks()).toBe(before);
    await comeBack();
    expect(await screen.findByText(/se ha parado solo/, undefined, SLOW)).toBeTruthy();
    expect(looks()).toBe(before + 1);
  });

  it("«Reintentar» no añade otra respuesta fallida: dice que se ha parado", async () => {
    ipc = new FakeProtectedIpc({ manualWorker: true });
    await open();
    await chipSays("Modelo disponible");
    type("Cuéntame algo");
    enter();
    await screen.findByRole("button", { name: "Detener" }, SLOW);
    act(() => ipc.emitTerminalForActiveTurn("cancelled"));
    const again = await screen.findByRole("button", { name: "Reintentar" }, SLOW);
    die();
    fireEvent.click(again);
    expect(await screen.findByText(/se ha parado solo/, undefined, SLOW)).toBeTruthy();
    expect(rejected).toBe(0);
    expect(sent()).toHaveLength(1);
    expect(document.querySelectorAll(".law-workspace__message--user")).toHaveLength(1);
  });

  it("lo que se teclea justo después de Intro es ya el mensaje siguiente", async () => {
    await open();
    await chipSays("Modelo disponible");
    type("Primera");
    enter();
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    await screen.findByRole("button", { name: "Enviar" }, SLOW);
    let answer = (): void => undefined;
    looking = new Promise((resolve) => (answer = resolve));
    type("Segunda");
    enter();
    type("Segunda y la terc");
    await act(async () => answer());
    await waitFor(() => expect(sent()).toHaveLength(2), SLOW);
    const { userMessage } = (sent()[1]!.args as { input: { userMessage: { content: string } } }).input;
    expect(userMessage.content).toBe("Segunda");
    expect(box().value).toBe(" y la terc");
  });

  it("un cambio de modelo que falló antes no tapa que se ha parado", async () => {
    issues = checkGolden.missing.issues;
    await open();
    await chipSays(MODEL[QWEN]!);
    await choose(MODEL[GPT]!);
    await screen.findByText(new RegExp(`No se ha podido cargar ${MODEL[GPT]}`), undefined, SLOW);
    issues = [];
    die();
    await comeBack();
    expect(await screen.findByText(new RegExp(`${MODEL[QWEN]} se ha parado solo`), undefined, SLOW)).toBeTruthy();
    type("Sigue con el de antes");
    enter();
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    expect(orders[orders.length - 1]).toBe(`start ${QWEN}`);
  });

  it("tras cargarlo desde el aviso, un envío inmediato espera y sale", async () => {
    let accept = (): void => undefined;
    accepting = new Promise((resolve) => (accept = resolve));
    await open();
    await chipSays("Modelo disponible");
    die();
    await comeBack();
    await screen.findByText(/se ha parado solo/, undefined, SLOW);
    type("Con prisa");
    press(`Cargar ${MODEL[QWEN]}`);
    await waitFor(() => expect(orders).toContain(`start ${QWEN}`), SLOW);
    enter();
    await wait(50);
    expect(screen.getByText("El mensaje saldrá en cuanto el modelo esté listo.")).toBeTruthy();
    await act(async () => accept());
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    expect(orders).toEqual(["check", `start ${QWEN}`]);
  });
});

/* ─────────────── Mientras se carga ─────────────── */

describe("mientras se carga", () => {
  beforeEach(() => {
    outcome = "loading";
    status = supervisorStatus({ state: "starting", active: true, generation: 3, profileId: GPT, uptimeMs: 4_000 });
  });
  const finish = () => {
    outcome = "ready";
  };
  const queued = () => screen.queryByText("El mensaje saldrá en cuanto el modelo esté listo.");

  it("dice lo que suele tardar solo si ya lo ha visto, sin porcentajes", async () => {
    await open();
    await chipSays(MODEL[GPT]!);
    expect(chip()).not.toContain("suele tardar");
    finish();
    await chipSays("Modelo disponible");
    // Ese arranque ya cuenta para el siguiente.
    expect(expectedStart(GPT)).toBeGreaterThanOrEqual(4_000);

    cleanup();
    recordStart(GPT, 14_200);
    recordStart(GPT, 14_400);
    outcome = "loading";
    status = { ...status, state: "starting", generation: 5 };
    await open();
    await chipSays("suele tardar 14 s");
    expect(chip()).not.toMatch(/%/);
  });

  it("tocar lo escrito anula el envío", async () => {
    await open();
    type("Primera versión");
    await waitFor(() => {
      enter();
      expect(queued()).not.toBeNull();
    }, SLOW);
    type("Primera versión, pero");
    expect(queued()).toBeNull();
    finish();
    await chipSays("Modelo disponible");
    await wait(50);
    expect(sent()).toHaveLength(0);
    expect(box().value).toBe("Primera versión, pero");
  });

  it("cambiar de sección no anula el envío: al volver sigue esperando, y sale una vez", async () => {
    await open();
    type("Sigue ahí");
    await waitFor(() => {
      enter();
      expect(queued()).not.toBeNull();
    }, SLOW);
    await go("Ajustes");
    await go("Chat");
    await waitFor(() => expect(queued()).not.toBeNull(), SLOW);
    expect(sent()).toHaveLength(0);
    finish();
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    await wait(50);
    expect(sent()).toHaveLength(1);
    expect(box().value).toBe("");
  });

  it("si el modelo termina de cargarse con otra sección abierta, sale al volver, una vez", async () => {
    await open();
    type("Sale al volver");
    await waitFor(() => {
      enter();
      expect(queued()).not.toBeNull();
    }, SLOW);
    await go("Ajustes");
    finish();
    await waitFor(() => expect(status.state).toBe("ready"), SLOW);
    await wait(100);
    await go("Chat");
    await waitFor(() => expect(sent()).toHaveLength(1), SLOW);
    await wait(50);
    expect(sent()).toHaveLength(1);
    expect(box().value).toBe("");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("ni aunque en la otra ponga lo mismo", async () => {
    const at = 1_700_000_000_000;
    const other = { id: "otra", title: "Otra", systemPrompt: null, profileId: null, modelId: null };
    ipc.seedConversation({ ...other, createdAtMs: at, updatedAtMs: at }, []);
    await open();
    fireEvent.click(await screen.findByRole("button", { name: "Abrir Otra" }, SLOW));
    type("Lo mismo");
    press("Nueva conversación");
    type("Lo mismo");
    await waitFor(() => {
      enter();
      expect(queued()).not.toBeNull();
    }, SLOW);
    fireEvent.click(await screen.findByRole("button", { name: "Abrir Otra" }, SLOW));
    await waitFor(() => expect(box().value).toBe("Lo mismo"), SLOW);
    finish();
    await chipSays("Modelo disponible");
    await wait(50);
    expect(sent()).toHaveLength(0);
  });

  it("si se abre otra conversación, no sale ni en esa ni en la suya", async () => {
    ipc.seedConversation(
      {
        id: "otra",
        title: "Otra",
        systemPrompt: null,
        profileId: null,
        modelId: null,
        createdAtMs: 1_700_000_000_000,
        updatedAtMs: 1_700_000_000_000,
      },
      [],
    );
    await open();
    type("Para la nueva");
    await waitFor(() => {
      enter();
      expect(queued()).not.toBeNull();
    }, SLOW);
    fireEvent.click(await screen.findByRole("button", { name: "Abrir Otra" }, SLOW));
    expect(queued()).toBeNull();
    finish();
    await chipSays("Modelo disponible");
    await wait(50);
    expect(sent()).toHaveLength(0);
    press("Nueva conversación");
    expect(box().value).toBe("Para la nueva");
  });
});
