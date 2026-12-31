/**
 * Al volver a abrir ForJalAI tras un fallo (T16): qué pasó, sin alarmar ni tecnicismos en Sencillo, y
 * el informe a un clic. Los textos salen de lo que serializa Rust (golden `closing_last`).
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));

import closingGolden from "../../lib/__tests__/fixtures/closing_last.golden.json";
import { I18nProvider } from "../../i18n/I18nProvider";
import { isClosing, type ClosingDto } from "../../lib/closing";
import { PreferencesProvider } from "../../lib/preferences";
import { ClosingNotice } from "../ClosingNotice";

const [OWN, NATIVE, MEMORY, WINDOW, UNKNOWN] = closingGolden as unknown as ClosingDto[];
const TITLE = "La última vez, ForJalAI se cerró de repente";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  invokeMock.mockReset();
});
afterEach(cleanup);

async function open(last: unknown, preferences: object = {}) {
  invokeMock.mockImplementation(async (command: string) => {
    if (command !== "closing_last") throw new Error(command);
    return last;
  });
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language: "es", ...preferences }));
  const onReport = vi.fn();
  render(
    <PreferencesProvider>
      <I18nProvider>
        <ClosingNotice onReport={onReport} />
      </I18nProvider>
    </PreferencesProvider>,
  );
  // Lo que tarda Rust en contestar, y en pintarse.
  await vi.waitFor(() => expect(invokeMock).toHaveBeenCalled());
  await act(async () => void (await new Promise((done) => setTimeout(done, 0))));
  return onReport;
}
const notice = () => screen.queryByRole("complementary", { name: TITLE });

describe("por qué se cerró la vez anterior", () => {
  it("si se cerró bien, no dice nada; y con algo que no se entiende, tampoco", async () => {
    await open(null);
    expect(notice()).toBeNull();
    cleanup();
    // De una forma que se podría pintar, pero que no es la acordada.
    await open({ ...OWN, atMs: "ayer" });
    expect(notice()).toBeNull();
  });

  it("cada causa con sus palabras, y que no se ha perdido nada", async () => {
    for (const [last, said] of [
      [OWN, "Fue un fallo de ForJalAI."],
      [NATIVE, "Falló algo que no es de ForJalAI: de Windows o de la tarjeta gráfica."],
      [MEMORY, "La ventana dejó de funcionar porque el equipo se quedó sin memoria."],
      [WINDOW, "La ventana dejó de funcionar."],
      [UNKNOWN, "Se cerró de golpe, sin tiempo de apuntar por qué. Pasa si el equipo se queda sin memoria o si se cierra desde el Administrador de tareas."],
    ] as const) {
      expect(isClosing(last)).toBe(true);
      await open(last);
      expect(await screen.findByText(`${said} Tus conversaciones están guardadas.`)).toBeTruthy();
      cleanup();
    }
  });

  it("dónde falló, solo en Avanzado", async () => {
    await open(NATIVE);
    await screen.findByText(TITLE);
    expect(screen.queryByText(/0xC0000005/)).toBeNull();
    cleanup();
    await open(NATIVE, { userMode: "advanced", startMode: "advanced" });
    expect(await screen.findByText("0xC0000005 en amdxc64.dll")).toBeTruthy();
  });

  it("«Entendido» lo quita; «Ver el informe» lo quita y lleva a él", async () => {
    const first = await open(OWN);
    fireEvent.click(await screen.findByRole("button", { name: "Entendido" }));
    expect(notice()).toBeNull();
    expect(first).not.toHaveBeenCalled();
    cleanup();
    const second = await open(OWN);
    fireEvent.click(await screen.findByRole("button", { name: "Ver el informe" }));
    expect(notice()).toBeNull();
    expect(second).toHaveBeenCalledTimes(1);
  });

  it("en inglés", async () => {
    await open(UNKNOWN, { language: "en" });
    expect(await screen.findByText("Last time, ForJalAI closed unexpectedly")).toBeTruthy();
    expect(screen.getByText(/from the Task Manager\. Your conversations are saved\.$/)).toBeTruthy();
  });

  it("los avisos de la esquina salen de uno en uno: juntos taparían media ventana", () => {
    const relative = "../AppShell.css";
    const css = readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
    expect(css).toMatch(/\.law-offers > :not\(:first-child\) \{\s*display: none;/);
  });
});
