/**
 * El menú (T3b, fase 5; T16): todas las secciones que hay, y ninguna a medias.
 *
 * Se monta la `App` real (sin Tauri: navegador de pruebas) y se comprueba que
 * el menú las muestra en orden, que la pantalla inicial es una de ellas y que
 * ningún acceso lleva a una que no existe.
 */
import { StrictMode } from "react";
import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import App from "../../App";
import { I18nProvider } from "../../i18n/I18nProvider";
import { EN, ES } from "../../i18n";
import { PreferencesProvider } from "../../lib/preferences";
import { EngineStatusProvider } from "../../lib/engineStatus";
import { SupervisorStatusProvider } from "../../lib/supervisorStatus";
import { ManagedEngineStatusProvider } from "../../lib/managedEngineStatus";
import { chooseInitialPage } from "../../lib/initialPage";
import { PAGES } from "../index";

const IDS: readonly string[] = PAGES.map((page) => page.id);

function mountApp(language: "es" | "en"): void {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode: "simple", sidebarCollapsed: false, language }),
  );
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
}

async function menu(name: string): Promise<string[]> {
  const nav = await waitFor(() => screen.getByRole("navigation", { name }));
  return within(nav)
    .getAllByRole("button")
    .map((button) => button.textContent ?? "");
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  cleanup();
  localStorage.clear();
});

describe("menú", () => {
  it("en español: exactamente Empezar, Chat, Programar, Habilidades, Modelos, Motores, Sistema, Rendimiento, Pruebas de velocidad y Ajustes", async () => {
    mountApp("es");
    expect(await menu(ES.t.shell.sections)).toEqual(["Empezar", "Chat", "Programar", "Habilidades", "Modelos", "Motores", "Sistema", "Rendimiento", "Pruebas de velocidad", "Ajustes"]);
  });

  it("en inglés: exactamente Get started, Chat, Code, Skills, Models, Engines, System, Performance, Speed tests y Settings", async () => {
    mountApp("en");
    expect(await menu(EN.t.shell.sections)).toEqual(["Get started", "Chat", "Code", "Skills", "Models", "Engines", "System", "Performance", "Speed tests", "Settings"]);
  });

  it("Ajustes va al pie, separado de las secciones de trabajo", async () => {
    mountApp("es");
    await menu(ES.t.shell.sections);
    const foot = document.querySelector(".law-sidebar__foot") as HTMLElement;
    expect(within(foot).getAllByRole("button").map((b) => b.textContent)).toEqual(["Ajustes"]);
    expect(foot.closest("nav")).not.toBeNull();
  });

  it("la app abre en una de ellas", async () => {
    mountApp("es");
    const nav = await waitFor(() => screen.getByRole("navigation", { name: ES.t.shell.sections }));
    expect(nav.querySelector('[aria-current="page"]')).not.toBeNull();
  });
});

describe("ninguna pantalla inicial ni botón lleva a una que no existe", () => {
  it("las dos pantallas iniciales posibles están en el menú", () => {
    for (const facts of [
      { basaltProfiles: 0, strataProfiles: 0, llamaProfiles: 0, runActive: false },
      { basaltProfiles: 1, strataProfiles: 0, llamaProfiles: 0, runActive: false },
      { basaltProfiles: 0, strataProfiles: 0, llamaProfiles: 0, runActive: true },
    ]) {
      expect(IDS).toContain(chooseInitialPage(facts));
    }
  });

  it("todo destino escrito en el código está en el menú", () => {
    const sources = import.meta.glob("../../**/*.tsx", {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    const targets: Array<{ file: string; id: string }> = [];
    for (const [file, source] of Object.entries(sources)) {
      if (file.includes("__tests__")) continue;
      for (const match of source.matchAll(/\b(?:navigate|onNavigate)\("([^"]+)"\)/g)) {
        targets.push({ file, id: match[1]! });
      }
    }
    // Si la forma de navegar cambia, esta búsqueda deja de encontrar nada.
    expect(targets.length).toBeGreaterThanOrEqual(8);
    expect(targets.filter((target) => !IDS.includes(target.id))).toEqual([]);
  });
});

describe("ninguna sección a medias", () => {
  it("los nombres del menú son los de las secciones, y ninguno de más", () => {
    for (const { t } of [ES, EN]) {
      expect(Object.keys(t.nav).sort()).toEqual([...IDS].sort());
    }
  });
});
