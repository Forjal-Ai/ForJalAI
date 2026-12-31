import { describe, expect, it } from "vitest";
import golden from "./fixtures/llama_versions.golden.json";
import { isLlamaVersions } from "../llamaVersions";

/** Lo escribe `golden_de_las_versiones` (llama/versions/tests.rs). */
describe("contrato de las versiones de llama.cpp", () => {
  it("la guarda acepta lo que escribe Rust, con los cuatro casos de un modelo", () => {
    expect(isLlamaVersions(golden)).toBe(true);
    expect(golden.models.map(({ newer }) => newer)).toEqual(["next", null, "failed", "chosen"]);
    expect(golden.models.map(({ news }) => news)).toEqual([false, false, true, false]);
    expect(golden.installed.map(({ version }) => version)).toEqual(["1.3.0", "1.2.0"]);
  });

  it("y rechaza lo que no lo es", () => {
    const model = golden.models[0]!;
    const one = golden.installed[0]!;
    for (const wrong of [
      null,
      [],
      { ...golden, installed: null },
      { ...golden, models: undefined },
      { ...golden, installed: [{ ...one, bytes: -1 }] },
      { ...golden, installed: [{ ...one, version: "" }] },
      { ...golden, models: [{ ...model, newer: "otra" }] },
      { ...golden, models: [{ ...model, news: "sí" }] },
      { ...golden, models: [{ ...model, profileId: "" }] },
    ]) {
      expect(isLlamaVersions(wrong), JSON.stringify(wrong)).toBe(false);
    }
  });
});
