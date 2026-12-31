/** Último perfil arrancado (T1.8): guarda estricta y almacén tolerante. */
import { beforeEach, describe, expect, it } from "vitest";
import {
  LAST_LAUNCH_STORAGE_KEY,
  clearLastLaunch,
  isLastLaunch,
  readLastLaunch,
  writeLastLaunch,
} from "../lastLaunch";

beforeEach(() => {
  localStorage.clear();
});

describe("lastLaunch", () => {
  it("guarda y lee el motor y el perfil", () => {
    expect(readLastLaunch()).toBeNull();
    writeLastLaunch({ engine: "strata", profileId: "perfil-1" });
    expect(readLastLaunch()).toEqual({ engine: "strata", profileId: "perfil-1" });
    clearLastLaunch();
    expect(readLastLaunch()).toBeNull();
  });

  it("descarta formas inesperadas y contenido corrupto", () => {
    expect(isLastLaunch({ engine: "llama-cpp", profileId: "x" })).toBe(true);
    expect(isLastLaunch({ engine: "otro", profileId: "x" })).toBe(false);
    expect(isLastLaunch({ engine: "basalt", profileId: "" })).toBe(false);
    expect(isLastLaunch({ engine: "basalt" })).toBe(false);
    localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, "{no es json");
    expect(readLastLaunch()).toBeNull();
    localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine: "otro", profileId: "p" }));
    expect(readLastLaunch()).toBeNull();
  });
});
