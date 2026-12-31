/**
 * T6 (fase 2) — Paso 2 del asistente con Basalt: descargar un modelo sin salir
 * de él. Filas del catálogo REAL de Rust; ninguna descarga es de verdad.
 */
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class { constructor(readonly onmessage?: (message: unknown) => void) {} },
}));

import catalogGolden from "../../../lib/__tests__/fixtures/model_catalog.golden.json";
import errorsGolden from "../../../lib/__tests__/fixtures/basalt_model_download_errors.golden.json";
import progressGolden from "../../../lib/__tests__/fixtures/basalt_model_download_progress.golden.json";
import reportGolden from "../../../lib/__tests__/fixtures/basalt_model_download_report.golden.json";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { PreferencesProvider } from "../../../lib/preferences";
import { START_ANSWERS_STORAGE_KEY } from "../../../lib/recommender";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { BasaltModelStep } from "../guided/basalt/BasaltModelStep";
import { useBasaltSetup } from "../guided/basalt/useBasaltSetup";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const report = (Array.isArray(reportGolden) ? reportGolden[0] : reportGolden) as { path: string };
const progress = (Array.isArray(progressGolden) ? progressGolden : [progressGolden]).find(
  (p) => (p as { phase: string }).phase === "downloading",
)!;
const FOUND = { name: "mi-modelo.basalt", path: "D:\\IA\\mi-modelo.basalt", folder: "IA", sizeBytes: 1 };
const DOWNLOADED = { ...FOUND, name: "descargado.basalt", path: report.path };

let models: (typeof FOUND)[];
let calls: { command: string; args: Record<string, unknown> | undefined }[];
let download: { resolve: (v: unknown) => void; reject: (r: unknown) => void } | null;
let catalogFails: boolean;
const openModels = vi.fn();

