/** Arrancar sabiendo que irá muy despacio (decisión 199): qué se acepta, y qué se le dice a Rust. */
import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { acceptSlowStart, acceptedSlowStart, slowStartOf } from "../slowStart";
import { strataServiceStart } from "../strataService";
import { supervisorStatus } from "./inferenceTestKit";

const KEY = "law.slowStart.v1";
const DISK = "strataServe.slow.allOnDisk";
const TIGHT = "strataServe.slow.tightRam";

beforeEach(() => {
  localStorage.clear();
  invokeMock.mockReset();
  invokeMock.mockResolvedValue(supervisorStatus({ state: "starting", active: true, generation: 2 }));
});

describe("lo que se ha aceptado", () => {
  it("va con cada configuración, y solo el último aviso", () => {
    expect(acceptedSlowStart("a")).toBeNull();
    acceptSlowStart({ profileId: "a", warning: DISK });
    acceptSlowStart({ profileId: "b", warning: TIGHT });
    expect([acceptedSlowStart("a"), acceptedSlowStart("b"), acceptedSlowStart("c")]).toEqual([DISK, TIGHT, null]);
    acceptSlowStart({ profileId: "a", warning: TIGHT });
    expect(acceptedSlowStart("a")).toBe(TIGHT);
  });

  it("lo que no se entiende es como no haber aceptado nada, y no impide aceptar", () => {
    for (const stored of ["{roto", "null", "[]", '"a"', '{"a":1}', '{"a":null}']) {
      localStorage.setItem(KEY, stored);
      expect(acceptedSlowStart("a"), stored).toBeNull();
      acceptSlowStart({ profileId: "a", warning: DISK });
      expect(acceptedSlowStart("a"), stored).toBe(DISK);
    }
  });

  it("sin dónde guardarlo no se rompe nada: volverá a preguntar", () => {
    const full = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("lleno", "QuotaExceededError");
    });
    expect(() => acceptSlowStart({ profileId: "a", warning: DISK })).not.toThrow();
    full.mockRestore();
    expect(acceptedSlowStart("a")).toBeNull();
  });
});

describe("al arrancar", () => {
  it("se dice qué se aceptó con esa configuración, y nada si no se aceptó", async () => {
    acceptSlowStart({ profileId: "a", warning: DISK });
    await strataServiceStart("a");
    await strataServiceStart("b");
    expect(invokeMock.mock.calls).toEqual([
      ["strata_service_start", { profileId: "a", accepted: DISK }],
      ["strata_service_start", { profileId: "b" }],
    ]);
  });

  it("solo es una pregunta si Rust lo dice; lo demás son fallos", () => {
    const rejection = (code: string) => ({ code, message: { code: DISK, params: {} }, issues: [] });
    expect(slowStartOf(rejection("slowStart"), "a")).toEqual({ profileId: "a", warning: DISK });
    for (const other of [rejection("insufficientMemory"), rejection("portOccupied"), new Error("x"), "slowStart", null]) {
      expect(slowStartOf(other, "a")).toBeNull();
    }
  });
});
