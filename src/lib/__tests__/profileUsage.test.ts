/** Última vez usado de cada perfil (T1.8, ajuste 12). */
import { beforeEach, describe, expect, it } from "vitest";
import {
  PROFILE_USAGE_STORAGE_KEY,
  readProfileUsage,
  recordProfileUsage,
  usageKey,
} from "../profileUsage";

describe("profileUsage", () => {
  beforeEach(() => localStorage.clear());

  it("anota y relee por motor e identificador", () => {
    expect(readProfileUsage()).toEqual({});
    recordProfileUsage("strata", "perfil-a", 10);
    recordProfileUsage("basalt", "perfil-a", 20);
    recordProfileUsage("strata", "perfil-a", 30);
    expect(readProfileUsage()).toEqual({
      [usageKey("strata", "perfil-a")]: 30,
      [usageKey("basalt", "perfil-a")]: 20,
    });
  });

  it("ignora lo que no tiene forma válida (nunca inventa una fecha)", () => {
    localStorage.setItem(
      PROFILE_USAGE_STORAGE_KEY,
      JSON.stringify({ "strata:ok": 5, "otro:x": 1, "basalt:y": "ayer", "basalt:": 3 }),
    );
    expect(readProfileUsage()).toEqual({ "strata:ok": 5 });
    localStorage.setItem(PROFILE_USAGE_STORAGE_KEY, "no-es-json");
    expect(readProfileUsage()).toEqual({});
  });
});
