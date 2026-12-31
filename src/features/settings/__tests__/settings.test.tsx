/**
 * T3b · fase 5 — Ajustes: «Modo al abrir», «Animaciones» y «Acerca de».
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { I18nProvider } from "../../../i18n/I18nProvider";
import { ui } from "../../../i18n/__tests__/englishKit";
import { ModeSelector } from "../../../layout/ModeSelector";
import { PreferencesProvider, applyStoredMotion } from "../../../lib/preferences";
import { AboutCard } from "../AboutCard";
import { PROJECT_LINKS, type ProjectLinks } from "../projectLinks";
import { SettingsPage } from "../SettingsPage";
import { ThirdPartyLicenses } from "../ThirdPartyLicenses";
import type { ThirdParty } from "../thirdParty";

const KEY = "law.preferences.v1";
const read = (relative: string) => readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");

const originalMatchMedia = window.matchMedia;

/** `prefers-reduced-motion` controlable; el resto de consultas, «no». */
function installReducedMotion(initial: boolean) {
  let reduced = initial;
  const listeners = new Set<() => void>();
  window.matchMedia = ((query: string) => ({
    get matches() {
      return query === "(prefers-reduced-motion: reduce)" && reduced;
    },
    media: query,
    addEventListener: (_: string, fn: () => void) => listeners.add(fn),
    removeEventListener: (_: string, fn: () => void) => listeners.delete(fn),
  })) as unknown as typeof window.matchMedia;
  return (next: boolean) => {
    reduced = next;
    act(() => listeners.forEach((fn) => fn()));
  };
}

function save(preferences: object): void {
  localStorage.setItem(KEY, JSON.stringify({ language: "es", ...preferences }));
}

function stored(): Record<string, unknown> {
  return JSON.parse(localStorage.getItem(KEY) ?? "{}");
}

/** La cabecera (modo de la sesión) y la página de Ajustes, como en la app. */
function open() {
  return render(
    <PreferencesProvider>
      <I18nProvider>
        <ModeSelector />
        <SettingsPage />
      </I18nProvider>
    </PreferencesProvider>,
  );
}

function pressed(group: string): string | null {
  const options = within(screen.getByRole("group", { name: group })).getAllByRole("button");
  const chosen = options.filter((option) => option.getAttribute("aria-pressed") === "true");
  expect(chosen).toHaveLength(1);
  return chosen[0].textContent;
}

function choose(group: string, option: string): void {
  fireEvent.click(within(screen.getByRole("group", { name: group })).getByRole("button", { name: option }));
}

beforeEach(() => {
  localStorage.clear();
  delete document.documentElement.dataset.lawMotion;
});
afterEach(() => {
  cleanup();
  localStorage.clear();
  window.matchMedia = originalMatchMedia;
});

describe("Modo al abrir", () => {
  it("sin nada guardado, Sencillo", () => {
    save({});
    open();
    expect(pressed("Modo al abrir")).toBe("Sencillo");
    expect(pressed("Modo de usuario")).toBe("Sencillo");
  });

  it("elegir Avanzado no cambia la sesión actual; la siguiente se abre en Avanzado", () => {
    save({});
    const first = open();
    choose("Modo al abrir", "Avanzado");
    expect(pressed("Modo al abrir")).toBe("Avanzado");
    expect(pressed("Modo de usuario")).toBe("Sencillo");
    first.unmount();

    open();
    expect(pressed("Modo de usuario")).toBe("Avanzado");
    expect(document.documentElement.dataset.lawMode).toBe("advanced");
  });

  it("el selector de la cabecera vale solo para la sesión", () => {
    save({ startMode: "simple" });
    const first = open();
    choose("Modo de usuario", "Avanzado");
    expect(pressed("Modo de usuario")).toBe("Avanzado");
    expect(pressed("Modo al abrir")).toBe("Sencillo");
    first.unmount();

    open();
    expect(pressed("Modo de usuario")).toBe("Sencillo");
  });

  it("quien ya usaba la app en Avanzado sigue abriéndola en Avanzado", () => {
    save({ userMode: "advanced" });
    const first = open();
    expect(pressed("Modo de usuario")).toBe("Avanzado");
    expect(pressed("Modo al abrir")).toBe("Avanzado");
    expect(stored().startMode).toBe("advanced");
    first.unmount();
  });

  it("un valor guardado no válido no rompe nada", () => {
    save({ startMode: "experto", motion: "a tope", animations: "a tope" });
    open();
    expect(pressed("Modo al abrir")).toBe("Sencillo");
    expect(pressed("Animaciones")).toBe("Sistema");
  });
});

