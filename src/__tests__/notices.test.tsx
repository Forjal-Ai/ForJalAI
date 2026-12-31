/**
 * Los avisos de la esquina en la aplicación entera (T16): salen en el orden que toca, y el de un cierre
 * lleva al informe, ya preparado.
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class { constructor(readonly onmessage?: (message: unknown) => void) {} },
}));
vi.mock("../lib/protectedWorkspaceStore", async (original) => ({
  ...(await original<object>()),
  useProtectedWorkspaceMode: () => ({ mode: "legacy", error: null }),
}));

import App from "../App";
import { FakeBackend, SLOW, setPreferences } from "../features/downloads/__tests__/fakeBackend";
import { I18nProvider } from "../i18n/I18nProvider";
import updateGolden from "../lib/__tests__/fixtures/app_update.golden.json";
import closingGolden from "../lib/__tests__/fixtures/closing_last.golden.json";
import reportGolden from "../lib/__tests__/fixtures/support_report_get.golden.json";
import { EngineStatusProvider } from "../lib/engineStatus";
import { ManagedEngineStatusProvider } from "../lib/managedEngineStatus";
import { PreferencesProvider } from "../lib/preferences";
import { SupervisorStatusProvider } from "../lib/supervisorStatus";

let backend: FakeBackend;
beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  backend = new FakeBackend();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === "closing_last") return closingGolden[0];
    if (command === "app_update_check") return { ...updateGolden.newer, enabled: true };
    if (command === "support_report_get") return reportGolden;
    return backend.handle(command, args);
  });
  setPreferences("es");
});
afterEach(() => {
  cleanup();
  backend.dropReplies();
});

describe("los avisos de la esquina", () => {
  it("primero por qué se cerró, que lleva al informe ya preparado; después, la versión nueva", async () => {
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
    await screen.findByText("La última vez, ForJalAI se cerró de repente", {}, SLOW);
    await screen.findByText("Hay una versión nueva de ForJalAI", {}, SLOW);
    const corner = document.querySelector(".law-offers")!;
    const titles = [...corner.children].map((it) => it.getAttribute("aria-label"));
    expect(titles).toEqual([
      "La última vez, ForJalAI se cerró de repente",
      "Hay una versión nueva de ForJalAI",
    ]);
    fireEvent.click(screen.getByRole("button", { name: "Ver el informe" }));
    const report = await screen.findByRole("region", { name: "Informe para soporte" }, SLOW);
    expect(report.textContent).toContain("== Cierres por un fallo ==");
    expect(screen.getByRole("tab", { name: "Diagnóstico" }).getAttribute("aria-selected")).toBe("true");
    expect(corner.children).toHaveLength(1);
  });
});
