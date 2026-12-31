/** T9 · fase 2 — Lo que serializa Rust de las aplicaciones pasa las comprobaciones de la
 *  interfaz, y lo que no tiene esa forma, no. */
import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));

import {
  appAbout,
  appAdd,
  appRead,
  appSizes,
  appsList,
  folderName,
  isApps,
  isPermission,
  isUsable,
  shownArgs,
  storedArgs,
  toolsSize,
  type AppDto,
  type AppsDto,
} from "../apps";
import { isInferenceEvent } from "../inference";
import golden from "./fixtures/apps.golden.json";

beforeEach(() => invokeMock.mockReset());
const answer = (value: unknown) => invokeMock.mockResolvedValueOnce(value);
const list = golden.list as unknown as AppsDto;

describe("contrato con Rust", () => {
  it("lo que serializa Rust se entiende entero", async () => {
    answer(golden.list);
    expect((await appsList()).apps.map(({ state }) => state)).toEqual([
      "ready",
      "installing",
      "unfinished",
      "changed",
      "unconfirmed",
      "noTools",
    ]);
    answer(golden.found);
    expect((await appRead("x")).map(({ index }) => index)).toEqual([0, null]);
    answer(golden.about);
    expect((await appAbout(0)).retired).toBe(true);
    answer(golden.added);
    expect((await appAdd({ kind: "ready", which: "documents" })).id).toBe("documentos");
    answer(golden.sizes);
    expect((await appSizes("documentos"))?.shared).toBe(40);
    expect(golden.events.every(isInferenceEvent)).toBe(true);
  });

  it("lo que no tiene esa forma no se usa", async () => {
    const bad = (change: (value: Record<string, never>) => void): unknown => {
      const copy = structuredClone(golden.list) as unknown as { apps: Record<string, never>[] };
      change(copy.apps[0]!);
      return copy;
    };
    const wrong: unknown[] = [
      null,
      {},
      bad((app) => Object.assign(app, { state: "otra" })),
      bad((app) => Object.assign(app, { ramBytes: -1 })),
      bad((app) => Object.assign(app, { folders: [{ path: "C:\\x", access: "todo" }] })),
      bad((app) => Object.assign(app, { origin: { kind: "npm" } })),
      bad((app) => Object.assign(app, { tools: [{ name: "x" }] })),
    ];
    for (const value of wrong) expect(isApps(value)).toBe(false);
    answer({ apps: [] });
    await expect(appsList()).rejects.toThrow("El backend devolvió una aplicación");
    const { permission } = golden.events[1]!;
    expect(isPermission(permission)).toBe(true);
    expect(isPermission({ ...permission, arguments: "x" })).toBe(false);
    // El de ejecutar algo del proyecto (T10, fase 1), y uno que no se conoce.
    expect(isPermission({ ...permission, kind: "run" })).toBe(true);
    expect(isPermission({ ...permission, kind: "otra" })).toBe(false);
  });
});

describe("lógica", () => {
  it("la que ha cambiado sigue valiendo si le queda alguna herramienta", () => {
    const [ready] = list.apps as [AppDto];
    expect(isUsable(ready)).toBe(true);
    const [tool] = ready.tools;
    const changed = { ...tool!, name: "otra", changed: { gone: true, hunks: [] } };
    expect(isUsable({ ...ready, state: "changed", tools: [tool!, changed] })).toBe(true);
    expect(isUsable({ ...ready, state: "changed", tools: [changed] })).toBe(false);
    expect(isUsable({ ...ready, state: "unconfirmed" })).toBe(false);
  });

  it("lo que cuesta que haya alguna solo se cuenta una vez", () => {
    const tools = [
      { name: "a", tokens: 300 },
      { name: "b", tokens: 200 },
    ];
    expect(toolsSize(tools, null)).toBe(500);
    expect(toolsSize(tools, { tokens: { a: 100, b: 90 }, shared: 40 })).toBe(150);
    expect(toolsSize([], { tokens: {}, shared: 40 })).toBe(0);
  });

  it("los datos de una llamada se enseñan enteros, y los guardados se vuelven a leer", () => {
    expect(shownArgs({ q: "uno\ndos", n: 5, si: { a: [1] } })).toEqual([
      { name: "q", value: "uno\ndos" },
      { name: "n", value: "5" },
      { name: "si", value: '{\n  "a": [\n    1\n  ]\n}' },
    ]);
    expect(storedArgs('{"q":"x"}')).toEqual({ q: "x" });
    for (const bad of [null, undefined, "", "[1]", "{"]) expect(storedArgs(bad)).toBeNull();
  });

  it("una carpeta se conoce por su último trozo", () => {
    expect(folderName("C:\\Trabajo\\Contratos")).toBe("Contratos");
    expect(folderName("C:\\Trabajo\\Contratos\\")).toBe("Contratos");
    expect(folderName("D:")).toBe("D:");
  });
});