describe("Animaciones", () => {
  const painted = () => document.documentElement.dataset.lawMotion;

  it("por defecto, las del sistema; «Reducidas» se aplica al momento y se recuerda", () => {
    installReducedMotion(false);
    save({});
    const first = open();
    expect(pressed("Animaciones")).toBe("Sistema");
    expect(painted()).toBe("full");
    choose("Animaciones", "Reducidas");
    expect(painted()).toBe("reduced");
    expect(stored().animations).toBe("off");
    first.unmount();

    // Siguiente apertura: ya reducidas antes de montar React.
    delete document.documentElement.dataset.lawMotion;
    applyStoredMotion();
    expect(painted()).toBe("reduced");
    open();
    expect(pressed("Animaciones")).toBe("Reducidas");
    choose("Animaciones", "Activadas");
    expect(painted()).toBe("full");
  });

  it("main.tsx la aplica antes del primer render", () => {
    const main = read("../../../main.tsx");
    expect(main.indexOf("\napplyStoredMotion();")).toBeGreaterThan(-1);
    expect(main.indexOf("\napplyStoredMotion();")).toBeLessThan(main.indexOf("createRoot("));
  });

  // T6 (fase 5d): Windows las apaga con «mejor rendimiento», que no es pedir
  // menos movimiento. «Sistema» le hace caso; «Activadas» las enseña igualmente.
  // El CSS que las quita lo comprueba `styles/__tests__/effects.test.ts`.
  it("el equipo las tiene apagadas: «Sistema» obedece y lo dice; «Activadas» manda", () => {
    const setReduced = installReducedMotion(false);
    const notice = /Tu equipo las tiene apagadas/;
    save({});
    open();
    expect(screen.queryByText(notice)).toBeNull();
    setReduced(true);
    expect(painted()).toBe("reduced");
    expect(screen.getByText(notice)).toBeTruthy();
    choose("Animaciones", "Activadas");
    expect(painted()).toBe("full");
    expect(screen.queryByText(notice)).toBeNull();
    choose("Animaciones", "Reducidas");
    expect(painted()).toBe("reduced");
    expect(screen.queryByText(notice)).toBeNull();
    choose("Animaciones", "Sistema");
    setReduced(false);
    expect(painted()).toBe("full");
    expect(screen.queryByText(notice)).toBeNull();
  });

  it("lo guardado antes de la fase 5d se entiende: «full» obedecía al sistema", () => {
    installReducedMotion(true);
    for (const [motion, shown] of [
      ["full", "Sistema"],
      ["reduced", "Reducidas"],
    ]) {
      save({ motion });
      const view = open();
      expect(pressed("Animaciones"), motion).toBe(shown);
      expect(painted(), motion).toBe("reduced");
      view.unmount();
    }
  });
});

