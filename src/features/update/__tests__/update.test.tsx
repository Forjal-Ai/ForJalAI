/**
 * Versiones nuevas de ForJalAI (T16): el aviso sale siempre que hay una, decide el usuario, y Ajustes
 * dice cómo está. Los datos salen de lo que serializa Rust (golden `app_update`).
 */
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, busy } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  busy: { download: false, answer: false },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class { onmessage?: (message: unknown) => void; },
}));
vi.mock("../../downloads/DownloadsProvider", () => ({
  useOptionalDownloads: () => ({ active: busy.download ? {} : null }),
}));
vi.mock("../../../lib/turnElsewhere", () => ({ useAnyTurn: () => busy.answer }));

import golden from "../../../lib/__tests__/fixtures/app_update.golden.json";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { isAppUpdate, isAppUpdateProgress, type AppUpdateDto } from "../../../lib/appUpdate";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { UpdateNotice } from "../UpdateNotice";
import { UpdateProvider } from "../UpdateProvider";
import { UpdateRow } from "../UpdateRow";

const samples = golden as unknown as {
  quiet: AppUpdateDto;
  newer: AppUpdateDto;
  problems: AppUpdateDto["problem"][];
  errors: { code: string; message: object }[];
  progress: object;
};
const QUIET: AppUpdateDto = { ...samples.quiet, enabled: true };
const NEWER: AppUpdateDto = { ...samples.newer, enabled: true };
const TITLE = "Hay una versión nueva de ForJalAI";

/** Lo que contesta Rust. */
let known: AppUpdateDto;
let loaded: boolean;
/** La descarga: se resuelve o se rechaza desde la prueba. */
let running: { say: (message: unknown) => void; done: () => void; fail: (error: unknown) => void } | null;
const calls = () => invokeMock.mock.calls.map(([command, args]) => [command, args?.asked] as const);
const asked = () => calls().filter(([command]) => command === "app_update_check");

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  known = NEWER;
  loaded = false;
  running = null;
  busy.download = false;
  busy.answer = false;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "supervisor_status":
        return supervisorStatus(loaded ? {} : { state: "stopped", active: false, profileId: null, pid: null });
      case "app_update_get":
      case "app_update_check":
        return known;
      case "app_update_install":
        return new Promise<void>((resolve, reject) => {
          const channel = args?.onProgress as { onmessage?: (message: unknown) => void };
          running = { say: (message) => channel.onmessage?.(message), done: resolve, fail: reject };
        });
      case "app_update_cancel":
      case "project_page_open":
        return null;
      default:
        throw new Error(`sin guion: ${command}`);
    }
  });
});
afterEach(cleanup);

async function open(preferences: object = {}) {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language: "es", ...preferences }));
  render(
    <PreferencesProvider>
      <I18nProvider>
        <SupervisorStatusProvider>
          <UpdateProvider>
            <UpdateNotice />
            <main>
              <UpdateRow />
            </main>
          </UpdateProvider>
        </SupervisorStatusProvider>
      </I18nProvider>
    </PreferencesProvider>,
  );
  await waitFor(() => expect(invokeMock.mock.calls.length).toBeGreaterThan(1));
  await act(async () => undefined);
}
const notice = () => screen.queryByRole("complementary", { name: TITLE });
const inNotice = (name: string) => {
  const found = [...notice()!.querySelectorAll("button")].find((it) => it.textContent === name);
  if (found === undefined) throw new Error(`sin botón «${name}»`);
  return found;
};
const row = () => screen.getByRole("main").textContent ?? "";
const press = (button: HTMLElement) => act(async () => void fireEvent.click(button));

