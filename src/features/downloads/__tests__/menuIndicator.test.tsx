/**
 * El indicador de descargas del menú (T6, 1a): con la app tal como sale, sin
 * vistas previas, lleva siempre a Modelos › Descargas. Antes, con Modelos
 * oculto, llevaba a «Empezar» o a Engine Studio.
 */
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));
vi.mock("../../../lib/protectedWorkspaceStore", async (original) => ({
  ...(await original<object>()),
  useProtectedWorkspaceMode: () => ({ mode: "legacy", error: null }),
}));

import App from "../../../App";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { FakeBackend, SLOW, SQ10, candidateOf, setPreferences } from "./fakeBackend";

let backend: FakeBackend;
beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  setPreferences("es");
  backend = new FakeBackend();
  invokeMock.mockReset();
  invokeMock.mockImplementation(backend.handle);
});
afterEach(() => cleanup());

async function mountApp() {
  render(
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
    </PreferencesProvider>,
  );
  return within(await screen.findByRole("navigation"));
}

it("una descarga suelta lleva a Modelos › Descargas", async () => {
  backend.beginDownload(40);
  const menu = await mountApp();
  fireEvent.click(menu.getByRole("button", { name: "Ajustes" }));
  fireEvent.click(await menu.findByRole("button", { name: /Descargando: 40 %/ }, SLOW));
  expect(menu.getByRole("button", { name: "Modelos" }).getAttribute("aria-current")).toBe("page");
  expect(screen.getByRole("tab", { name: "Descargas" }).getAttribute("aria-selected")).toBe("true");
  expect(screen.getByText("Descargando Inkling 2 Mini")).toBeTruthy();
});

it("un recorrido abierto, también", async () => {
  backend.downloads.flow = {
    target: { variantId: SQ10, engineId: "strata", modelName: "Inkling 2 Mini", label: "Inkling 2 Mini SQ-10" },
    candidate: candidateOf(SQ10),
    paused: true,
  };
  const menu = await mountApp();
  fireEvent.click(menu.getByRole("button", { name: "Ajustes" }));
  fireEvent.click(await menu.findByRole("button", { name: /Continuar con la configuración/ }, SLOW));
  expect(menu.getByRole("button", { name: "Modelos" }).getAttribute("aria-current")).toBe("page");
  expect(screen.getByRole("tab", { name: "Descargas" }).getAttribute("aria-selected")).toBe("true");
  expect(screen.getByText("Instalar y empezar: Inkling 2 Mini con Strata")).toBeTruthy();
});
