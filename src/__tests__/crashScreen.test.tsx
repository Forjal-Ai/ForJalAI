/**
 * Si falla lo de dentro de la ventana, no se queda en blanco (T16): se dice, se apunta para el informe
 * y se puede volver a abrir ForJalAI.
 */
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { CrashScreen } from "../CrashScreen";
import { I18nProvider } from "../i18n/I18nProvider";
import { PreferencesProvider } from "../lib/preferences";

function Broken(): never {
  throw new TypeError("Cannot read properties of undefined (reading 'label')");
}

function open(children = <Broken />, language = "es") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language }));
  return render(
    <PreferencesProvider>
      <I18nProvider>
        <CrashScreen>{children}</CrashScreen>
      </I18nProvider>
    </PreferencesProvider>,
  );
}

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockResolvedValue(null);
  // React escribe el fallo en la consola: aquí se espera.
  vi.spyOn(console, "error").mockImplementation(() => undefined);
});
afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.restoreAllMocks();
});

describe("cuando falla lo de dentro de la ventana", () => {
  it("sin ningún fallo, no está", () => {
    open(<p>lo de siempre</p>);
    expect(screen.getByText("lo de siempre")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("lo dice, lo apunta y ofrece volver a abrir ForJalAI", () => {
    open();
    const page = screen.getByRole("alert");
    expect(page.textContent).toContain("Algo ha fallado en esta ventana");
    expect(page.textContent).toContain("Tus conversaciones están guardadas.");
    const message = "TypeError: Cannot read properties of undefined (reading 'label')";
    expect(invokeMock).toHaveBeenCalledWith("closing_screen_failed", { message });
    expect(screen.getByText(message)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Volver a abrir ForJalAI" }));
    expect(invokeMock).toHaveBeenLastCalledWith("app_reopen");
    const button = screen.getByRole("button", { name: "Cerrando…" }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
  });

  it("si no puede cerrarse sola, dice cómo hacerlo", async () => {
    invokeMock.mockRejectedValue("sin respuesta");
    open();
    fireEvent.click(screen.getByRole("button", { name: "Volver a abrir ForJalAI" }));
    expect(await screen.findByText(/Ciérrala con la X y vuelve a abrirla\./)).toBeTruthy();
    // Y se puede volver a intentar.
    const again = screen.getByRole("button", { name: "Volver a abrir ForJalAI" }) as HTMLButtonElement;
    expect(again.disabled).toBe(false);
  });

  it("en inglés", () => {
    open(<Broken />, "en");
    expect(screen.getByRole("heading").textContent).toBe("Something failed in this window");
    expect(screen.getByRole("button", { name: "Reopen ForJalAI" })).toBeTruthy();
  });

  it("envuelve a la aplicación de verdad", () => {
    const relative = "../main.tsx";
    const main = readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
    const app = main.slice(main.lastIndexOf("<PreferencesProvider>"));
    expect(app.indexOf("<CrashScreen>")).toBeGreaterThan(app.indexOf("<I18nProvider>"));
    expect(app.indexOf("<CrashScreen>")).toBeLessThan(app.indexOf("<App />"));
    expect(app.indexOf("</CrashScreen>")).toBeGreaterThan(app.indexOf("<App />"));
  });
});
