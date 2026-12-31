/**
 * Ajustes finos: el contrato con lo que publica Rust (`tuning_options`), un
 * texto para cada ajuste y opción en los dos idiomas, y la edición.
 */
import { describe, expect, it } from "vitest";
import golden from "./fixtures/tuning_options.golden.json";
import { EN, ES } from "../../i18n";
import { basaltProfilesEquivalent, strataProfilesEquivalent } from "../profileEquivalence";
import { newProfileDraft } from "../profiles";
import {
  isBasaltTuning,
  isKnob,
  keepOffered,
  knobApplies,
  parseAmount,
  sameTuning,
  setTuning,
  storedTuning,
  type KnobDto,
} from "../tuning";

const strata = golden.strata as unknown as Record<string, KnobDto[]>;
const llama = golden.llama as unknown as Record<"moe" | "dense", KnobDto[]>;
const all = [...Object.values(strata), ...Object.values(llama), ...Object.values(golden.basalt).map(({ knobs }) => knobs as unknown as KnobDto[])];

describe("contrato con Rust", () => {
  it("las guardas aceptan lo que serializa Rust y rechazan otras formas", () => {
    for (const knobs of all) for (const knob of knobs) expect(isKnob(knob), knob.id).toBe(true);
    for (const options of Object.values(golden.basalt)) expect(isBasaltTuning(options)).toBe(true);
    const knob = strata.inkling2_loop![0]!;
    expect(isKnob({ ...knob, group: "otro" })).toBe(false);
    expect(isKnob({ ...knob, control: { kind: "slider" } })).toBe(false);
    expect(isBasaltTuning({ ...golden.basalt.unknown, knobs: [{}] })).toBe(false);
  });

  it.each([ES, EN])("cada ajuste y cada opción tienen texto ($language)", ({ t }) => {
    for (const knobs of all) {
      for (const { id, control } of knobs) {
        const text = t.tuning.knobs[id];
        expect(text?.label, id).toBeTruthy();
        expect(text?.hint, id).toBeTruthy();
        if (control.kind !== "choice") continue;
        for (const option of control.options) expect(text?.options?.[option], `${id}.${option}`).toBeTruthy();
      }
    }
  });
});

describe("llama.cpp", () => {
  it("lo de los expertos solo sale en un modelo que los tiene", () => {
    const experts = (knobs: KnobDto[]) => knobs.filter(({ group }) => group === "experts").length;
    expect(experts(llama.moe)).toBeGreaterThan(0);
    expect(experts(llama.dense)).toBe(0);
    // Las capas solo se piden al dejar en la RAM las de algunas.
    expect(setTuning({ moeStore: "layersRam", moeLayers: 20 }, llama.moe, "moeStore", "allRam")).toEqual({
      moeStore: "allRam",
    });
  });
});

describe("edición", () => {
  const inkling = strata.inkling2_loop!;

  it("un ajuste ausente es automático y cambiar uno retira los que dejan de valer", () => {
    const ram = setTuning({}, inkling, "expertRamGb", 6);
    expect(ram).toEqual({ expertRamGb: 6 });
    const withDisk = setTuning(ram, inkling, "expertStore", "ramSsd");
    expect(Object.keys(withDisk)).toEqual(["expertRamGb", "expertStore"]);
    // Sin RAM para expertos, su cifra no tiene sentido.
    expect(setTuning(withDisk, inkling, "expertStore", "gpuSsd")).toEqual({ expertStore: "gpuSsd" });
    expect(storedTuning(setTuning({ kv: "fp8" }, inkling, "kv", undefined))).toBeUndefined();
  });

  it("al cambiar de modelo se quedan solo los que admite", () => {
    const chosen = { maxContext: 65_536, expertVramGb: 4 };
    expect(keepOffered(chosen, inkling)).toBe(chosen);
    expect(keepOffered(chosen, strata.qwen35moe!)).toEqual({ maxContext: 65_536 });
    const ram = strata.qwen4exp!.find(({ id }) => id === "expertRamGb")!;
    expect(knobApplies(ram, {})).toBe(false);
    expect(knobApplies(ram, { expertStore: "ramSsd" })).toBe(true);
  });

  it("las cifras admiten coma y miles; lo que no es cifra lo rechaza Rust", () => {
    expect(parseAmount(" ", true)).toBeUndefined();
    expect(parseAmount("4,5", true)).toBe(4.5);
    expect(parseAmount("4.5", true)).toBe(4.5);
    expect(parseAmount("65.536", false)).toBe(65_536);
    expect(parseAmount("65536", false)).toBe(65_536);
    expect(parseAmount("4,5", false)).toBe("4,5");
    expect(parseAmount("-1", false)).toBe("-1");
    expect(parseAmount("mucho", true)).toBe("mucho");
  });

  it("dos perfiles con ajustes distintos no son repetidos", () => {
    const basalt = newProfileDraft();
    expect(basaltProfilesEquivalent(basalt, { ...basalt, tuning: {} })).toBe(true);
    expect(basaltProfilesEquivalent(basalt, { ...basalt, tuning: { spec: 4 } })).toBe(false);
    const values = { installRoot: "C:\\s", runConfig: "C:\\r.json", family: "f", model: "m", contextTokens: 1, port: 1 };
    expect(strataProfilesEquivalent(values, { ...values, tuning: {} })).toBe(true);
    expect(strataProfilesEquivalent(values, { ...values, tuning: { kv: "fp8" } })).toBe(false);
    expect(sameTuning({ a: 1, b: 2 }, { b: 2, a: 1 })).toBe(true);
    expect(sameTuning({ a: 1 }, { a: 2 })).toBe(false);
  });
});
