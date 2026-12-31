/**
 * llama.cpp en la pestaña «Perfiles» (T7, fase 2a): crear uno con dos archivos
 * del disco, lo que dice su cabecera, los ajustes de ese modelo y arrancarlo.
 */
import { useState } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, openMock } = vi.hoisted(() => ({ invokeMock: vi.fn(), openMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: openMock }));

import { I18nProvider } from "../../../i18n/I18nProvider";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import checkGolden from "../../../lib/__tests__/fixtures/llama_profile_check.golden.json";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { KeptStateProvider } from "../../../lib/keptState";
import type { LlamaProfileDto, LlamaProfileEnvelopeDto } from "../../../lib/llamaService";
import { PreferencesProvider } from "../../../lib/preferences";
import type { Listed } from "../../../lib/profiles";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { SpeedTestProvider } from "../../performance/SpeedTestProvider";
import { EngineProfiles } from "../EngineProfiles";

const EXE = "C:\\llama\\llama-server.exe";
const MODEL = "D:\\modelos\\Qwen3-Q4_K_M.gguf";
const STOPPED = {
  state: "stopped",
  generation: 0,
  active: false,
  pid: null,
  profileId: null,
  exitCode: null,
  uptimeMs: null,
  lastError: null,
  diagnostics: { startsAccepted: 0, stops: 0, restarts: 0, timesReady: 0, unexpectedEnds: 0 },
};

let profiles: Listed<LlamaProfileEnvelopeDto>[];
let check: () => unknown;
/** Lo que devuelve la búsqueda de instalaciones. */
let installed: unknown[];

const stored = (profile: LlamaProfileDto): Listed<LlamaProfileEnvelopeDto> => ({
  schemaVersion: 1,
  createdAtMs: 1,
  updatedAtMs: 1,
  profile,
  origin: "external",
});

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  profiles = [];
  installed = [];
  check = () => checkGolden.ok;
  openMock.mockReset();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "profiles_list":
      case "strata_profiles_list":
        return [];
      case "engine_installations_scan":
        return { installations: installed, warnings: [], scannedAtMs: 1, truncated: false };
      case "llama_profiles_list":
        return profiles;
      case "llama_profiles_create":
      case "llama_profiles_update": {
        const profile = args?.profile as LlamaProfileDto;
        const saved = stored({ ...profile, id: profile.id || "llama_nuevo" });
        profiles = [...profiles.filter((item) => item.profile.id !== saved.profile.id), saved];
        return saved;
      }
      case "llama_profiles_delete":
        profiles = profiles.filter((item) => item.profile.id !== args?.id);
        return null;
      case "llama_profile_check":
        return args?.modelPath === "" ? checkGolden.nothing : check();
      case "supervisor_status":
        return STOPPED;
      case "speed_test_status":
        return { running: null, last: null };
      default:
        throw new Error(`sin guion: ${command}`);
    }
  });
});
afterEach(cleanup);

const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const field = (name: string | RegExp) => screen.findByRole<HTMLInputElement>("textbox", { name });

/** Los perfiles, en una página que se puede cerrar y volver a abrir. */
function Page() {
  const [open, setOpen] = useState(true);
  return (
    <>
      <button type="button" onClick={() => setOpen(!open)}>
        toggle page
      </button>
      {open && <EngineProfiles engine="llama-cpp" />}
    </>
  );
}

function mount(language = "es") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language, userMode: "advanced" }));
  return render(
    <PreferencesProvider>
      <I18nProvider>
        <EngineStatusProvider>
          <SupervisorStatusProvider>
            <SpeedTestProvider>
              <KeptStateProvider>
                <Page />
              </KeptStateProvider>
            </SpeedTestProvider>
          </SupervisorStatusProvider>
        </EngineStatusProvider>
      </I18nProvider>
    </PreferencesProvider>,
  );
}

