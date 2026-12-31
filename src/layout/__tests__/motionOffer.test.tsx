/**
 * T6 · fase 5d — con las animaciones apagadas en el sistema, se pregunta una
 * sola vez si verlas en ForJalAI.
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { I18nProvider } from "../../i18n/I18nProvider";
import { PreferencesProvider } from "../../lib/preferences";
import { MotionOffer } from "../MotionOffer";

const KEY = "law.preferences.v1";
const originalMatchMedia = window.matchMedia;
let reduced = false;
const listeners = new Set<() => void>();

function open() {
  return render(
    <PreferencesProvider>
      <I18nProvider>
        <MotionOffer />
      </I18nProvider>
    </PreferencesProvider>,
  );
}
const offer = () => screen.queryByRole("complementary", { name: "Tu equipo tiene las animaciones apagadas" });
const painted = () => document.documentElement.dataset.lawMotion;
const answer = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

beforeEach(() => {
  localStorage.setItem(KEY, JSON.stringify({ language: "es" }));
  listeners.clear();
  window.matchMedia = ((query: string) => ({
    get matches() {
      return query === "(prefers-reduced-motion: reduce)" && reduced;
    },
    media: query,
    addEventListener: (_: string, fn: () => void) => listeners.add(fn),
    removeEventListener: (_: string, fn: () => void) => listeners.delete(fn),
  })) as unknown as typeof window.matchMedia;
});
afterEach(() => {
  cleanup();
  localStorage.clear();
  window.matchMedia = originalMatchMedia;
});

describe("pregunta de las animaciones", () => {
  it("va arriba: abajo a la derecha tapaba «Enviar» hasta contestarla", () => {
    // En una variable: con el texto a la vista, Vite lo cambia por la URL del recurso.
    const relative = "../AppShell.css";
    const css = readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
    const rule = /\.law-offers \{([^}]*)\}/.exec(css)![1]!;
    expect(rule).toMatch(/\btop: calc\(var\(--law-header-height\)/);
    expect(rule).not.toMatch(/\bbottom:/);
  });

  it("si el sistema las muestra, no pregunta nada", () => {
    reduced = false;
    open();
    expect(offer()).toBeNull();
    reduced = true;
    act(() => listeners.forEach((fn) => fn()));
    expect(offer()).not.toBeNull();
  });

  it("«Verlas en ForJalAI» las enciende al momento y no vuelve a preguntar", () => {
    reduced = true;
    const first = open();
    expect(painted()).toBe("reduced");
    answer("Verlas en ForJalAI");
    expect(painted()).toBe("full");
    expect(offer()).toBeNull();
    first.unmount();
    open();
    expect(painted()).toBe("full");
    expect(offer()).toBeNull();
  });

  it("«Dejarlo así» respeta al sistema y tampoco vuelve a preguntar", () => {
    reduced = true;
    const first = open();
    answer("Dejarlo así");
    expect(painted()).toBe("reduced");
    expect(offer()).toBeNull();
    first.unmount();
    open();
    expect(painted()).toBe("reduced");
    expect(offer()).toBeNull();
  });
});
