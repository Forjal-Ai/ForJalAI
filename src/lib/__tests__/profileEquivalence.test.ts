/** Perfiles equivalentes (T1.8, ajuste 11). */
import { describe, expect, it } from "vitest";
import { newProfileDraft, type StoredProfileDto } from "../profiles";
import type { StrataProfileEnvelopeDto } from "../strataService";
import {
  basaltDuplicateGroups,
  basaltProfilesEquivalent,
  findEquivalentBasalt,
  findEquivalentLlama,
  findEquivalentStrata,
  strataDuplicateGroups,
  strataProfilesEquivalent,
} from "../profileEquivalence";

const ROOT = "C:\\Users\\ficticio\\AppData\\Local\\io.github.forjal-ai.forjalai\\engines\\strata\\0.2.29";
const RUN_CONFIG = "C:\\Users\\ficticio\\AppData\\Local\\Strata\\install\\strata-inkling.json";

function strata(id: string, createdAtMs: number, overrides: object = {}): StrataProfileEnvelopeDto {
  return {
    schemaVersion: 1,
    createdAtMs,
    updatedAtMs: createdAtMs,
    profile: {
      id,
      name: `Strata 0.2.29 · Inkling-2-Mini GSQ-RCO-IQ3_S${id.endsWith("-2") ? " (2)" : ""}`,
      installRoot: ROOT,
      runConfig: RUN_CONFIG,
      family: "inkling-2-mini",
      model: "GSQ-RCO-IQ3_S",
      contextTokens: 32768,
      port: 8080,
      ...overrides,
    },
  };
}

function basalt(id: string, createdAtMs: number, overrides: object = {}): StoredProfileDto {
  return {
    schemaVersion: 1,
    createdAtMs,
    updatedAtMs: createdAtMs,
    profile: {
      ...newProfileDraft(),
      id,
      name: `Basalt · ${id}`,
      exePath: "C:\\Apps\\basalt\\0.7.2\\bin\\basalt.exe",
      modelPath: "D:\\Modelos\\qwen.basalt",
      ...overrides,
    },
  };
}

describe("profileEquivalence", () => {
  it("llama.cpp: mismo motor, modelo, puerto y ajustes; el más antiguo", () => {
    const values = {
      exePath: "C:\\llama\\llama-server.exe",
      modelPath: "D:\\m.gguf",
      port: 8080,
      tuning: { maxContext: 32768 },
    };
    const stored = [3, 1].map((createdAtMs) => ({
      schemaVersion: 1,
      createdAtMs,
      updatedAtMs: createdAtMs,
      profile: { id: `llama_${createdAtMs}`, name: `P${createdAtMs}`, ...values },
    }));
    expect(findEquivalentLlama(stored, values)?.profile.id).toBe("llama_1");
    expect(findEquivalentLlama(stored, { ...values, tuning: { maxContext: 8192 } })).toBeNull();
    expect(findEquivalentLlama(stored, { ...values, modelPath: "D:\\otro.gguf" })).toBeNull();
  });

  it("Strata: equivalentes con distinto id y nombre; rutas sin distinguir mayúsculas ni barras", () => {
    const a = strata("inkling", 1).profile;
    const b = strata("inkling-2", 2, { installRoot: ROOT.toUpperCase().replace(/\\/g, "/") }).profile;
    expect(strataProfilesEquivalent(a, b)).toBe(true);
    expect(strataProfilesEquivalent(a, { ...a, contextTokens: 16384 })).toBe(false);
    expect(strataProfilesEquivalent(a, { ...a, model: "SQ-10" })).toBe(false);
    expect(strataProfilesEquivalent(a, { ...a, port: 8090 })).toBe(false);
    expect(strataProfilesEquivalent(a, { ...a, installRoot: "C:\\Otra\\strata" })).toBe(false);
  });

  it("Basalt: todo cuenta salvo id y nombre; `pleIo` ausente = null", () => {
    const a = basalt("uno", 1).profile;
    const b = { ...basalt("dos", 2).profile, pleIo: undefined };
    expect(basaltProfilesEquivalent(a, { ...a, pleIo: null })).toBe(true);
    expect(basaltProfilesEquivalent(a, b)).toBe(true);
    expect(basaltProfilesEquivalent(a, { ...a, maxContext: a.maxContext + 1 })).toBe(false);
    expect(basaltProfilesEquivalent(a, { ...a, modelPath: "D:\\Modelos\\otro.basalt" })).toBe(false);
  });

  it("encuentra el equivalente más antiguo para reutilizarlo", () => {
    const stored = [strata("inkling-2", 20), strata("inkling", 10), strata("sq10", 5, { model: "SQ-10" })];
    const { id: _id, name: _name, ...values } = stored[0]!.profile;
    expect(findEquivalentStrata(stored, values)?.profile.id).toBe("inkling");
    expect(findEquivalentStrata(stored, { ...values, contextTokens: 8192 })).toBeNull();

    const basaltStored = [basalt("b2", 20), basalt("b1", 10)];
    const draft = { ...basaltStored[0]!.profile, id: "", name: "Propuesto" };
    expect(findEquivalentBasalt(basaltStored, draft)?.profile.id).toBe("b1");
    expect(findEquivalentBasalt([], draft)).toBeNull();
  });

  it("los repetidos conservan el último usado y, si no está, el más antiguo", () => {
    const stored = [
      strata("inkling", 10),
      strata("inkling-2", 20),
      strata("inkling-3", 30),
      strata("inkling-4", 40),
      strata("sq10", 5, { model: "SQ-10" }),
      strata("sq10-2", 6, { model: "SQ-10" }),
      strata("q4", 7, { model: "UD-Q4_K_XL" }),
    ];
    const groups = strataDuplicateGroups(stored, ["inkling-3"]);
    expect(groups).toHaveLength(2);
    const sq10 = groups.find((group) => group.keep.id.startsWith("sq10"))!;
    expect(sq10.keep.id).toBe("sq10");
    expect(sq10.remove.map((ref) => ref.id)).toEqual(["sq10-2"]);
    const inkling = groups.find((group) => group.keep.id.startsWith("inkling"))!;
    // El último usado NUNCA se propone borrar.
    expect(inkling.keep.id).toBe("inkling-3");
    expect(inkling.remove.map((ref) => ref.id)).toEqual(["inkling", "inkling-2", "inkling-4"]);
    // Un perfil sin repetidos no forma grupo.
    expect(groups.some((group) => group.keep.id === "q4")).toBe(false);

    expect(basaltDuplicateGroups([basalt("b1", 1), basalt("b2", 2)], [])[0]?.remove).toEqual([
      { id: "b2", name: "Basalt · b2", createdAtMs: 2 },
    ]);
    expect(basaltDuplicateGroups([basalt("b1", 1)], [])).toEqual([]);
    // Dos protegidos en el mismo grupo (último usado y en marcha): ninguno
    // se propone; si no queda nada que borrar, no hay grupo.
    const both = strataDuplicateGroups(
      [strata("inkling", 10), strata("inkling-2", 20), strata("inkling-3", 30)],
      ["inkling-3", "inkling-2"],
    );
    expect(both[0]?.keep.id).toBe("inkling-2");
    expect(both[0]?.remove.map((ref) => ref.id)).toEqual(["inkling"]);
    expect(
      strataDuplicateGroups([strata("inkling", 10), strata("inkling-2", 20)], ["inkling", "inkling-2"]),
    ).toEqual([]);
  });
});
