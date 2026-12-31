/**
 * llama.cpp (T7): la comprobación de los archivos de un perfil con la salida
 * real de Rust (`engines/llama.rs`), y las guardas del perfil.
 */
import { describe, expect, it } from "vitest";
import golden from "./fixtures/llama_profile_check.golden.json";
import { ggufModelLabel, profileTitle } from "../engineDisplay";
import { isLlamaProfileCheck, isLlamaProfileEnvelope, type LlamaProfileEnvelopeDto } from "../llamaService";
import { llamaDuplicateGroups } from "../profileEquivalence";

const envelope = (id: string, change: Partial<LlamaProfileEnvelopeDto["profile"]> = {}): LlamaProfileEnvelopeDto => ({
  schemaVersion: 1,
  createdAtMs: 1,
  updatedAtMs: 1,
  profile: { id, name: id, exePath: "C:\\l\\llama-server.exe", modelPath: "D:\\m\\a.gguf", port: 8080, ...change },
});

describe("llama.cpp", () => {
  it("la guarda acepta lo que serializa Rust y rechaza otras formas", () => {
    for (const check of Object.values(golden)) expect(isLlamaProfileCheck(check)).toBe(true);
    const { ok } = golden;
    expect(isLlamaProfileCheck({ ...ok, model: { ...ok.model, sizeBytes: "1" } })).toBe(false);
    expect(isLlamaProfileCheck({ ...ok, model: undefined })).toBe(false);
    expect(isLlamaProfileCheck({ ...ok, tuning: [{ id: "kv" }] })).toBe(false);
    expect(isLlamaProfileEnvelope(envelope("llama_a"))).toBe(true);
    expect(isLlamaProfileEnvelope(envelope("llama_a", { modelPath: "" }))).toBe(false);
    expect(isLlamaProfileEnvelope(envelope(""))).toBe(false);
  });

  it("el modelo se llama como su archivo, sin el número de parte", () => {
    expect(ggufModelLabel("D:\\m\\Qwen3-Q4_K_M.gguf")).toBe("Qwen3-Q4_K_M");
    expect(ggufModelLabel("D:/m/Qwen3-00001-of-00004.gguf")).toBe("Qwen3");
    expect(profileTitle({ engine: "llama-cpp", model: "Qwen3", engineVersion: null })).toBe("Qwen3 (llama.cpp)");
  });

  it("repetidos: lo mismo salvo el nombre, sin mirar mayúsculas en las rutas", () => {
    const groups = llamaDuplicateGroups(
      [
        envelope("llama_a"),
        envelope("llama_b", { modelPath: "d:\\M\\A.gguf", tuning: {} }),
        envelope("llama_c", { tuning: { kv: "q8_0" } }),
      ],
      ["llama_b"],
    );
    expect(groups.map(({ keep, remove }) => [keep.id, remove.map(({ id }) => id)])).toEqual([["llama_b", ["llama_a"]]]);
  });
});
