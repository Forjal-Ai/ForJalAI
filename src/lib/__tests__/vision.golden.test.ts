/** Qué modelos ven imágenes: lo que serializa Rust (`llama/vision.rs`) pasa la guarda. */
import { afterEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "./fixtures/llama_vision_profiles.golden.json";
import { isProfileVision, visionProfiles } from "../vision";

afterEach(() => invokeMock.mockReset());

describe("llama_vision_profiles", () => {
  it("se lee tal cual lo manda Rust", async () => {
    invokeMock.mockResolvedValue(golden);
    const [ready, missing] = await visionProfiles();
    expect(ready).toEqual({
      profileId: "llama_ornith",
      modelName: "Ornith 1.5 9B",
      packId: "Ornith-1.5-9B-Q4_K_M+vision",
      bytes: 921_704_672,
      ready: true,
      smallPrint: true,
    });
    expect(missing).toEqual({ ...ready, ready: false });
  });

  it("si le falta algo, no vale", async () => {
    for (const key of Object.keys(golden[0]!)) {
      const { [key]: _, ...rest } = golden[0] as Record<string, unknown>;
      expect(isProfileVision(rest), key).toBe(false);
    }
    for (const wrong of [null, "", 3, [null]]) {
      invokeMock.mockResolvedValue(wrong);
      await expect(visionProfiles()).rejects.toThrow("qué modelos ven imágenes");
    }
  });
});