describe("Acerca de", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  function about(links?: ProjectLinks) {
    return render(<AboutCard links={links} />);
  }

  it("sin direcciones: dice que aún no hay enlace y de donaciones no se ve nada", () => {
    about({ repository: null, donations: null });
    expect(screen.getByText("Versión 0.0.0-test")).toBeTruthy();
    expect(screen.getByText("Licencia: MIT")).toBeTruthy();
    expect(screen.getByText("Código fuente")).toBeTruthy();
    expect(screen.getByText("Todavía no hay un enlace público.")).toBeTruthy();
    expect(screen.queryByText(/donaci|Apoya/i)).toBeNull();
    expect(screen.queryByRole("button", { name: /Copiar la dirección|Donar|Abrir/ })).toBeNull();
  });

  it("las direcciones puestas son las que ha dado su autor: adonde va el dinero no cambia por descuido", () => {
    expect(PROJECT_LINKS).toEqual({
      repository: "https://github.com/Forjal-Ai/ForJalAI",
      donations: "https://www.paypal.com/paypalme/ForJalAI",
    });
    about();
    expect(screen.getByText(PROJECT_LINKS.repository!)).toBeTruthy();
    expect(screen.getByText("Apoya el proyecto")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Donar" })).toBeTruthy();
    // Se ve adónde lleva antes de pulsarlo.
    expect(screen.getByText(PROJECT_LINKS.donations!)).toBeTruthy();
  });

  const BOTH = { repository: "https://example.com/codigo", donations: "https://example.com/apoyo" };

  it("«Donar» y «Abrir» abren la suya en el navegador; la dirección la pone Rust", async () => {
    invokeMock.mockResolvedValue(null);
    about(BOTH);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Donar" }));
    });
    expect(invokeMock).toHaveBeenLastCalledWith("project_page_open", { page: "donations" });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Abrir" }));
    });
    expect(invokeMock).toHaveBeenLastCalledWith("project_page_open", { page: "repository" });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("si no se abre el navegador, lo dice con la dirección", async () => {
    invokeMock.mockRejectedValue(ui("projectPage.error.open", { address: BOTH.donations }));
    about(BOTH);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Donar" }));
    });
    expect(screen.getByRole("alert").textContent).toBe(
      "No se ha podido abrir el navegador. La dirección es https://example.com/apoyo",
    );
  });

  it("con direcciones: se leen y se copian, sin ningún enlace que navegue", async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    const { container } = about(BOTH);
    expect(screen.queryByText("Todavía no hay un enlace público.")).toBeNull();
    expect(screen.getByText("https://example.com/codigo")).toBeTruthy();
    expect(screen.getByText("https://example.com/apoyo")).toBeTruthy();
    expect(container.querySelector("a")).toBeNull();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Copiar la dirección: Código fuente" }));
    });
    expect(writeText).toHaveBeenLastCalledWith("https://example.com/codigo");
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Copiar la dirección: Apoya el proyecto" }));
    });
    expect(writeText).toHaveBeenLastCalledWith("https://example.com/apoyo");
  });
});

