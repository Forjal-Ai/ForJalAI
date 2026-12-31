/**
 * T6 (fase 2) — Modelos › Descargas: lo que quedó a medias (continuar y
 * descartar) y el espacio libre, con las muestras REALES de Rust
 * (`model_downloads_pending.golden.json`) y el recorrido global de verdad.
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class { constructor(readonly onmessage?: (message: unknown) => void) {} },
}));

import pendingGolden from "../../../lib/__tests__/fixtures/model_downloads_pending.golden.json";
import catalogGolden from "../../../lib/__tests__/fixtures/model_catalog.golden.json";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import type { PendingDownloadsDto } from "../../../lib/modelDownloads";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { DownloadsProvider } from "../../downloads/DownloadsProvider";
import { FakeBackend, SLOW, setPreferences } from "../../downloads/__tests__/fakeBackend";
import { ModelStudio } from "../ModelStudio";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let backend: FakeBackend;
let catalog: typeof catalogGolden;

beforeEach(() => {
  localStorage.clear();
  backend = new FakeBackend();
  backend.pendingDownloads = structuredClone(pendingGolden[0]!) as unknown as PendingDownloadsDto;
  catalog = structuredClone(catalogGolden);
  invokeMock.mockReset();
  invokeMock.mockImplementation((command: string, args?: Record<string, unknown>) =>
    command === "model_catalog" ? Promise.resolve(catalog) : backend.handle(command, args),
  );
});
afterEach(() => {
  cleanup();
  backend.dropReplies();
});

async function open(language: "es" | "en" = "es", mode: "simple" | "advanced" = "simple") {
  setPreferences(language, mode);
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <SupervisorStatusProvider>
            <DownloadsProvider>
              <ModelStudio navigate={vi.fn()} />
            </DownloadsProvider>
          </SupervisorStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  fireEvent.click(screen.getByRole("tab", { name: language === "es" ? "Descargas" : "Downloads" }));
  await screen.findByText(language === "es" ? "Espacio libre" : "Free space", undefined, SLOW);
}

const item = (name: string) => within(screen.getByText(name).closest("li") as HTMLElement);

describe("a medias", () => {
  it("dice cuánto hay de cada una, cuál no sirve ya, lo de Strata y el espacio, sin jerga ni rutas", async () => {
    await open();
    const gemma = item("Gemma 4 12B");
    expect(gemma.getByText("menos de 0,1 GB de 14,4 GB")).toBeTruthy();
    expect(gemma.getByRole("button", { name: "Continuar" })).toBeTruthy();
    const qwen = item("Qwen4 35B A3B");
    expect(qwen.getByText(/ya no sirve para seguir/)).toBeTruthy();
    expect(qwen.getByRole("button", { name: "Descargar de nuevo" })).toBeTruthy();
    expect(screen.getByText(/^Strata guarda menos de 0,1 GB de descargas sin terminar/)).toBeTruthy();
    expect(screen.getByText("212,0 GB libres")).toBeTruthy();
    expect(screen.getByText("no disponible")).toBeTruthy();
    const body = document.body.textContent ?? "";
    expect(body).not.toMatch(T2_SIMPLE_JARGON);
    expect(body).not.toContain("C:\\Datos");
  });

  it("sin nada a medias solo se ve el espacio; en Avanzado, con su carpeta", async () => {
    backend.pendingDownloads = structuredClone(pendingGolden[1]!) as unknown as PendingDownloadsDto;
    await open("es", "advanced");
    expect(screen.queryByText("A medias")).toBeNull();
    expect(screen.getByText("C:\\Datos\\models\\basalt")).toBeTruthy();
  });

  it("«Descartar…» pregunta antes, borra solo ese paquete y vuelve a mirar", async () => {
    await open();
    fireEvent.click(item("Gemma 4 12B").getByRole("button", { name: "Descartar…" }));
    expect(backend.callsOf("basalt_model_download_discard")).toEqual([]);
    expect(screen.getByText(/^¿Borrar lo que se descargó de Gemma 4 12B\?/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    expect(screen.queryByText(/^¿Borrar lo que se descargó/)).toBeNull();
    fireEvent.click(item("Gemma 4 12B").getByRole("button", { name: "Descartar…" }));
    fireEvent.click(screen.getByRole("button", { name: "Borrar lo descargado" }));
    await waitFor(() => expect(screen.queryByText("Gemma 4 12B")).toBeNull(), SLOW);
    expect(backend.callsOf("basalt_model_download_discard")).toEqual([
      { packId: "Gemma-4-12B-it-F8" },
    ]);
    expect(screen.getByText("Qwen4 35B A3B")).toBeTruthy();
  });

  it("si no se puede borrar, lo dice con su motivo y la descarga sigue en la lista", async () => {
    backend.discardError = {
      code: "operationInProgress",
      message: { code: "modelDownload.error.incomplete", params: {} },
      detail: null,
      resumable: false,
    };
    await open();
    fireEvent.click(item("Gemma 4 12B").getByRole("button", { name: "Descartar…" }));
    fireEvent.click(screen.getByRole("button", { name: "Borrar lo descargado" }));
    expect((await screen.findByRole("alert", undefined, SLOW)).textContent).toMatch(/No se pudo borrar: \S/);
    expect(screen.getByText(/^¿Borrar lo que se descargó de Gemma 4 12B\?/)).toBeTruthy();
  });

  it("«Continuar» abre el recorrido de ese modelo aquí mismo", async () => {
    await open();
    fireEvent.click(item("Gemma 4 12B").getByRole("button", { name: "Continuar" }));
    expect(
      await screen.findByText("Instalar y empezar: Gemma 4 12B con Basalt", undefined, SLOW),
    ).toBeTruthy();
  });

  it("si la app ya no lo ofrece en este equipo, lo dice y no empieza nada", async () => {
    catalog.rows.find((r) => r.candidate.variantId === "basalt:Gemma-4-12B-it-F8")!.start = null as never;
    const row = catalog.rows.find((r) => r.candidate.variantId === "basalt:Gemma-4-12B-it-F8")!;
    row.fit = { ...row.fit, verdict: "doesNotFit" };
    row.candidate = { ...row.candidate, rank: null as never, eligible: false };
    await open();
    fireEvent.click(item("Gemma 4 12B").getByRole("button", { name: "Continuar" }));
    expect((await screen.findByRole("alert", undefined, SLOW)).textContent).toContain(
      "No se pudo continuar: con lo que hay ahora en este equipo, la app no puede ponerlo en marcha.",
    );
    expect(screen.queryByText(/^Instalar y empezar:/)).toBeNull();
  });

  it("con una descarga en curso no se puede continuar ni descartar otra", async () => {
    backend.beginDownload(10);
    await open();
    await waitFor(() => {
      for (const name of ["Continuar", "Descartar…"]) {
        for (const control of screen.getAllByRole("button", { name })) {
          expect((control as HTMLButtonElement).disabled).toBe(true);
        }
      }
    }, SLOW);
  });

  it("si no se pudo mirar, lo dice", async () => {
    backend.pendingError = {
      code: "internal",
      message: { code: "modelStudio.error.taskFailed", params: { error: "x" } },
    };
    setPreferences("es");
    render(
      <PreferencesProvider>
        <I18nProvider>
          <SupervisorStatusProvider>
            <DownloadsProvider>
              <ModelStudio navigate={vi.fn()} />
            </DownloadsProvider>
          </SupervisorStatusProvider>
        </I18nProvider>
      </PreferencesProvider>,
    );
    fireEvent.click(screen.getByRole("tab", { name: "Descargas" }));
    expect((await screen.findByRole("alert", undefined, SLOW)).textContent).toMatch(
      /^ ?No se pudo mirar qué descargas quedaron a medias: \S/,
    );
    expect(screen.queryByText("Espacio libre")).toBeNull();
  });

  it("en inglés no queda español", async () => {
    await open("en");
    fireEvent.click(item("Gemma 4 12B").getByRole("button", { name: "Discard…" }));
    const text = frontText(backend.pendingDownloads);
    expect(spanishBits(text)).toEqual([]);
    expect(text).not.toMatch(T2_SIMPLE_JARGON);
  });
});