describe("contrato con Rust", () => {
  it("lo que manda se reconoce, y lo demás no", () => {
    expect(isAppUpdate(samples.quiet) && isAppUpdate(samples.newer)).toBe(true);
    expect(isAppUpdateProgress(samples.progress)).toBe(true);
    for (const wrong of [
      { ...NEWER, enabled: "sí" },
      { ...NEWER, askedAtMs: undefined },
      { ...NEWER, newer: { ...NEWER.newer!, version: "" } },
      { ...NEWER, newer: { ...NEWER.newer!, setupBytes: -1 } },
      { ...NEWER, problem: "sin conexión" },
      null,
    ]) {
      expect(isAppUpdate(wrong), JSON.stringify(wrong)).toBe(false);
    }
    expect(isAppUpdateProgress({ receivedBytes: 1 })).toBe(false);
  });
});

describe("el aviso", () => {
  it("sin nadie a quien preguntar, ni aviso ni fila", async () => {
    known = { ...NEWER, enabled: false };
    await open();
    expect(notice()).toBeNull();
    expect(row()).toBe("");
  });

  it("al día, no molesta", async () => {
    known = QUIET;
    await open();
    expect(notice()).toBeNull();
    expect(asked()).toEqual([["app_update_check", false]]);
  });

  it("dice de cuál a cuál, y qué va a pasar; no baja nada sin que se lo pidan", async () => {
    await open();
    expect(notice()!.textContent).toContain(
      "Puedes pasar de la 0.1.0 a la 0.2.0. ForJalAI se cerrará un momento y volverá a abrirse; tus conversaciones, ajustes y modelos se quedan como están.",
    );
    expect(notice()!.textContent).not.toContain("cargarlo otra vez");
    expect(calls().some(([command]) => command === "app_update_install")).toBe(false);
  });

  it("con un modelo cargado, avisa de que habrá que cargarlo otra vez", async () => {
    loaded = true;
    await open();
    await waitFor(() =>
      expect(notice()!.textContent).toContain("El modelo que tienes cargado habrá que cargarlo otra vez."),
    );
  });

  it("«Ahora no» lo quita; en Ajustes sigue, y si sale otra más nueva vuelve a avisar", async () => {
    await open();
    await press(inNotice("Ahora no"));
    expect(notice()).toBeNull();
    expect(row()).toContain("Hay una más nueva que la tuya: la 0.2.0");
    known = { ...NEWER, newer: { ...NEWER.newer!, version: "0.3.0" } };
    await press(screen.getByRole("button", { name: "Buscar ahora" }));
    expect(notice()!.textContent).toContain("de la 0.1.0 a la 0.3.0");
  });

  it("y al abrir ForJalAI otra vez, vuelve a salir", async () => {
    await open();
    await press(inNotice("Ahora no"));
    cleanup();
    await open();
    expect(notice()).not.toBeNull();
  });

  it("«Actualizar» descarga, enseña cuánto lleva y dice que se cierra", async () => {
    await open();
    await press(inNotice("Actualizar"));
    act(() => running!.say({ receivedBytes: 4 * 1024 * 1024, totalBytes: 8 * 1024 * 1024 }));
    expect(notice()!.textContent).toContain("Descargando… 4 MB de 8 MB");
    expect(notice()!.querySelector("progress")!.value).toBe(4 * 1024 * 1024);
    // Mientras tanto no se puede quitar de en medio sin pararla.
    expect(notice()!.textContent).not.toContain("Ahora no");
    await act(async () => running!.done());
    expect(notice()!.textContent).toContain("ForJalAI se cierra ahora para actualizarse…");
    expect(notice()!.querySelector("button")).toBeNull();
  });

  it("«Cancelar» la para, y no es un fallo", async () => {
    await open();
    await press(inNotice("Actualizar"));
    await press(inNotice("Cancelar"));
    expect(calls().some(([command]) => command === "app_update_cancel")).toBe(true);
    await act(async () => running!.fail(samples.errors[0]));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(inNotice("Actualizar")).toBeTruthy();
  });

  it("si falla, dice por qué y se puede reintentar", async () => {
    await open();
    await press(inNotice("Actualizar"));
    await act(async () => running!.fail(samples.errors[1]));
    expect(notice()!.textContent).toContain("Lo descargado no es lo que publicó su autor, así que no se ha instalado.");
    await press(inNotice("Reintentar"));
    expect(calls().filter(([command]) => command === "app_update_install")).toHaveLength(2);
  });

  it("espera a que acabe lo que se cortaría: una respuesta o una descarga", async () => {
    busy.answer = true;
    await open();
    expect((inNotice("Actualizar") as HTMLButtonElement).disabled).toBe(true);
    expect(notice()!.textContent).toContain("Podrás actualizar cuando el modelo acabe de contestar.");
    cleanup();
    busy.answer = false;
    busy.download = true;
    await open();
    expect((inNotice("Actualizar") as HTMLButtonElement).disabled).toBe(true);
    expect(notice()!.textContent).toContain("cuando acabe la descarga que hay en marcha");
  });

  it("la copia que no se puede actualizar sola lleva a su página", async () => {
    known = { ...NEWER, newer: { ...NEWER.newer!, setupBytes: null } };
    await open();
    expect(notice()!.textContent).toContain("Esta copia no se puede actualizar sola");
    expect(notice()!.textContent).not.toContain("se cerrará un momento");
    await press(inNotice("Ir a su página"));
    expect(invokeMock).toHaveBeenCalledWith("project_page_open", { page: "download" });
  });

  it("«Qué trae» abre su página en el navegador", async () => {
    await open();
    await press(inNotice("Qué trae"));
    expect(invokeMock).toHaveBeenCalledWith("project_page_open", { page: "download" });
  });
});