describe("Licencias de terceros (pantalla)", () => {
  const DATA: ThirdParty = {
    target: "x86_64-pc-windows-msvc",
    locks: { npm: "", cargo: "" },
    components: [
      { source: "npm", name: "alfa", version: "1.0.0", license: "MIT", repository: "https://example.com/alfa", texts: [0] },
      { source: "npm", name: "beta", version: "2.0.0", license: "ISC", repository: null, texts: [1, 0] },
      { source: "cargo", name: "gamma", version: "3.0.0", license: "MPL-2.0", repository: null, authors: "Ana", texts: [] },
      // No es de la interfaz ni del núcleo: no entra en la cuenta, pero sale en la lista.
      { source: "microsoft", name: "delta", version: "14", license: "Microsoft", repository: null, texts: [0] },
    ],
    texts: ["Texto MIT", "Texto ISC"],
  };

  it("plegado no carga nada; al abrir, resumen, lista, búsqueda y textos", async () => {
    const load = vi.fn(() => Promise.resolve(DATA));
    render(<ThirdPartyLicenses load={load} />);
    expect(load).not.toHaveBeenCalled();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Ver licencias" }));
    });
    expect(screen.getByText(/^3 componentes .*: 2 de la interfaz \(npm\) y 1 del núcleo \(Rust\)/)).toBeTruthy();
    const list = screen.getByRole("list", { name: "Licencias de terceros" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(4);

    fireEvent.click(screen.getByRole("button", { name: /^beta 2\.0\.0/ }));
    expect(screen.getByText("Texto ISC").getAttribute("lang")).toBe("en");
    expect(screen.getByText("Texto MIT")).toBeTruthy();

    // Sin texto publicado: se dice, con los autores; no se inventa uno.
    fireEvent.click(screen.getByRole("button", { name: /^gamma 3\.0\.0/ }));
    expect(screen.getByText("El paquete publicado no incluye el texto de su licencia.")).toBeTruthy();
    expect(screen.getByText("Autores: Ana")).toBeTruthy();

    const search = screen.getByRole("searchbox", { name: "Buscar por nombre o licencia" });
    fireEvent.change(search, { target: { value: "mpl" } });
    expect(within(list).getAllByRole("listitem")).toHaveLength(1);
    expect(within(list).getByText("gamma 3.0.0")).toBeTruthy();
    fireEvent.change(search, { target: { value: "nada de esto" } });
    expect(screen.getByText("Ningún componente coincide.")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Ocultar licencias" }));
    expect(screen.queryByRole("searchbox")).toBeNull();
  });

  it("si no se pueden cargar, lo dice", async () => {
    render(<ThirdPartyLicenses load={() => Promise.reject(new Error("x"))} />);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Ver licencias" }));
    });
    expect(screen.getByRole("alert").textContent).toBe("No se pudieron cargar las licencias.");
  });
});

describe("Ajustes en inglés", () => {
  it("todos los textos nuevos salen traducidos", async () => {
    installReducedMotion(true);
    save({ language: "en" });
    const { container } = open();
    expect(screen.getByRole("group", { name: "Mode at startup" })).toBeTruthy();
    expect(screen.getByRole("group", { name: "Animations" })).toBeTruthy();
    expect(screen.getByText(/Your computer has them turned off/)).toBeTruthy();
    expect(screen.getByText("Source code")).toBeTruthy();
    expect(screen.getByText(PROJECT_LINKS.repository!)).toBeTruthy();
    expect(screen.getByText("Licence: MIT")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Show licences" })).toBeTruthy();
    // «Español» es el nombre del idioma, en su propio idioma a propósito.
    expect((container.textContent ?? "").replace("Español", "")).not.toMatch(/[áéíóúñ¿¡«»]/i);
  });

  it("sin dirección también se dice en inglés", () => {
    save({ language: "en" });
    render(
      <PreferencesProvider>
        <I18nProvider>
          <AboutCard links={{ repository: null, donations: null }} />
        </I18nProvider>
      </PreferencesProvider>,
    );
    expect(screen.getByText("There is no public link yet.")).toBeTruthy();
  });
});

describe("«Al abrir ForJalAI»", () => {
  const toggle = () => screen.getByRole("switch", { name: "Arrancar el motor al abrir" });

  it("viene puesto; apagarlo se guarda, y sigue apagado al volver", () => {
    save({});
    open();
    expect(toggle().getAttribute("aria-checked")).toBe("true");
    fireEvent.click(toggle());
    expect(toggle().getAttribute("aria-checked")).toBe("false");
    expect(stored()).toMatchObject({ autoStart: false, autoStartChosen: true });
    cleanup();
    open();
    expect(toggle().getAttribute("aria-checked")).toBe("false");
  });

  it("el apagado de antes, que nadie eligió, no cuenta; un valor raro, tampoco", () => {
    for (const saved of [{ autoStart: false }, { autoStart: "no", autoStartChosen: true }]) {
      save(saved);
      open();
      expect(toggle().getAttribute("aria-checked"), JSON.stringify(saved)).toBe("true");
      cleanup();
    }
  });
});
