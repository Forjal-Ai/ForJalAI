/**
 * Comprobación de los archivos de un perfil de Strata (T6) con la salida
 * real de Rust (`strata_service.rs`).
 */
import { describe, expect, it } from "vitest";
import golden from "./fixtures/strata_profile_check.golden.json";
import { SLOW_START } from "../slowStart";
import { isStrataProfileCheck } from "../strataService";

describe("strata_profile_check", () => {
  it("la guarda acepta lo que serializa Rust y rechaza otras formas", () => {
    for (const check of golden) expect(isStrataProfileCheck(check)).toBe(true);
    const [good] = golden;
    expect(isStrataProfileCheck({ ...good, config: { ...good!.config, model: "" } })).toBe(false);
    expect(isStrataProfileCheck({ ...good, config: { ...good!.config, contextTokens: "32768" } })).toBe(false);
    expect(isStrataProfileCheck({ ...good, issues: [{ field: "runConfig" }] })).toBe(false);
    expect(isStrataProfileCheck({ ...good, tuning: undefined })).toBe(false);
    expect(isStrataProfileCheck({ ...good, tuning: [{ id: "kv" }] })).toBe(false);
    expect(isStrataProfileCheck({ issues: [] })).toBe(false);
  });

  it("que se vaya a leer del disco es un aviso, no un error, y se reconoce (decisión 199)", () => {
    const slow = golden[3]!;
    expect(slow.issues).toEqual([
      {
        field: "runConfig",
        code: SLOW_START,
        message: { code: "strataServe.slow.allOnDisk", params: {} },
        severity: "warning",
      },
    ]);
    expect(golden.filter(({ issues }) => issues.some(({ code }) => code === SLOW_START))).toEqual([slow]);
  });
});
