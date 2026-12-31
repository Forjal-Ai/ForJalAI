/**
 * T3b · fase 1 — tema «Sistema / Noche / Día».
 *
 * - Por defecto «Sistema», que sigue a `prefers-color-scheme` en vivo.
 * - La elección se recuerda (`law.preferences.v1`, misma clave de siempre) y
 *   los valores guardados antes de T3b (`dark`/`light`) se respetan.
 * - El tema se aplica antes del primer `render` (`applyStoredTheme`).
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { PreferencesProvider, applyStoredTheme, usePreferences } from "../preferences";
import { ThemeSelector } from "../../layout/ThemeSelector";

const KEY = "law.preferences.v1";

/** `matchMedia` controlable: `prefers-color-scheme: light` según `systemLight`. */
function installMatchMedia(initialLight: boolean) {
  let light = initialLight;
  const listeners = new Set<() => void>();
  const original = window.matchMedia;
  window.matchMedia = ((query: string) => ({
    get matches() {
      return query.includes("light") ? light : !light;
    },
    media: query,
    onchange: null,
    // Solo quien escucha el tema (las animaciones se preguntan aparte).
    addEventListener: (_: string, fn: () => void) => {
      if (query.includes("prefers-color-scheme")) listeners.add(fn);
    },
    removeEventListener: (_: string, fn: () => void) => listeners.delete(fn),
    addListener: () => undefined,
    removeListener: () => undefined,
    dispatchEvent: () => true,
  })) as unknown as typeof window.matchMedia;
  return {
    setSystemLight(next: boolean) {
      light = next;
      act(() => listeners.forEach((fn) => fn()));
    },
    listenerCount: () => listeners.size,
    restore() {
      window.matchMedia = original;
    },
  };
}

function painted(): string | undefined {
  return document.documentElement.dataset.lawTheme;
}

function saved(): unknown {
  return JSON.parse(localStorage.getItem(KEY) ?? "{}").theme;
}

function Probe() {
  const { theme, resolvedTheme } = usePreferences();
  return (
    <p data-testid="probe">
      {theme}/{resolvedTheme}
    </p>
  );
}

function mount() {
  return render(
    <PreferencesProvider>
      <ThemeSelector />
      <Probe />
    </PreferencesProvider>,
  );
}

let media: ReturnType<typeof installMatchMedia> | null = null;

beforeEach(() => {
  localStorage.clear();
  delete document.documentElement.dataset.lawTheme;
});
afterEach(() => {
  cleanup();
  media?.restore();
  media = null;
});

describe("tema Sistema / Noche / Día (T3b)", () => {
  it("sin nada guardado: «Sistema», que pinta el tema del equipo (claro)", () => {
    media = installMatchMedia(true);
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("system/light");
    expect(painted()).toBe("light");
    expect(screen.getByRole("button", { name: "Sistema" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("«Sistema» sigue al equipo en vivo; al elegir Noche deja de escuchar", () => {
    media = installMatchMedia(false);
    mount();
    expect(painted()).toBe("dark");
    media.setSystemLight(true);
    expect(painted()).toBe("light");
    media.setSystemLight(false);
    expect(painted()).toBe("dark");

    fireEvent.click(screen.getByRole("button", { name: "Noche" }));
    expect(media.listenerCount()).toBe(0);
    media.setSystemLight(true);
    expect(painted()).toBe("dark");
  });

  it("Noche y Día fijan el tema y la elección se recuerda", () => {
    media = installMatchMedia(false);
    const first = mount();
    fireEvent.click(screen.getByRole("button", { name: "Día" }));
    expect(painted()).toBe("light");
    expect(saved()).toBe("light");
    expect(screen.getByRole("button", { name: "Día" }).getAttribute("aria-pressed")).toBe("true");
    first.unmount();

    // Otra sesión: lo guardado manda aunque el equipo esté en oscuro.
    delete document.documentElement.dataset.lawTheme;
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("light/light");
    expect(painted()).toBe("light");
  });

  it("valores guardados antes de T3b (`dark`) se respetan; uno inválido vuelve a «Sistema»", () => {
    media = installMatchMedia(true);
    localStorage.setItem(KEY, JSON.stringify({ theme: "dark", userMode: "simple" }));
    const first = mount();
    expect(screen.getByTestId("probe").textContent).toBe("dark/dark");
    first.unmount();

    localStorage.setItem(KEY, JSON.stringify({ theme: "sepia" }));
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("system/light");
  });

  it("sin `matchMedia` (entorno sin ventana real), «Sistema» pinta Noche", () => {
    mount();
    expect(screen.getByTestId("probe").textContent).toBe("system/dark");
    expect(painted()).toBe("dark");
  });

  it("applyStoredTheme pinta el tema guardado ANTES de montar React", () => {
    media = installMatchMedia(false);
    localStorage.setItem(KEY, JSON.stringify({ theme: "light" }));
    applyStoredTheme();
    expect(painted()).toBe("light");

    localStorage.setItem(KEY, JSON.stringify({ theme: "system" }));
    media.restore();
    media = installMatchMedia(true);
    applyStoredTheme();
    expect(painted()).toBe("light");
    media.restore();
    media = installMatchMedia(false);
    applyStoredTheme();
    expect(painted()).toBe("dark");
  });

  it("el selector compacto (cabecera) nombra cada opción para lectores de pantalla", () => {
    render(
      <PreferencesProvider>
        <ThemeSelector compact />
      </PreferencesProvider>,
    );
    const group = screen.getByRole("group", { name: "Tema" });
    expect(group.querySelectorAll("button")).toHaveLength(3);
    for (const label of ["Sistema", "Noche", "Día"]) {
      expect(screen.getByRole("button", { name: `Tema: ${label}` }).getAttribute("title")).toBe(label);
    }
  });
});
