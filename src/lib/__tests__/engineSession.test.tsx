/**
 * T6 · fase 5d — Lo que la app hace por su cuenta con el motor: cargar el último
 * modelo al abrir (si se pide en Ajustes), recordarlo y medir lo que tarda.
 */
import { StrictMode } from "react";
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { EngineSession } from "../EngineSession";
import { LAST_LAUNCH_STORAGE_KEY, readLastLaunch } from "../lastLaunch";
import { ManagedEngineStatusProvider } from "../managedEngineStatus";
import { PreferencesProvider } from "../preferences";
import { onProfilesChanged } from "../profiles";
import { SPEED_TEST_RUN_ID } from "../speedTest";
import { START_TIMES_STORAGE_KEY, expectedStart, recordStart } from "../startTimes";
import type { ManagedEngineStatusDto, SupervisorStatusDto } from "../supervisor";
import { SupervisorStatusProvider } from "../supervisorStatus";
import { supervisorStatus } from "./inferenceTestKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let status: SupervisorStatusDto;
let engine: ManagedEngineStatusDto["engine"];
/** El servicio, verificado y con el modelo cargado en cuanto está listo. */
const service = (): ManagedEngineStatusDto => {
  const ready = status.state === "ready";
  return {
    present: status.active,
    state: status.state,
    generation: status.active ? status.generation : null,
    profileId: status.active ? status.profileId : null,
    engine: status.active ? engine : null,
    port: 8080,
    url: "http://127.0.0.1:8080",
    checkedAtMs: Date.now(),
    httpStatus: ready ? 200 : null,
    identity: ready ? "verified" : "notChecked",
    serviceVerified: ready,
    models: ready
      ? [
          {
            id: "m",
            created: null,
            ownedBy: null,
            status: "loaded",
            asleep: false,
            contextTokens: 8192,
            inputModalities: ["text"],
            outputModalities: ["text"],
          },
        ]
      : [],
    errorCode: null,
    error: null,
  };
};
const starts = () =>
  invokeMock.mock.calls.filter(([command]) => /_start$/.test(String(command)));

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  engine = "llama-cpp";
  status = supervisorStatus({ state: "stopped", active: false, generation: 0, profileId: null });
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: { profileId?: string }) => {
    switch (command) {
      case "supervisor_status":
        return status;
      case "managed_service_status":
        return service();
      case "supervisor_start":
      case "strata_service_start":
      case "llama_service_start":
        status = supervisorStatus({
          state: "starting",
          generation: status.generation + 1,
          profileId: args?.profileId ?? null,
          uptimeMs: 0,
        });
        return status;
      default:
        throw new Error(`comando no guionizado: ${command}`);
    }
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
async function open(autoStart: boolean): Promise<void> {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ autoStart, autoStartChosen: true }));
  render(
    <StrictMode>
      <PreferencesProvider>
        <SupervisorStatusProvider>
          <ManagedEngineStatusProvider>
            <EngineSession />
          </ManagedEngineStatusProvider>
        </SupervisorStatusProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  await pass(20);
}
const remember = (engine: string, profileId: string) =>
  localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine, profileId }));

describe("cargar el último modelo al abrir", () => {
  it.each([
    ["basalt", "supervisor_start"],
    ["strata", "strata_service_start"],
    ["llama-cpp", "llama_service_start"],
  ])("con la opción puesta arranca el de %s, una sola vez", async (engine, command) => {
    remember(engine, "p1");
    await open(true);
    await pass(3_000);
    expect(starts()).toEqual([[command, expect.objectContaining({ profileId: "p1" })]]);
  });

  it("sin la opción, sin un último o con un motor de esta sesión, no arranca nada", async () => {
    remember("llama-cpp", "p1");
    await open(false);
    cleanup();
    localStorage.removeItem(LAST_LAUNCH_STORAGE_KEY);
    await open(true);
    cleanup();
    // Ya hubo uno y se paró: al recargar la ventana no vuelve solo.
    remember("llama-cpp", "p1");
    status = { ...status, generation: 2 };
    await open(true);
    cleanup();
    status = supervisorStatus({ profileId: "otro" });
    await open(true);
    expect(starts()).toEqual([]);
  });
});

describe("recordar el último y lo que tarda", () => {
  it("mide desde que arranca hasta que se puede usar", async () => {
    status = supervisorStatus({ state: "starting", generation: 4, profileId: "p2", uptimeMs: 1_000 });
    await open(false);
    await pass(5_000);
    expect(expectedStart("p2")).toBeNull();
    status = { ...status, state: "ready" };
    await pass(1_000);
    expect(readLastLaunch()).toEqual({ engine: "llama-cpp", profileId: "p2" });
    const seen = expectedStart("p2")!;
    expect(seen).toBeGreaterThanOrEqual(6_000);
    expect(seen).toBeLessThanOrEqual(7_000);
  });

  it("si al abrir ya estaba listo, lo recuerda pero no inventa cuánto tardó", async () => {
    status = supervisorStatus({ profileId: "p2", uptimeMs: 900_000 });
    await open(false);
    expect(readLastLaunch()?.profileId).toBe("p2");
    expect(localStorage.getItem(START_TIMES_STORAGE_KEY)).toBeNull();
  });

  it("una prueba de velocidad no es un modelo que recordar", async () => {
    status = supervisorStatus({ state: "starting", profileId: SPEED_TEST_RUN_ID });
    await open(false);
    status = { ...status, state: "ready" };
    await pass(1_000);
    expect(readLastLaunch()).toBeNull();
    expect(localStorage.getItem(START_TIMES_STORAGE_KEY)).toBeNull();
  });
});

// T16 — Puede haber pasado a la versión nueva, y las listas dicen cuál usa cada uno.
describe("cuando un modelo acaba de arrancar", () => {
  it.each([
    ["llama-cpp", 1],
    ["basalt", 0],
    ["strata", 0],
  ] as const)("de %s, las listas se vuelven a leer %i vez", async (kind, times) => {
    engine = kind;
    const heard = vi.fn();
    const stop = onProfilesChanged(heard);
    status = supervisorStatus({ state: "starting", generation: 4, profileId: "p2", uptimeMs: 500 });
    await open(false);
    await pass(2_000);
    expect(heard).not.toHaveBeenCalled();
    status = { ...status, state: "ready" };
    await pass(4_000);
    expect(heard).toHaveBeenCalledTimes(times);
    stop();
  });
});

describe("lo que suele tardar", () => {
  it("es la mediana de los últimos cinco, y descarta lo que no es un arranque", () => {
    expect(expectedStart("p")).toBeNull();
    for (const ms of [90_000, 90_000, 14_000, 15_000, 13_000, 60_000, 14_500]) recordStart("p", ms);
    expect(expectedStart("p")).toBe(14_500);
    // Equipo suspendido a mitad, o un reloj que ha ido hacia atrás.
    recordStart("q", 3_600_000);
    recordStart("q", -5);
    expect(expectedStart("q")).toBeNull();
  });

  it("un recuerdo dañado cuenta como no tenerlo", () => {
    for (const raw of ["no es json", "[]", "null", '{"p":"14000"}', '{"p":[null,"x",-1]}']) {
      localStorage.setItem(START_TIMES_STORAGE_KEY, raw);
      expect(expectedStart("p")).toBeNull();
    }
  });
});