describe("cuándo pregunta", () => {
  it("al abrir y al volver a la ventana; lo demás lo decide Rust", async () => {
    await open();
    expect(asked()).toEqual([["app_update_check", false]]);
    await act(async () => void window.dispatchEvent(new Event("focus")));
    expect(asked()).toEqual([["app_update_check", false], ["app_update_check", false]]);
  });

  it("sin el aviso, no pregunta ni avisa; en Ajustes se puede buscar", async () => {
    await open({ checkUpdates: false });
    await act(async () => void window.dispatchEvent(new Event("focus")));
    expect(asked()).toEqual([]);
    expect(notice()).toBeNull();
    await press(screen.getByRole("button", { name: "Buscar ahora" }));
    expect(asked()).toEqual([["app_update_check", true]]);
  });

  it("se elige en Ajustes, y se recuerda", async () => {
    await open();
    const toggle = screen.getByRole("switch", { name: "Avisar cuando haya una versión nueva" });
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    await press(toggle);
    expect(notice()).toBeNull();
    expect(JSON.parse(localStorage.getItem("law.preferences.v1")!).checkUpdates).toBe(false);
  });
});

describe("la fila de Ajustes", () => {
  it("dice cómo está: la última, sin comprobar, el problema o la nueva con su día", async () => {
    const at = new Date(2026, 11, 30, 18, 35, 2).getTime();
    for (const [state, said] of [
      [{ ...QUIET, askedAtMs: at }, "Tienes la última. Comprobado el 30/12/2026, 18:35:02."],
      [{ ...QUIET, askedAtMs: null }, "Sin comprobar todavía."],
      [{ ...QUIET, problem: samples.problems[0] }, "No hay conexión con GitHub."],
      [{ ...NEWER, newer: { ...NEWER.newer!, publishedAtMs: at } }, "la 0.2.0, del 30/12/2026."],
      [{ ...NEWER, newer: { ...NEWER.newer!, publishedAtMs: null } }, "Hay una más nueva que la tuya: la 0.2.0."],
    ] as [AppUpdateDto, string][]) {
      known = state;
      await open();
      expect(row()).toContain(said);
      cleanup();
    }
  });

  it("en inglés", async () => {
    await open({ language: "en" });
    expect(screen.getByRole("complementary", { name: "There is a new version of ForJalAI" })).toBeTruthy();
    expect(row()).toContain("There is a newer one than yours: 0.2.0");
  });
});
