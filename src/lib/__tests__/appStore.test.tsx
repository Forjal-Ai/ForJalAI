/** T9 · fase 2b — Cuándo se vuelve a mirar sola la lista de aplicaciones: solo mientras algo
 *  se instala o hay alguna en marcha a la vista. En reposo, nunca. */
import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));

import { app, FakeApps } from "../../features/apps/__tests__/fakeApps";
import type { AppDto } from "../apps";
import { getAppStore, resetAppStoreForTests, useAppsWatch } from "../appStore";

let rust: FakeApps;
let hidden = false;
beforeEach(() => {
  vi.useFakeTimers();
  hidden = false;
  vi.spyOn(document, "hidden", "get").mockImplementation(() => hidden);
  rust = new FakeApps();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args = {}) => rust.answer(command, args));
  resetAppStoreForTests();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

/** Las veces que se pregunta en un minuto, con esa aplicación en la lista. */
async function asked(one: Partial<AppDto>, enabled = true): Promise<number> {
  rust.list = [app("notas", one)];
  await act(() => getAppStore().load());
  const before = rust.of("apps_list").length;
  renderHook(() => useAppsWatch(enabled));
  await act(() => vi.advanceTimersByTimeAsync(60_000));
  return rust.of("apps_list").length - before;
}

describe("volver a mirar sola", () => {
  it("en reposo, nunca", async () => {
    expect(await asked({})).toBe(0);
  });

  it("mientras se instala, a menudo; con una en marcha, de vez en cuando", async () => {
    const installing = { stage: "package" as const, received: 0, total: 1 };
    expect(await asked({ state: "installing", installing })).toBe(120);
    cleanup();
    expect(await asked({ ramBytes: 1 })).toBe(6);
  });

  it("si no se ve la pestaña o la ventana, tampoco", async () => {
    expect(await asked({ ramBytes: 1 }, false)).toBe(0);
    hidden = true;
    expect(await asked({ ramBytes: 1 })).toBe(0);
  });

  it("y para en cuanto deja de hacer falta", async () => {
    rust.list = [app("notas", { ramBytes: 1 })];
    await act(() => getAppStore().load());
    renderHook(() => useAppsWatch(true));
    rust.list = [app("notas")];
    await act(() => vi.advanceTimersByTimeAsync(10_000));
    const before = rust.of("apps_list").length;
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(rust.of("apps_list").length).toBe(before);
  });
});
