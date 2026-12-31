/**
 * T5 (fase 2) — Model Studio «Mis modelos» y Ajustes → Almacenamiento, de
 * extremo a extremo con el transporte guionizado y el inventario REAL que
 * serializa Rust (`model_inventory.golden.json`), en español y en inglés.
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, openMock } = vi.hoisted(() => ({ invokeMock: vi.fn(), openMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: openMock }));

import inventoryGolden from "../../../lib/__tests__/fixtures/model_inventory.golden.json";
import actionsGolden from "../../../lib/__tests__/fixtures/model_studio_actions.golden.json";
import suggestGolden from "../../../lib/__tests__/fixtures/guided_setup_suggest.golden.json";
import dependenciesGolden from "../../../lib/__tests__/fixtures/engine_installation_dependencies.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { DownloadsProvider } from "../../downloads/DownloadsProvider";
import type { SupervisorStatusDto } from "../../../lib/supervisor";
import type { ModelFoldersDto, ModelInventoryDto } from "../../../lib/modelInventory";
import { SettingsPage } from "../../settings/SettingsPage";
import { MODEL_SCAN_DEFAULT_LIMITS } from "../limits";
import { ModelStudio } from "../ModelStudio";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const EXE = (suggestGolden as { installation: { exePath: string } }).installation.exePath;
const GEMMA_PATH = "C:\\Datos\\ForJalAI\\models\\basalt\\Gemma-4-12B-it-F8\\Gemma-4-12B-it-F8.basalt";
const MINE_PATH = "D:\\IA\\mi-modelo.basalt";

let inventory: ModelInventoryDto;
let folders: ModelFoldersDto;
let currentStatus: SupervisorStatusDto;
let calls: { command: string; args: Record<string, unknown> | undefined }[];

function callsOf(command: string) {
  return calls.filter((call) => call.command === command).map((call) => call.args);
}

function script(): void {
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    calls.push({ command, args });
    switch (command) {
      case "model_inventory":
        return inventory;
      case "model_folders_list":
        return folders;
      case "model_folders_add":
        folders = {
          ...folders,
          folders: [...folders.folders, { path: args?.path as string, status: "ok", reason: null }],
        };
        return folders;
      case "model_folders_remove":
        folders = { ...folders, folders: folders.folders.filter((f) => f.path !== args?.path) };
        return folders;
      case "model_set_hidden":
        return folders;
      case "model_delete":
        return (actionsGolden as { delete: unknown }).delete;
      // «Empezar con este» (recorrido de T2, con el motor ya instalado).
      case "supervisor_status":
        return currentStatus;
      case "engine_installations_scan":
        return {
          installations: [
            {
              id: "inst-app",
              engineId: "basalt",
              exePath: EXE,
              version: "0.7.2",
              versionBasis: "known",
              platform: "windows",
              verification: "exeExists",
              compatibility: "unknown",
              source: "appInstallation",
            },
          ],
          warnings: [],
          scannedAtMs: 1_700_000_000_000,
          truncated: false,
        };
      case "engine_installation_dependencies":
        return dependenciesGolden;
      case "guided_setup_suggest":
        return suggestGolden;
      case "profiles_list":
        return [];
      case "guided_setup_confirm":
        return {
          schemaVersion: 1,
          createdAtMs: 1,
          updatedAtMs: 1,
          profile: { ...(args?.profile as object), id: "perfil-t5" },
        };
      case "supervisor_start":
        currentStatus = supervisorStatus({ state: "ready", active: true, profileId: "perfil-t5", pid: 7 });
        return currentStatus;
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
}

function preferences(language: "es" | "en", userMode: "simple" | "advanced" = "simple") {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language }),
  );
}

function renderStudio(language: "es" | "en" = "es", userMode: "simple" | "advanced" = "simple") {
  preferences(language, userMode);
  const navigate = vi.fn();
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <SupervisorStatusProvider>
            <DownloadsProvider>
              <ModelStudio navigate={navigate} />
            </DownloadsProvider>
          </SupervisorStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  return navigate;
}

/** La tarjeta de un modelo por su título. */
function card(title: string): HTMLElement {
  const heading = screen.getByRole("heading", { name: title });
  return heading.closest(".law-model") as HTMLElement;
}