beforeEach(() => {
  localStorage.clear();
  openModels.mockReset();
  models = [FOUND];
  calls = [];
  download = null;
  catalogFails = false;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    calls.push({ command, args });
    switch (command) {
      case "guided_models_scan":
        return { models, warnings: [], scannedAtMs: 1, truncated: false };
      case "model_catalog":
        if (catalogFails) throw new Error("sin catálogo");
        return catalogGolden;
      case "basalt_model_download":
        return new Promise((resolve, reject) => (download = { resolve, reject }));
      case "basalt_model_download_cancel":
        download!.reject({ ...errorsGolden[0]!, code: "cancelled", resumable: true });
        return true;
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
});
afterEach(() => cleanup());

function Step({ simple }: { simple: boolean }) {
  const basalt = useBasaltSetup({
    stepsActive: true,
    step: 2,
    engineId: "basalt",
    exePath: null,
    strataKey: null,
  });
  return (
    <BasaltModelStep
      simple={simple}
      basalt={basalt}
      onOpenModels={openModels}
      onBack={() => {}}
      onContinue={() => {}}
    />
  );
}

function mount(language: "es" | "en" = "es", simple = true) {
  setPreferences(language, simple ? "simple" : "advanced");
  render(
    <PreferencesProvider>
      <I18nProvider>
        <Step simple={simple} />
      </I18nProvider>
    </PreferencesProvider>,
  );
}

const callsOf = (command: string) => calls.filter((c) => c.command === command);
const offered = catalogGolden.rows.filter(
  (r) => r.candidate.engineId === "basalt" && r.start !== null && !r.candidate.present,
);
/** La primera fila con ese nombre (puede haber varias versiones). */
const rowOf = (name: string) =>
  within(screen.getAllByText(name)[0]!.closest(".law-guided__catalog-row") as HTMLElement);

describe("paso 2 con Basalt: descargar un modelo", () => {
  it("con modelos a mano, la lista se abre al pedirla y con las respuestas de «Empezar»", async () => {
    const stored = { uses: ["coding"], preference: "fast" };
    localStorage.setItem(START_ANSWERS_STORAGE_KEY, JSON.stringify(stored));
    mount("es", false);
    const open = await screen.findByRole("button", { name: "Descargar otro modelo…" });
    expect(callsOf("model_catalog")).toEqual([]);
    fireEvent.click(open);
    await screen.findByText(offered[0]!.candidate.label);
    expect(callsOf("model_catalog").map((c) => c.args)).toEqual([{ answers: stored }]);
    // Solo las de Basalt que caben y no están, en el orden del Catálogo.
    const names = Array.from(document.querySelectorAll(".law-guided__entry-label"));
    expect(offered.length).toBeGreaterThan(3);
    expect(names.map((n) => n.textContent)).toEqual(offered.map((r) => r.candidate.label));
  });

  it("sin ningún modelo se abre sola", async () => {
    models = [];
    mount();
    expect(await screen.findByText(/Descarga uno de la lista de abajo/)).toBeTruthy();
    expect((await screen.findAllByText("Qwen4 35B A3B"))[0]).toBeTruthy();
    expect(document.body.textContent).not.toMatch(T2_SIMPLE_JARGON);
  });

  it("confirma el tamaño, enseña el progreso y deja elegido lo descargado", async () => {
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Descargar otro modelo…" }));
    (await screen.findAllByText("Qwen4 35B A3B"))[0];
    fireEvent.click(rowOf("Qwen4 35B A3B").getByRole("button", { name: "Descargar…" }));
    expect(rowOf("Qwen4 35B A3B").getByText(/Tamaño de descarga: 34,4 GB/)).toBeTruthy();
    expect(callsOf("basalt_model_download")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Descargar" }));
    await waitFor(() => expect(callsOf("basalt_model_download")).toHaveLength(1));
    const { args } = callsOf("basalt_model_download")[0]!;
    expect(args!.packId).toBe("Qwen4-35B-A3B-NVFP4");
    act(() => (args!.onProgress as { onmessage: (p: unknown) => void }).onmessage(progress));
    expect(rowOf("Qwen4 35B A3B").getByRole("status").textContent).toMatch(/^Descargando: /);
    // Mientras tanto no se empieza otra.
    for (const other of screen.getAllByRole("button", { name: "Descargar…" })) {
      expect((other as HTMLButtonElement).disabled).toBe(true);
    }
    models = [FOUND, DOWNLOADED];
    await act(async () => download!.resolve(Array.isArray(reportGolden) ? reportGolden[0] : reportGolden));
    const chosen = (await screen.findByLabelText(/descargado\.basalt/)) as HTMLInputElement;
    expect(chosen.checked).toBe(true);
    expect(screen.getByRole("button", { name: "Descargar otro modelo…" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("detenerla no es un fallo; un fallo de verdad se explica", async () => {
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Descargar otro modelo…" }));
    (await screen.findAllByText("Qwen4 35B A3B"))[0];
    const begin = async (count: number) => {
      fireEvent.click(rowOf("Qwen4 35B A3B").getByRole("button", { name: "Descargar…" }));
      fireEvent.click(screen.getByRole("button", { name: "Descargar" }));
      await waitFor(() => expect(callsOf("basalt_model_download")).toHaveLength(count));
    };
    await begin(1);
    fireEvent.click(screen.getByRole("button", { name: "Cancelar la descarga" }));
    await waitFor(() =>
      expect(rowOf("Qwen4 35B A3B").getByRole("button", { name: "Descargar…" })).toBeTruthy(),
    );
    expect(screen.queryByRole("alert")).toBeNull();
    await begin(2);
    const space = errorsGolden.find((e) => e.code === "insufficientSpace")!;
    await act(async () => download!.reject(space));
    expect((await screen.findByRole("alert")).textContent).toMatch(/20/);
  });

  it("sin catálogo lo dice y el resto del paso sigue", async () => {
    catalogFails = true;
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Descargar otro modelo…" }));
    expect(await screen.findByText(/No se pudo preparar el catálogo/)).toBeTruthy();
    expect(screen.getByLabelText(/mi-modelo\.basalt/)).toBeTruthy();
  });

  it("«Ver todos tus modelos» abre Modelos; en inglés no queda español", async () => {
    models = [];
    mount("en");
    (await screen.findAllByText("Qwen4 35B A3B"))[0];
    fireEvent.click(rowOf("Qwen4 35B A3B").getByRole("button", { name: "Download…" }));
    expect(spanishBits(frontText(catalogGolden))).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "See all your models" }));
    expect(openModels).toHaveBeenCalledTimes(1);
  });
});
