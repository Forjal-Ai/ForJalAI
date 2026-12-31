/**
 * El asistente «Configurar y arrancar» con llama.cpp (T6, fase 5b): el mismo
 * que con Strata y Basalt, con sus tres pasos. Inventario: el golden de Rust;
 * ningún motor se lanza (puente guionizado).
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));

import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import catalogGolden from "../../../lib/__tests__/fixtures/model_catalog.golden.json";
import inventoryGolden from "../../../lib/__tests__/fixtures/model_inventory.golden.json";
import strataCatalogGolden from "../../../lib/__tests__/fixtures/strata_model_catalog.golden.json";
import strataScanGolden from "../../../lib/__tests__/fixtures/strata_models_scan_real.golden.json";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { GuidedSetup } from "../guided/GuidedSetup";

const EXE = "C:\\ficticio\\engines\\llama-cpp\\1.2.0\\llama-server.exe";
const installation = (engineId: string, version: string, exePath: string) => ({
  id: `app-${engineId}`,
  engineId,
  exePath,
  version,
  versionBasis: "known",
  platform: "windows",
  verification: "exeExists",
  compatibility: "supported",
  source: "appInstallation",
});
const STOPPED = supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });

let inventory: typeof inventoryGolden;
let profiles: unknown[];
let startError: unknown;
const llama = () => inventory.models.filter((model) => model.engine === "llama-cpp");
const saved = (id: string, name: string, updatedAtMs: number, exePath = EXE) => ({
  schemaVersion: 1,
  createdAtMs: 1,
  updatedAtMs,
  origin: "app",
  profile: {
    id,
    name,
    exePath,
    modelPath: llama()[0]!.path,
    port: 8080,
    tuning: { maxContext: 32768, vramReserveMib: 512 },
  },
});
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  inventory = structuredClone(inventoryGolden);
  profiles = [];
  startError = null;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "supervisor_status":
        return STOPPED;
      case "engine_installations_scan":
        return {
          installations: [
            installation("llama-cpp", "1.2.0", EXE),
            installation("strata", "0.2.34", "C:\\ficticio\\engines\\strata\\0.2.34\\bin\\strata.cmd"),
          ],
          warnings: [],
          scannedAtMs: 1,
          truncated: false,
        };
      case "model_inventory":
        return inventory;
      case "model_catalog":
        return catalogGolden;
      case "strata_models_scan":
        return strataScanGolden;
      case "strata_model_catalog":
        return strataCatalogGolden;
      case "strata_model_download_status":
        return { inProgress: false, installationId: null, family: null, model: null, startedAtMs: null, progress: null };
      case "llama_profiles_list":
        return profiles;
      case "llama_profiles_create": {
        const envelope = {
          schemaVersion: 1,
          createdAtMs: 5,
          updatedAtMs: 5,
          profile: { ...(args!.profile as object), id: "llama_nuevo" },
        };
        profiles = [{ ...envelope, origin: "app" }];
        return envelope;
      }
      case "llama_service_start":
        if (startError !== null) throw startError;
        return STOPPED;
      default:
        throw new Error(`sin guion: ${command}`);
    }
  });
});
afterEach(cleanup);

function mount(engine: string, userMode = "simple", language = "es") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language, userMode }));
  return render(tree(engine));
}
function tree(engine: string) {
  return (
    <PreferencesProvider>
      <I18nProvider>
        <SupervisorStatusProvider>
          <GuidedSetup engine={engine} onOpenModels={() => undefined} />
        </SupervisorStatusProvider>
      </I18nProvider>
    </PreferencesProvider>
  );
}
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const buttons = () => screen.getAllByRole("button").map((button) => button.textContent);

/** Pasa del paso 1 al 2, con el motor de arriba ya elegido. */
async function toModels(next = "Continuar") {
  await waitFor(() => expect(screen.getByRole<HTMLInputElement>("radio").checked).toBe(true));
  press(next);
  await waitFor(() => expect(screen.getAllByRole("radio")).toHaveLength(llama().length));
}
/** Hasta el paso 3 con el primer modelo. */
async function toReview() {
  await toModels();
  fireEvent.click(screen.getAllByRole("radio")[0]!);
  press("Continuar");
}