beforeEach(() => {
  localStorage.clear();
  invokeMock.mockReset();
  openMock.mockReset();
  inventory = structuredClone(inventoryGolden) as unknown as ModelInventoryDto;
  folders = structuredClone(inventory.folders);
  currentStatus = supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });
  calls = [];
  script();
});

afterEach(() => cleanup());

describe("Mis modelos (español, Sencillo)", () => {
  it("enseña cada modelo del inventario real sin jerga y con su estado", async () => {
    renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    expect(screen.getByRole("tab", { name: "Mis modelos" }).getAttribute("aria-selected")).toBe("true");
    // Sencillo: el nombre del modelo, no la etiqueta técnica.
    expect(screen.queryByRole("heading", { name: "Gemma 4 12B F8" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Qwen3.8 Flash-Next" })).toBeTruthy();
    const gemma = within(card("Gemma 4 12B"));
    expect(gemma.getByText("Cabe en este equipo")).toBeTruthy();
    expect(gemma.getByText("Al día")).toBeTruthy();
    expect(gemma.getByText(/Descargado por la app/)).toBeTruthy();
    expect(gemma.getByText("Lo usa: Perfil diario")).toBeTruthy();
    const mine = within(card("mi-modelo.basalt"));
    expect(mine.getByText("Sin identificar")).toBeTruthy();
    expect(mine.getByRole("button", { name: "Configurarlo con el asistente" })).toBeTruthy();
    expect(screen.getByText("La búsqueda llegó a sus límites: puede que falte algún modelo.")).toBeTruthy();
    const mini = within(card("MiniCPM5 2B"));
    expect(mini.getByText("llama.cpp")).toBeTruthy();
    expect(mini.getByRole("button", { name: "Empezar con este" })).toBeTruthy();
    // El nombre de un archivo del usuario no es jerga de la app.
    const text = (document.body.textContent ?? "").replace("otro.gguf", "");
    expect(text).not.toMatch(T2_SIMPLE_JARGON);
    expect(text).not.toMatch(/modelStudio\.|modelFolders\.|recommender\./);
  });

  it("solo se puede borrar lo descargado por la app y solo se quita de la lista lo de tus carpetas", async () => {
    renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    expect(screen.getAllByRole("button", { name: "Borrar del disco…" })).toHaveLength(2);
    for (const title of ["Gemma 4 12B", "MiniCPM5 2B"]) {
      expect(within(card(title)).getByRole("button", { name: "Borrar del disco…" })).toBeTruthy();
    }
    expect(screen.getAllByRole("button", { name: "Quitar de la lista" })).toHaveLength(3);
    expect(within(card("Gemma 4 12B")).queryByRole("button", { name: "Quitar de la lista" })).toBeNull();
    const qwen = within(card("Qwen4 35B A3B"));
    expect(qwen.getByText("Hay una versión más nueva")).toBeTruthy();
    expect(qwen.getByRole("button", { name: "Descargar la versión publicada" })).toBeTruthy();
  });

  it("borrar pide confirmación con el espacio, que no se puede deshacer y los perfiles (marcados)", async () => {
    renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    fireEvent.click(within(card("Gemma 4 12B")).getByRole("button", { name: "Borrar del disco…" }));
    const confirm = within(screen.getByRole("group", { name: "¿Borrar Gemma 4 12B?" }));
    expect(confirm.getByText(/se liberarán .+ GB\. No se puede deshacer/)).toBeTruthy();
    expect(confirm.getByText("Lo usan estos perfiles: Perfil diario.")).toBeTruthy();
    const box = confirm.getByRole("checkbox") as HTMLInputElement;
    expect(box.checked).toBe(true);
    expect(callsOf("model_delete")).toEqual([]);
    fireEvent.click(confirm.getByRole("button", { name: "Borrar del disco" }));
    await screen.findByText(/se borró\. Se liberaron/);
    expect(callsOf("model_delete")).toEqual([{ packId: "Gemma-4-12B-it-F8", removeProfiles: true }]);
    expect(screen.getByText("También se quitaron los perfiles: Diario.")).toBeTruthy();
    // El inventario se vuelve a leer tras borrar.
    expect(callsOf("model_inventory").length).toBeGreaterThanOrEqual(2);
  });

  it("desmarcar la casilla conserva los perfiles y cancelar no borra nada", async () => {
    renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    const gemma = within(card("Gemma 4 12B"));
    fireEvent.click(gemma.getByRole("button", { name: "Borrar del disco…" }));
    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    expect(screen.queryByRole("group", { name: "¿Borrar Gemma 4 12B?" })).toBeNull();
    expect(callsOf("model_delete")).toEqual([]);
    fireEvent.click(gemma.getByRole("button", { name: "Borrar del disco…" }));
    const confirm = within(screen.getByRole("group", { name: "¿Borrar Gemma 4 12B?" }));
    fireEvent.click(confirm.getByRole("checkbox"));
    fireEvent.click(confirm.getByRole("button", { name: "Borrar del disco" }));
    await waitFor(() =>
      expect(callsOf("model_delete")).toEqual([{ packId: "Gemma-4-12B-it-F8", removeProfiles: false }]),
    );
  });

  it("quitar de la lista solo envía la ruta a Rust (no toca el archivo)", async () => {
    renderStudio();
    await screen.findByRole("heading", { name: "mi-modelo.basalt" });
    fireEvent.click(within(card("mi-modelo.basalt")).getByRole("button", { name: "Quitar de la lista" }));
    await waitFor(() => expect(callsOf("model_set_hidden")).toEqual([{ path: MINE_PATH, hidden: true }]));
    expect(callsOf("model_delete")).toEqual([]);
  });

  it("los quitados de la lista se ven solo al pedirlo", async () => {
    const row = inventory.models.find((m) => m.path === MINE_PATH)!;
    row.hidden = true;
    inventory.hiddenCount = 1;
    renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    expect(screen.queryByRole("heading", { name: "mi-modelo.basalt" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Ver 1 quitado de la lista" }));
    expect(within(card("mi-modelo.basalt")).getByRole("button", { name: "Volver a mostrar" })).toBeTruthy();
  });

  it("«Empezar con este» usa el recorrido de T2 con ESTE archivo y termina en el chat", async () => {
    const gemma = inventory.models.find((m) => m.path === GEMMA_PATH)!;
    // El motor ya instalado (como en las pruebas de «Empezar»): sin descargas.
    gemma.candidate = { ...gemma.candidate!, engineInstalled: true };
    const navigate = renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    fireEvent.click(within(card("Gemma 4 12B")).getByRole("button", { name: "Empezar con este" }));
    fireEvent.click(await screen.findByText("Abrir chat"));
    expect(navigate).toHaveBeenCalledWith("playground");
    expect(callsOf("guided_setup_suggest")[0]).toEqual({ exePath: EXE, modelPath: GEMMA_PATH });
    expect(callsOf("supervisor_start").length).toBe(1);
  });

  it("un modelo sin identificar lleva al asistente con su ruta", async () => {
    const navigate = renderStudio();
    await screen.findByRole("heading", { name: "mi-modelo.basalt" });
    fireEvent.click(
      within(card("mi-modelo.basalt")).getByRole("button", { name: "Configurarlo con el asistente" }),
    );
    expect(screen.getByText(new RegExp(MINE_PATH.replace(/\\/g, "\\\\")))).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Motores" }));
    expect(navigate).toHaveBeenCalledWith("engine-studio");
  });

  it("Descargas, sin nada en curso, lo dice y no enseña datos de muestra", async () => {
    renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    fireEvent.click(screen.getByRole("tab", { name: "Descargas" }));
    expect(screen.getByText("No hay descargas en curso")).toBeTruthy();
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.queryByRole("heading", { name: "Gemma 4 12B" })).toBeNull();
  });

  it("un fallo al buscar se explica y se puede reintentar", async () => {
    // Falla hasta que el usuario pide volver a buscar (StrictMode monta dos
    // veces: el fallo no puede ser de una sola llamada).
    let failing = true;
    const scripted = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "model_inventory" && failing) {
        throw { code: "internal", message: { code: "modelStudio.error.taskFailed", params: { error: "x" } } };
      }
      return scripted(command, args);
    });
    renderStudio();
    expect(await screen.findByText("No se pudieron buscar los modelos.")).toBeTruthy();
    expect(screen.getByText("La tarea se interrumpió (x).")).toBeTruthy();
    failing = false;
    fireEvent.click(screen.getByRole("button", { name: "Volver a buscar" }));
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
  });
});

describe("Mis modelos (Avanzado y en inglés)", () => {
  it("un archivo de llama.cpp sin identificar se manda a los perfiles, con su ruta", async () => {
    renderStudio();
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    fireEvent.click(
      within(card("otro.gguf")).getByRole("button", { name: "Configurarlo con el asistente" }),
    );
    expect(screen.getByText(/elige llama\.cpp y crea un perfil.*D:\\IA\\otro\.gguf/)).toBeTruthy();
  });

  it("Avanzado enseña la etiqueta técnica y los motivos de Rust", async () => {
    renderStudio("es", "advanced");
    await screen.findByRole("heading", { name: "Gemma 4 12B F8" });
    expect(screen.getAllByText("No es ninguno de los modelos que la app conoce.")).toHaveLength(2);
    expect(screen.getByText(/se detuvo a los 5 segundos/)).toBeTruthy();
  });

  it("en inglés no queda español y Sencillo sigue sin jerga", async () => {
    renderStudio("en");
    await screen.findByRole("heading", { name: "Gemma 4 12B" });
    expect(screen.getByRole("tab", { name: "My models" })).toBeTruthy();
    expect(within(card("Gemma 4 12B")).getByText("Fits this computer")).toBeTruthy();
    fireEvent.click(within(card("Gemma 4 12B")).getByRole("button", { name: "Delete from disk…" }));
    expect(screen.getByText(/This cannot be undone/)).toBeTruthy();
    const text = frontText(inventory);
    expect(spanishBits(text)).toEqual([]);
    expect(text).not.toMatch(T2_SIMPLE_JARGON);
  });
});

describe("Ajustes → Almacenamiento", () => {
  function renderSettings(language: "es" | "en" = "es") {
    preferences(language);
    render(
      <PreferencesProvider>
        <I18nProvider>
          <SettingsPage />
        </I18nProvider>
      </PreferencesProvider>,
    );
  }

  it("lista las carpetas recordadas, añade con el diálogo y quitar solo deja de buscar", async () => {
    renderSettings();
    expect(await screen.findByText("D:\\IA")).toBeTruthy();
    expect(screen.getByText(/hasta 3 niveles de subcarpetas.*5 segundos por carpeta/)).toBeTruthy();
    openMock.mockResolvedValueOnce(["E:\\Modelos"]);
    fireEvent.click(screen.getByRole("button", { name: "Añadir carpeta…" }));
    expect(await screen.findByText("E:\\Modelos")).toBeTruthy();
    expect(callsOf("model_folders_add")).toEqual([{ path: "E:\\Modelos" }]);
    fireEvent.click(screen.getAllByRole("button", { name: "Dejar de buscar aquí" })[0]!);
    await waitFor(() => expect(screen.queryByText("D:\\IA")).toBeNull());
    expect(callsOf("model_folders_remove")).toEqual([{ path: "D:\\IA" }]);
    expect(calls.some((call) => call.command === "model_delete")).toBe(false);
  });

  it("un rechazo de Rust se explica con su texto (es/en)", async () => {
    renderSettings("en");
    await screen.findByText("D:\\IA");
    invokeMock.mockImplementationOnce(async () => {
      throw { code: "driveRoot", message: { code: "modelFolders.error.driveRoot", params: { path: "C:\\" } } };
    });
    openMock.mockResolvedValueOnce(["C:\\"]);
    fireEvent.click(screen.getByRole("button", { name: "Add folder…" }));
    expect(
      await screen.findByText(
        "“C:\\” is a whole drive: choose a specific folder so the whole disk is not searched.",
      ),
    ).toBeTruthy();
  });

  it("Ajustes › Almacenamiento no enlaza con Modelos", async () => {
    renderSettings();
    await screen.findByText("D:\\IA");
    expect(screen.queryByRole("button", { name: /^Modelos$|mis modelos/i })).toBeNull();
  });
});

describe("piezas fijas", () => {
  it("los límites que se muestran antes del inventario son los de Rust", () => {
    expect(MODEL_SCAN_DEFAULT_LIMITS).toEqual(inventory.limits);
  });
});
