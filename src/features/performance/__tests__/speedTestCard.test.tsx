/**
 * Prueba de velocidad en Rendimiento (T7, fase 3): empezarla, seguirla,
 * cancelarla, comparar dos repartos y guardar el mejor solo si se pide.
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import checkGolden from "../../../lib/__tests__/fixtures/llama_profile_check.golden.json";
import golden from "../../../lib/__tests__/fixtures/speed_test.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import type { LlamaProfileDto } from "../../../lib/llamaService";
import { PreferencesProvider } from "../../../lib/preferences";
import {
  SPEED_TEST_RUN_ID,
  type FinishedTestDto,
  type RunningTestDto,
  type SpeedTestDto,
  type SpeedTestStatusDto,
} from "../../../lib/speedTest";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { CHAT_JARGON, CHAT_JARGON_EN } from "../../workspace/plainText";
import { SpeedTestCard } from "../SpeedTestCard";
import { SpeedTestProvider } from "../SpeedTestProvider";

const RESULTS = golden.results as unknown as SpeedTestDto[];
const [B_WINS, TIE, WARM] = RESULTS as [SpeedTestDto, SpeedTestDto, SpeedTestDto];
const RUNNING = golden.status.running.running as RunningTestDto;
const COMPLETED = golden.status.completed.last as unknown as FinishedTestDto;
const SLOW = { timeout: 4_000 };
const STOPPED = supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });

const MINE: LlamaProfileDto = {
  id: "llama_mio",
  name: "gpt-oss con una capa",
  exePath: "C:\\l\\llama-server.exe",
  modelPath: `D:\\m\\${B_WINS.model.file}`,
  port: 8080,
  tuning: B_WINS.a.tuning,
};
const AUTOMATIC: LlamaProfileDto = { ...MINE, id: "llama_auto", name: "Todo automático", modelPath: "D:\\m\\otro.gguf", tuning: undefined };

const navigate = vi.fn();
let profiles: LlamaProfileDto[];
let results: SpeedTestDto[];
let status: SpeedTestStatusDto;
let supervisor: typeof STOPPED;
let rejection: unknown;
let check: unknown;

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  navigate.mockReset();
  profiles = [MINE, AUTOMATIC];
  results = [];
  status = { running: null, last: null };
  supervisor = STOPPED;
  rejection = null;
  check = checkGolden.ok;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    const envelope = (profile: LlamaProfileDto) => ({ schemaVersion: 1, createdAtMs: 1, updatedAtMs: 1, profile });
    switch (command) {
      case "llama_profiles_list":
        return profiles.map(envelope);
      case "llama_profiles_update":
      case "llama_profiles_create": {
        const sent = args!.profile as LlamaProfileDto;
        const saved = { ...sent, id: sent.id || "llama_nuevo" };
        profiles = [...profiles.filter(({ id }) => id !== saved.id), saved];
        return envelope(saved);
      }
      case "llama_profile_check":
        return check;
      case "system_facts_get":
        throw new Error("sin sondeo en la prueba");
      case "supervisor_status":
        return supervisor;
      case "supervisor_stop":
        return (supervisor = STOPPED);
      case "speed_test_status":
        return structuredClone(status);
      case "speed_test_start":
        if (rejection !== null) throw rejection;
        status = { running: { ...RUNNING, comparing: false, side: "a", step: "starting", round: 0 }, last: null };
        return structuredClone(status);
      case "speed_test_cancel":
        status = { ...status, running: { ...status.running!, cancelling: true } };
        return structuredClone(status);
      case "speed_test_results":
        return results;
      case "speed_test_delete":
        results = results.filter(({ id }) => id !== args!.id);
        return null;
      default:
        throw new Error(`comando inesperado: ${command}`);
    }
  });
});
afterEach(cleanup);

function mount(userMode: "simple" | "advanced", language: "es" | "en" = "es") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode, language }));
  return render(
    <PreferencesProvider>
      <I18nProvider>
        <SupervisorStatusProvider>
          <SpeedTestProvider>
            <SpeedTestCard navigate={navigate} />
          </SpeedTestProvider>
        </SupervisorStatusProvider>
      </I18nProvider>
    </PreferencesProvider>,
  );
}
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const press = async (name: string | RegExp) => fireEvent.click(await screen.findByRole("button", { name }));
const pick = async (name: string, value: string) =>
  fireEvent.change(await screen.findByRole("combobox", { name }), { target: { value } });
const START = "Hacer una prueba de velocidad";
const results_ = () => screen.findByRole("region", { name: "Resultados de las pruebas" });

describe("empezar", () => {
  it("mide solo la configuración elegida", async () => {
    mount("simple");
    await pick("Qué configuración probar", AUTOMATIC.id);
    // Ya reparte el motor: en Sencillo no hay con qué compararla.
    expect(screen.queryByRole("combobox", { name: "Con qué compararla" })).toBeNull();
    await press(START);
    await waitFor(() =>
      expect(calls("speed_test_start")).toEqual([
        { request: { profileId: AUTOMATIC.id, compareWith: null, reuse: false } },
      ]),
    );
    expect(await screen.findByText(/arrancando el motor y cargando el modelo/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: START })).toBeNull();
  });

  it("la compara con el reparto automático, sin perder los demás ajustes", async () => {
    profiles = [{ ...MINE, tuning: { gpuLayers: 1, moeStore: "allRam", maxContext: 8192 } }];
    mount("simple");
    await pick("Con qué compararla", "automatic");
    expect(screen.getByText(/medirá las dos, una detrás de otra/)).toBeTruthy();
    await press(START);
    await waitFor(() => expect(calls("speed_test_start")).toHaveLength(1));
    expect(calls("speed_test_start")[0]).toEqual({
      request: { profileId: MINE.id, compareWith: { maxContext: 8192 }, reuse: false },
    });
  });

  it("en Avanzado, con otros ajustes y con el texto ya leído", async () => {
    check = checkGolden.idleCard;
    mount("advanced");
    await pick("Con qué compararla", "other");
    fireEvent.change(await screen.findByRole("combobox", { name: /^Dónde viven los expertos/ }), {
      target: { value: "" },
    });
    // El aviso de la tarjeta casi vacía también vale para el segundo reparto.
    expect(screen.getByText(/la tarjeta queda casi vacía/)).toBeTruthy();
    fireEvent.click(screen.getByRole("switch", { name: /texto ya leído/ }));
    await press(START);
    await waitFor(() => expect(calls("speed_test_start")).toHaveLength(1));
    const { request } = calls("speed_test_start")[0] as { request: { compareWith: object; reuse: boolean } };
    expect(request.reuse).toBe(true);
    expect(request.compareWith).not.toHaveProperty("moeStore");
  });

  it("si Rust la rechaza, se dice por qué", async () => {
    rejection = {
      code: "busy",
      message: { code: "speedTest.error.busy", params: { operation: { code: "operation.label.basaltModel", params: {} } } },
    };
    mount("simple");
    await press(START);
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Espera a que termine la descarga de un modelo: la prueba saldría falseada.",
    );
    expect(screen.getByRole("button", { name: START })).toBeTruthy();
  });

  it("con un motor en marcha no lo para por su cuenta: hay que pedirlo", async () => {
    supervisor = supervisorStatus({ state: "ready", active: true, profileId: "basalt-1" });
    mount("simple");
    await screen.findByText(/Hay un motor en marcha/);
    expect(screen.queryByRole("button", { name: START })).toBeNull();
    expect(calls("supervisor_stop")).toHaveLength(0);
    await press("Detener el motor");
    expect(await screen.findByRole("button", { name: START })).toBeTruthy();
    expect(calls("speed_test_start")).toHaveLength(0);
  });

  it("sin configuraciones de llama.cpp, lleva a Motores y dice qué falta", async () => {
    profiles = [];
    mount("simple");
    await press("Ir a Motores");
    expect(navigate).toHaveBeenCalledWith("engine-studio");
    expect(screen.getByText(/Los de Basalt y Strata, todavía no/)).toBeTruthy();
  });
});

describe("en marcha", () => {
  it("dice qué medida y qué vuelta, y al acabar enseña el resultado", async () => {
    status = { running: RUNNING, last: null };
    supervisor = supervisorStatus({ state: "ready", active: true, profileId: SPEED_TEST_RUN_ID });
    mount("simple");
    const progress = await screen.findByRole<HTMLProgressElement>("progressbar");
    expect(screen.getByRole("status").textContent).toBe("Probando «Mi modelo». Segunda medida: vuelta 3 de 5…");
    expect([progress.value, progress.max]).toEqual([12, 16]);
    status = { running: null, last: COMPLETED };
    supervisor = STOPPED;
    results = [B_WINS];
    expect(await screen.findByText(/Prueba de «Mi modelo» terminada/, undefined, SLOW)).toBeTruthy();
    expect(within(await results_()).getAllByRole("listitem")).toHaveLength(1);
  });

  it("cancelar lo pide una vez y dice que no se ha guardado nada", async () => {
    status = { running: RUNNING, last: null };
    mount("simple");
    await press("Cancelar la prueba");
    expect(await screen.findByText(/Cancelando y parando el motor/)).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Cancelar la prueba" }).disabled).toBe(true);
    status = golden.status.cancelled as unknown as SpeedTestStatusDto;
    expect(await screen.findByText(/Prueba cancelada\. El motor está parado/, undefined, SLOW)).toBeTruthy();
    expect(calls("speed_test_cancel")).toHaveLength(1);
  });

  it("si falla, dice el motivo; si no se pudo guardar, enseña la cifra igual", async () => {
    status = golden.status.failed as unknown as SpeedTestStatusDto;
    const { unmount } = mount("simple");
    expect((await screen.findByRole("alert")).textContent).toBe(
      "La prueba de «Mi modelo» no ha terminado. El motor se detuvo desde otra pantalla antes de acabar.",
    );
    unmount();
    status = {
      running: null,
      last: { ...COMPLETED, saved: false, message: { code: "speedTest.error.storeUnavailable", params: {} } },
    };
    mount("simple");
    expect((await screen.findByRole("alert")).textContent).toContain("no se ha podido guardar");
    const list = await results_();
    expect(list.textContent).toContain("Escribe a 20");
    expect(within(list).queryByRole("button", { name: "Borrar resultado" })).toBeNull();
  });
});

describe("resultados", () => {
  it("mediana, variabilidad y quién gana; aparte de la velocidad habitual", async () => {
    results = [B_WINS, TIE, WARM];
    mount("simple");
    const list = await results_();
    expect(list.textContent).toContain("no cambian la velocidad habitual de tus modelos ni lo que recomienda");
    const [wins, tie, warm] = within(list).getAllByRole("listitem");
    expect(wins!.textContent).toContain("Escribe a 20 (± 2 %)Lee a 300 (± 0 %)");
    expect(wins!.textContent).toContain("Escribe a 55 (± 0,7 %)");
    expect(wins!.textContent).toContain("Gana «El reparto que elige el motor»: escribe un 172 % más rápido.");
    expect(tie!.textContent).toContain("No hay una diferencia clara");
    expect(within(tie!).queryByRole("button", { name: /más rápido/ })).toBeNull();
    expect(warm!.textContent).toContain("La lectura no se midió");
    expect(within(list).queryByText("Detalles de la prueba")).toBeNull();
  });

  it("si las vueltas no se parecen, avisa", async () => {
    const shaky = structuredClone(WARM);
    shaky.figuresA.write.variationPercent = 14.2;
    results = [shaky];
    mount("simple");
    expect((await results_()).textContent).toContain("Las vueltas salieron muy distintas");
  });

  it("en Avanzado, todo lo que se guardó de la prueba", async () => {
    results = [B_WINS];
    mount("advanced");
    const text = (await results_()).textContent ?? "";
    for (const part of [
      "llama.cpp 1.2.0 (b13368-0abc123)",
      "NVIDIA GeForce RTX 3060",
      "controlador 999.99",
      "gpt-oss-20b-MXFP4.gguf · MXFP4",
      "Todos en la memoria (RAM)",
      "todo en automático",
      "32.768 tokens",
      "fría: leyó el texto entero en cada vuelta",
      "20 · 20,4 · 20,8 · 20,2 · 20,6",
      "--model D:\\modelos\\m.gguf",
    ])
      expect(text).toContain(part);
  });

  it("nada se guarda sin pedirlo, y al pedirlo solo cambian los ajustes", async () => {
    results = [B_WINS];
    mount("simple");
    await screen.findByRole("button", { name: "Usar el más rápido en «gpt-oss con una capa»" });
    expect(calls("llama_profiles_update")).toHaveLength(0);
    await press("Usar el más rápido en «gpt-oss con una capa»");
    expect(await screen.findByText("Ya está guardado en «gpt-oss con una capa».")).toBeTruthy();
    const { tuning: _before, ...rest } = MINE;
    expect(calls("llama_profiles_update")).toEqual([{ profile: rest }]);
    expect(calls("llama_profiles_create")).toHaveLength(0);
  });

  it("si el perfil ya cambió, no lo pisa: solo ofrece uno nuevo", async () => {
    profiles = [{ ...MINE, tuning: { gpuLayers: 12 } }];
    results = [B_WINS];
    mount("simple");
    await press("Guardarlo como configuración nueva");
    expect(screen.queryByRole("button", { name: /^Usar el más rápido/ })).toBeNull();
    await waitFor(() => expect(calls("llama_profiles_create")).toHaveLength(1));
    expect(calls("llama_profiles_create")[0]).toMatchObject({
      profile: { id: "", name: "gpt-oss con una capa (más rápido)", port: 8080 },
    });
    expect(calls("llama_profiles_update")).toHaveLength(0);
  });

  it("si el perfil ya no existe o usa otro modelo, no ofrece guardar", async () => {
    profiles = [{ ...MINE, modelPath: "D:\\m\\otro.gguf" }];
    results = [B_WINS];
    mount("simple");
    expect((await results_()).textContent).toContain("ya no existe o usa otro modelo");
    expect(screen.queryByRole("button", { name: /más rápido|configuración nueva/ })).toBeNull();
  });

  it("si cambia algo más que el reparto, avisa antes de guardarlo", async () => {
    const other = structuredClone(B_WINS);
    other.b!.contextTokens = 4096;
    results = [other];
    mount("simple");
    expect((await results_()).textContent).toContain("No solo cambia el reparto");
  });

  it("borrar pide confirmación", async () => {
    results = [WARM];
    mount("simple");
    await press("Borrar resultado");
    expect(calls("speed_test_delete")).toHaveLength(0);
    await press("Sí, borrarlo");
    await waitFor(() => expect(screen.queryByRole("region", { name: "Resultados de las pruebas" })).toBeNull());
    expect(calls("speed_test_delete")).toEqual([{ id: WARM.id }]);
  });
});

describe("textos", () => {
  const withoutToken = (text: string) => text.replace(/tokens?/gi, "");

  it.each(["es", "en"] as const)("Sencillo sin jerga (%s)", async (language) => {
    results = RESULTS;
    mount("simple", language);
    await screen.findByRole("region", { name: language === "es" ? "Resultados de las pruebas" : "Test results" });
    const seen = [document.body.textContent ?? ""];
    cleanup();
    status = { running: RUNNING, last: null };
    mount("simple", language);
    await screen.findByRole("progressbar");
    seen.push(document.body.textContent ?? "");
    for (const text of seen) {
      for (const jargon of language === "es" ? [T2_SIMPLE_JARGON, CHAT_JARGON] : [CHAT_JARGON_EN]) {
        expect(jargon.exec(withoutToken(text))).toBeNull();
      }
    }
  });

  it("en inglés no queda español, tampoco en Avanzado", async () => {
    results = RESULTS;
    mount("advanced", "en");
    await screen.findByRole("region", { name: "Test results" });
    await act(async () => {
      fireEvent.change(screen.getByRole("combobox", { name: "Compare it with" }), { target: { value: "other" } });
    });
    expect(spanishBits(frontText({ profiles, results }))).toEqual([]);
  });
});