describe("llama.cpp en el asistente", () => {
  it("el paso 1 es el mismo que con Strata, y parte del motor de arriba", async () => {
    const seen: unknown[] = [];
    for (const [engine, option] of [
      ["llama-cpp", "llama.cpp 1.2.0"],
      ["strata", "Strata 0.2.34"],
    ] as const) {
      const { unmount } = mount(engine);
      const chosen = await screen.findByRole<HTMLInputElement>("radio", { name: option });
      await waitFor(() => expect(chosen.checked).toBe(true));
      seen.push({
        steps: within(screen.getByRole("list", { name: "Progreso de la configuración" }))
          .getAllByRole("listitem")
          .map((item) => item.textContent),
        badge: screen.getByText("Paso 1 de 3").textContent,
        options: screen.getAllByRole("radio").length,
        buttons: buttons(),
      });
      unmount();
    }
    expect(seen[0]).toEqual(seen[1]);
    expect(seen[0]).toMatchObject({ steps: ["1. Motor", "2. Modelo", "3. Revisar y arrancar"] });
  });

  it("el paso 2 también es el mismo que con Strata, con la lista para descargar cerrada y abierta", async () => {
    const seen: unknown[] = [];
    for (const engine of ["llama-cpp", "strata"]) {
      const { unmount } = mount(engine);
      await waitFor(() => expect(screen.getByRole<HTMLInputElement>("radio").checked).toBe(true));
      press("Continuar");
      const list = await screen.findByRole("group", { name: "Modelos que ya tienes" });
      const first = within(list).getAllByRole("radio")[0]!.closest("label")!;
      await waitFor(() => expect(first.textContent).toMatch(/ · [\d,]+ GB.*(Cabe en tu equipo|No cabe)/));
      const closed = buttons();
      press("Descargar otro modelo…");
      await screen.findByRole("group", { name: "Modelos para descargar que caben en este equipo" });
      await waitFor(() => expect(document.querySelector(".law-guided__catalog-row")).not.toBeNull());
      const row = document.querySelector(".law-guided__catalog-row")!;
      expect(row.textContent).toMatch(/Descarga: [\d,]+ GB.*Descargar…$/);
      seen.push({ closed, open: [...new Set(buttons())] });
      unmount();
    }
    expect(seen[0]).toEqual(seen[1]);
  });

  it("si se cambia de motor arriba a mitad, vuelve al paso 1 con el nuevo", async () => {
    const { rerender } = mount("llama-cpp");
    await toModels();
    rerender(tree("strata"));
    expect(await screen.findByText("Paso 1 de 3")).toBeTruthy();
    expect(screen.getByRole<HTMLInputElement>("radio", { name: "Strata 0.2.34" }).checked).toBe(true);
  });

  it("elige un modelo, lo revisa, crea el perfil propuesto y lo arranca", async () => {
    mount("llama-cpp");
    await toModels();
    // Solo los de llama.cpp; sin elegir no se continúa.
    expect(screen.queryByText(/Gemma/)).toBeNull();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Continuar" }).disabled).toBe(true);
    fireEvent.click(screen.getAllByRole("radio")[0]!);
    press("Continuar");
    expect(screen.getByText("Paso 3 de 3")).toBeTruthy();
    expect(screen.queryByRole("combobox")).toBeNull();
    press("Crear y arrancar");
    await waitFor(() => expect(calls("llama_service_start")).toEqual([{ profileId: "llama_nuevo" }]));
    expect(calls("llama_profiles_create")).toEqual([
      {
        profile: {
          id: "",
          name: "llama.cpp 1.2.0 · MiniCPM5 2B Q4_K_M",
          exePath: EXE,
          modelPath: llama()[0]!.path,
          port: 8080,
          tuning: { maxContext: llama()[0]!.candidate!.contextTokens },
        },
      },
    ]);
  });

  it("si ya hay configuraciones parte de la más reciente, sin tocarla ni crear otra", async () => {
    profiles = [
      saved("vieja", "La vieja", 1),
      saved("mia", "La mía", 9),
      // De otra instalación: no es la elegida en el paso 1.
      saved("ajena", "Ajena", 99, "D:\\otra\\llama-server.exe"),
    ];
    mount("llama-cpp");
    await toReview();
    const setup = screen.getByRole<HTMLSelectElement>("combobox", { name: "Con qué configuración" });
    expect([...setup.options].map((option) => option.text)).toEqual(["La mía", "La vieja", "La que propone ForJalAI"]);
    expect(setup.selectedOptions[0]!.text).toBe("La mía");
    press("Arrancar");
    await waitFor(() => expect(calls("llama_service_start")).toEqual([{ profileId: "mia" }]));
    expect(calls("llama_profiles_create")).toEqual([]);
  });

  it("aun con una guardada se puede pedir la propuesta", async () => {
    profiles = [saved("mia", "La mía", 9)];
    mount("llama-cpp");
    await toReview();
    fireEvent.change(screen.getByRole("combobox", { name: "Con qué configuración" }), { target: { value: "" } });
    press("Crear y arrancar");
    await waitFor(() => expect(calls("llama_service_start")).toEqual([{ profileId: "llama_nuevo" }]));
  });

  it("en avanzado se cambian nombre, contexto y puerto", async () => {
    mount("llama-cpp", "advanced");
    await toReview();
    fireEvent.change(screen.getByRole("textbox", { name: "Nombre del perfil" }), { target: { value: "Otro" } });
    fireEvent.change(screen.getByRole("textbox", { name: /^Contexto/ }), { target: { value: "16384" } });
    fireEvent.change(screen.getByRole("textbox", { name: /^Puerto/ }), { target: { value: "8090" } });
    press("Crear y arrancar");
    await waitFor(() => expect(calls("llama_profiles_create")).toHaveLength(1));
    expect(calls("llama_profiles_create")[0]).toMatchObject({
      profile: { name: "Otro", port: 8090, tuning: { maxContext: 16384 } },
    });
  });

  it("de un archivo que no reconoce dice qué hacer y no sigue a ciegas", async () => {
    mount("llama-cpp");
    await toModels();
    fireEvent.click(screen.getAllByRole("radio")[1]!);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Continuar" }).disabled).toBe(true);
    expect(screen.getByRole("alert").textContent).toContain("crea un perfil con este archivo");
  });

  it("dos modelos que se llaman igual se distinguen también en Sencillo", async () => {
    const twin = structuredClone(llama()[0]!);
    twin.key += "-2";
    twin.path = twin.path.replace(".gguf", "-2.gguf");
    twin.identification.label = "MiniCPM5 2B Q8_0";
    inventory.models.push(twin);
    mount("llama-cpp");
    await toModels();
    expect(screen.getByLabelText(/MiniCPM5 2B Q4_K_M/)).toBeTruthy();
    expect(screen.getByLabelText(/MiniCPM5 2B Q8_0/)).toBeTruthy();
  });

  it("uno que claramente no cabe no se ofrece en Sencillo", async () => {
    llama()[0]!.fit!.verdict = "doesNotFit";
    mount("llama-cpp");
    await toReview();
    expect(screen.getByRole("alert").textContent).toContain("claramente no cabe");
    expect(screen.queryByRole("button", { name: /arrancar/i })).toBeNull();
  });

  it("sin modelos abre la lista para descargar, solo con los de llama.cpp", async () => {
    inventory.models = inventory.models.filter((model) => model.engine !== "llama-cpp");
    mount("llama-cpp");
    await waitFor(() => expect(screen.getByRole<HTMLInputElement>("radio").checked).toBe(true));
    press("Continuar");
    await screen.findByText(/No encontramos ningún modelo para llama.cpp/);
    const list = await screen.findByRole("group", { name: "Modelos para descargar que caben en este equipo" });
    await waitFor(() => expect(within(list).queryByRole("status")).toBeNull());
    const offered = catalogGolden.rows.filter(
      (row) => row.candidate.action.kind === "ggufModel" && row.start !== null && !row.candidate.present,
    );
    expect(within(list).queryAllByRole("button", { name: "Descargar…" })).toHaveLength(offered.length);
  });

  it("en inglés no queda español en ningún paso", async () => {
    profiles = [saved("mia", "Mine", 9)];
    mount("llama-cpp", "advanced", "en");
    const clean = () => expect(spanishBits(frontText(document.body))).toEqual([]);
    await toModels("Continue");
    clean();
    fireEvent.click(screen.getAllByRole("radio")[0]!);
    press("Continue");
    clean();
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "" } });
    clean();
  });
});