describe("perfiles de llama.cpp", () => {
  it("se crea eligiendo del disco el motor y el modelo, y dice qué modelo es", async () => {
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Nuevo perfil" }));
    await field("Servidor de llama.cpp (llama-server.exe)");
    expect(screen.getByText("Elige un modelo y aquí verás lo que se puede ajustar.")).toBeTruthy();
    openMock.mockResolvedValueOnce(EXE).mockResolvedValueOnce(MODEL);
    const browse = screen.getAllByRole("button", { name: /Buscar/ });
    fireEvent.click(browse[0]!);
    await waitFor(() => expect(screen.getByDisplayValue(EXE)).toBeTruthy());
    fireEvent.click(browse[1]!);
    await waitFor(() => expect(screen.getByDisplayValue(MODEL)).toBeTruthy());
    expect(openMock.mock.calls.map(([options]) => options.filters[0].extensions)).toEqual([["exe"], ["gguf"]]);
    expect(
      await screen.findByText(/Modelo de prueba · .* · hasta 40\.960 tokens de contexto · 128 expertos/),
    ).toBeTruthy();
    fireEvent.change(screen.getByRole("combobox", { name: /^Dónde viven los expertos/ }), {
      target: { value: "allRam" },
    });
    press("Crear");
    await waitFor(() => expect(calls("llama_profiles_create")).toHaveLength(1));
    expect(calls("llama_profiles_create")[0]).toEqual({
      profile: {
        id: "",
        // Sin nombre: el del archivo.
        name: "Qwen3-Q4_K_M",
        exePath: EXE,
        modelPath: MODEL,
        port: 8080,
        tuning: { moeStore: "allRam" },
      },
    });
    press("Volver a los perfiles");
    const own = screen.getByRole("region", { name: "Externos" });
    expect(await within(own).findByRole("button", { name: /Qwen3-Q4_K_M.*contexto automático · llama\.cpp/ })).toBeTruthy();
  });

  it("uno nuevo propone el motor que instaló ForJalAI, no el de otro perfil", async () => {
    const exe = "C:\\app\\engines\\llama-cpp\\1.2.0\\bin\\llama-server.exe";
    installed = [
      {
        id: "inst-llama",
        engineId: "llama-cpp",
        exePath: exe,
        version: "1.2.0",
        versionBasis: "known",
        platform: "windows",
        verification: "exeExists",
        compatibility: "unknown",
        source: "appInstallation",
      },
    ];
    profiles = [stored({ id: "llama_a", name: "A", exePath: EXE, modelPath: MODEL, port: 8080 })];
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Nuevo perfil" }));
    expect((await field("Servidor de llama.cpp (llama-server.exe)")).value).toBe(exe);
  });

  it("cada campo dice qué falla y un puerto del sistema no se guarda", async () => {
    check = () => checkGolden.wrongFiles;
    profiles = [stored({ id: "llama_a", name: "A", exePath: "C:\\otro.exe", modelPath: MODEL, port: 8080 })];
    mount();
    fireEvent.click(await screen.findByRole("button", { name: /Qwen3-Q4_K_M/ }));
    press("Editar…");
    await field(/^Modelo \(\.gguf\)/);
    expect((await screen.findAllByText(/tiene que ser el archivo «llama-server\.exe»/)).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/no es un modelo GGUF o está dañado/).length).toBeGreaterThan(0);
    fireEvent.change(await field(/^Puerto/), { target: { value: "80" } });
    press("Guardar");
    expect(await screen.findByText(/Puerto .*: Entre 1024 y 65535\./)).toBeTruthy();
    expect(calls("llama_profiles_update")).toEqual([]);
  });

  it("avisa si los ajustes dejan la tarjeta casi vacía y la RAM casi llena, y deja guardar", async () => {
    check = () => checkGolden.idleCard;
    profiles = [stored({ id: "llama_a", name: "A", exePath: EXE, modelPath: MODEL, port: 8080 })];
    mount();
    fireEvent.click(await screen.findByRole("button", { name: /Qwen3-Q4_K_M/ }));
    press("Editar…");
    const notice = await screen.findByText(/la tarjeta queda casi vacía/);
    expect(notice.textContent).toContain("unos 0,6 de sus 12,9 GB");
    expect(notice.textContent).toContain("unos 11,9 de 17,0 GB");
    fireEvent.change(await field(/^Nombre/), { target: { value: "B" } });
    press("Guardar");
    await waitFor(() => expect(calls("llama_profiles_update")).toHaveLength(1));
    // Con otros ajustes el aviso se va.
    check = () => checkGolden.ok;
    fireEvent.change(screen.getByRole("combobox", { name: /^Dónde viven los expertos/ }), { target: { value: "allRam" } });
    await waitFor(() => expect(screen.queryByText(/la tarjeta queda casi vacía/)).toBeNull());
  });

  it("«Iniciar…» arranca con su propio comando y solo con el identificador", async () => {
    profiles = [stored({ id: "llama_a", name: "A", exePath: EXE, modelPath: MODEL, port: 8080 })];
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) =>
      command === "llama_service_start"
        ? { ...STOPPED, state: "starting", active: true, generation: 1, pid: 7, profileId: "llama_a" }
        : base(command, args),
    );
    mount();
    fireEvent.click(await screen.findByRole("button", { name: /Qwen3-Q4_K_M/ }));
    expect(await screen.findByText("Los perfiles de llama.cpp se comprueban al arrancar.")).toBeTruthy();
    press("Iniciar…");
    press("Sí, iniciar");
    await waitFor(() => expect(calls("llama_service_start")).toEqual([{ profileId: "llama_a" }]));
    expect(calls("supervisor_start")).toEqual([]);
  });

  it("«Proponer reparto…» de la lista abre el perfil en esa parte, sin calcular nada", async () => {
    profiles = [stored({ id: "llama_a", name: "A", exePath: EXE, modelPath: MODEL, port: 8080 })];
    mount();
    fireEvent.click(await screen.findByRole("button", { name: /Qwen3-Q4_K_M/ }));
    press("Proponer reparto…");
    const panel = await screen.findByRole("region", { name: "Reparto entre la tarjeta y la RAM" });
    await waitFor(() => expect(document.activeElement).toBe(panel));
    expect(calls("llama_split_propose")).toEqual([]);
    // Escribir después no devuelve la vista al panel.
    const name = await field(/^Nombre/);
    name.focus();
    fireEvent.change(name, { target: { value: "Otro" } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(document.activeElement).toBe(name);
  });

  it("al volver de otra sección sigue el perfil abierto, con lo escrito sin guardar", async () => {
    profiles = [
      stored({ id: "llama_a", name: "A", exePath: EXE, modelPath: MODEL, port: 8080 }),
      stored({ id: "llama_b", name: "B", exePath: EXE, modelPath: "D:\\m\\otro.gguf", port: 8080 }),
    ];
    mount();
    fireEvent.click(await screen.findByRole("button", { name: /Qwen3-Q4_K_M/ }));
    press("Editar…");
    fireEvent.change(await field(/^Nombre/), { target: { value: "A medias" } });
    press("toggle page");
    expect(screen.queryByRole("textbox")).toBeNull();
    press("toggle page");
    expect((await field(/^Nombre/)).value).toBe("A medias");
    expect(screen.getByText("Sin guardar")).toBeTruthy();
    // Sigue siendo el mismo perfil: guardar lo cambia, no crea otro.
    press("Guardar");
    await waitFor(() => expect(calls("llama_profiles_update")).toHaveLength(1));
    expect(calls("llama_profiles_update")[0]).toMatchObject({ profile: { id: "llama_a", name: "A medias" } });
  });

  it("en inglés no queda español", async () => {
    mount("en");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    fireEvent.change(await field("Model (.gguf)"), { target: { value: MODEL } });
    await screen.findByText(/128 experts/);
    expect(spanishBits(frontText(checkGolden))).toEqual([]);
  });
});
