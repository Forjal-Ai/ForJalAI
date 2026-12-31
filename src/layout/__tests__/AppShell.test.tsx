/**
 * T3 · fase 4 — modo enfoque del chat en el armazón de la app.
 *
 * Al entrar en AI Workspace (`focus`) el menú se pliega a iconos sin tocar la
 * preferencia guardada; al salir vuelve como estaba. El título de la sección
 * deja de verse pero sigue para lectores de pantalla.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { House, MessagesSquare } from "lucide-react";
import { PreferencesProvider } from "../../lib/preferences";
import { AppShell, type NavItem } from "../AppShell";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const ITEMS: NavItem[] = [
  { id: "home", label: "Inicio", icon: House },
  { id: "playground", label: "AI Workspace", icon: MessagesSquare },
];

function Harness() {
  const [active, setActive] = useState("home");
  return (
    <AppShell
      items={ITEMS}
      activeId={active}
      onNavigate={setActive}
      fill={active === "playground"}
      focus={active === "playground"}
    >
      <p>contenido</p>
    </AppShell>
  );
}

function shell(): HTMLElement {
  return document.querySelector(".law-shell") as HTMLElement;
}

function savedCollapsed(): unknown {
  return JSON.parse(localStorage.getItem("law.preferences.v1") ?? "{}").sidebarCollapsed;
}

function goTo(label: string): void {
  fireEvent.click(screen.getByRole("button", { name: label }));
}

beforeEach(() => localStorage.clear());
afterEach(() => cleanup());

it("cada sección empieza por arriba, no donde se dejó la anterior", () => {
  render(
    <PreferencesProvider>
      <Harness />
    </PreferencesProvider>,
  );
  const content = screen.getByRole("main");
  content.scrollTop = 300;
  goTo("Inicio");
  expect(content.scrollTop).toBe(300);
  goTo("AI Workspace");
  expect(content.scrollTop).toBe(0);
});

describe("ventana estrecha", () => {
  const original = window.matchMedia;
  afterEach(() => {
    window.matchMedia = original;
  });

  /** Ancho de ventana controlable: solo contesta a «max-width». */
  function installWidth(initial: number) {
    let width = initial;
    const listeners = new Set<() => void>();
    window.matchMedia = ((query: string) => ({
      get matches() {
        const max = /max-width: (\d+)px/.exec(query);
        return max !== null && width <= Number(max[1]);
      },
      media: query,
      addEventListener: (_: string, fn: () => void) => listeners.add(fn),
      removeEventListener: (_: string, fn: () => void) => listeners.delete(fn),
    })) as unknown as typeof window.matchMedia;
    return {
      setWidth(next: number) {
        width = next;
        act(() => listeners.forEach((fn) => fn()));
      },
      listenerCount: () => listeners.size,
    };
  }

  it("al ancho mínimo el menú se pliega solo, con sus burbujas y sin botón; al ensanchar vuelve", () => {
    const screenWidth = installWidth(1280);
    const { unmount } = render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    expect(shell().classList.contains("law-shell--collapsed")).toBe(false);
    expect(screen.getByRole("button", { name: "Plegar menú" })).toBeTruthy();

    // 900 px: el ancho mínimo de la ventana (tauri.conf.json).
    screenWidth.setWidth(900);
    expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
    expect(screen.getAllByRole("tooltip", { hidden: true }).map((tip) => tip.textContent)).toEqual([
      "Inicio",
      "AI Workspace",
    ]);
    // Desplegado no cabe: no se ofrece un botón que no haría nada.
    expect(screen.queryByRole("button", { name: "Plegar menú" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Expandir menú" })).toBeNull();
    // Es solo por el ancho: lo guardado no cambia.
    expect(savedCollapsed()).toBe(false);

    screenWidth.setWidth(1024);
    expect(shell().classList.contains("law-shell--collapsed")).toBe(false);
    expect(screen.getByRole("button", { name: "Plegar menú" })).toBeTruthy();
    unmount();
    expect(screenWidth.listenerCount()).toBe(0);
  });

  it("en el enfoque del chat, estrecho sigue plegado aunque se hubiera desplegado a mano", () => {
    const screenWidth = installWidth(1280);
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    goTo("AI Workspace");
    fireEvent.click(screen.getByRole("button", { name: "Expandir menú" }));
    expect(shell().classList.contains("law-shell--collapsed")).toBe(false);
    screenWidth.setWidth(900);
    expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
  });
});

describe("modo enfoque (T3, fase 4)", () => {
  it("al entrar en AI Workspace el menú se pliega solo y al salir vuelve como estaba", () => {
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    expect(shell().classList.contains("law-shell--collapsed")).toBe(false);

    goTo("AI Workspace");
    expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
    // La preferencia guardada no cambia: el plegado es solo del enfoque.
    expect(savedCollapsed()).toBe(false);
    // El título sigue en el documento (lectores de pantalla), oculto a la vista.
    const title = screen.getByRole("heading", { level: 1, name: "AI Workspace" });
    expect(title.classList.contains("law-header__title--hidden")).toBe(true);

    // Plegado, los nombres del menú van en tooltip: se navega por la etiqueta
    // accesible del botón, que sigue siendo el nombre de la sección.
    goTo("Inicio");
    expect(shell().classList.contains("law-shell--collapsed")).toBe(false);
    expect(
      screen.getByRole("heading", { level: 1, name: "Inicio" }).classList.contains(
        "law-header__title--hidden",
      ),
    ).toBe(false);
  });

  it("con el menú ya plegado por el usuario, salir lo deja plegado", () => {
    localStorage.setItem("law.preferences.v1", JSON.stringify({ sidebarCollapsed: true }));
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    goTo("AI Workspace");
    expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
    goTo("Inicio");
    expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
    expect(savedCollapsed()).toBe(true);
  });

  it("dentro del enfoque se puede desplegar a mano, sin guardarlo; al volver a entrar, plegado", () => {
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    goTo("AI Workspace");
    fireEvent.click(screen.getByRole("button", { name: "Expandir menú" }));
    expect(shell().classList.contains("law-shell--collapsed")).toBe(false);
    expect(savedCollapsed()).toBe(false);

    goTo("Inicio");
    goTo("AI Workspace");
    expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
  });
});

describe("menú plegado sin barra de desplazamiento horizontal (T3)", () => {
  it("plegado corta solo el eje horizontal; desplegado no cambia", () => {
    // CSS real del armazón (Vitest no procesa CSS: se lee del disco; la ruta
    // va en una variable para que Vite no reescriba el `new URL`).
    const relative = "../AppShell.css";
    const sheet = document.createElement("style");
    sheet.textContent = readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
    document.head.appendChild(sheet);
    try {
      render(
        <PreferencesProvider>
          <Harness />
        </PreferencesProvider>,
      );
      const nav = () => document.querySelector(".law-sidebar__nav") as HTMLElement;
      expect(getComputedStyle(nav()).overflowX).not.toBe("hidden");
      expect(getComputedStyle(nav()).overflowY).toBe("auto");

      goTo("AI Workspace");
      expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
      expect(getComputedStyle(nav()).overflowX).toBe("hidden");
      expect(getComputedStyle(nav()).overflowY).toBe("auto");
    } finally {
      sheet.remove();
    }
  });
});


describe("marca y tema en el armazón (T3b)", () => {
  it("logo pequeño y nombre arriba del menú; plegado, solo el logo", () => {
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    const brand = document.querySelector(".law-sidebar__brand") as HTMLElement;
    expect(brand.querySelector('svg[data-variant="small"]')).not.toBeNull();
    expect(brand.textContent).toBe("ForJalAI");
    expect(brand.textContent).not.toMatch(/Workbench|Local AI/);
    goTo("AI Workspace");
    expect(shell().classList.contains("law-shell--collapsed")).toBe(true);
    expect(brand.querySelector("svg")).not.toBeNull();
  });

  it("la cabecera ofrece Sistema / Noche / Día (ya no un botón que alterna)", () => {
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    const controls = document.querySelector(".law-header__controls") as HTMLElement;
    const group = screen.getByRole("group", { name: "Tema" });
    expect(controls.contains(group)).toBe(true);
    expect(screen.queryByRole("button", { name: /Cambiar a tema/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Tema: Día" }));
    expect(document.documentElement.dataset.lawTheme).toBe("light");
    expect(JSON.parse(localStorage.getItem("law.preferences.v1") ?? "{}").theme).toBe("light");
  });
});

describe("cabecera única del chat y burbujas laterales (T3b, fase 3)", () => {
  it("en el enfoque la cabecera de la app no lleva controles (los pone el chat); fuera, sí", () => {
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    expect(screen.getByRole("group", { name: "Modo de usuario" })).toBeTruthy();
    goTo("AI Workspace");
    expect(document.querySelector(".law-header")?.classList.contains("law-header--focus")).toBe(
      true,
    );
    expect(screen.queryByRole("group", { name: "Modo de usuario" })).toBeNull();
    expect(screen.queryByRole("group", { name: "Tema" })).toBeNull();
    // El título sigue para lectores de pantalla.
    expect(screen.getByRole("heading", { level: 1, name: "AI Workspace" })).toBeTruthy();
    goTo("Inicio");
    expect(screen.getByRole("group", { name: "Modo de usuario" })).toBeTruthy();
  });

  it("plegado, la burbuja de ayuda sale a la derecha con posición fija (no la recorta la columna)", () => {
    render(
      <PreferencesProvider>
        <Harness />
      </PreferencesProvider>,
    );
    goTo("AI Workspace");
    const button = screen.getByRole("button", { name: "Inicio" });
    button.getBoundingClientRect = () =>
      ({ left: 8, right: 48, top: 100, bottom: 140, width: 40, height: 40, x: 8, y: 100 }) as DOMRect;
    fireEvent.mouseEnter(button);
    const bubble = document.getElementById(button.getAttribute("aria-describedby")!)!;
    expect(bubble.classList.contains("law-tooltip__bubble--right")).toBe(true);
    expect(bubble.classList.contains("law-tooltip__bubble--visible")).toBe(true);
    expect(bubble.style.left).toBe("56px");
    expect(bubble.style.top).toBe("120px");

    // CSS real: la burbuja lateral es `position: fixed`.
    const relative = "../../components/components.css";
    const sheet = document.createElement("style");
    sheet.textContent = readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
    document.head.appendChild(sheet);
    try {
      expect(getComputedStyle(bubble).position).toBe("fixed");
    } finally {
      sheet.remove();
    }
  });
});
