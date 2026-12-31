/**
 * T7, fase 3: el contrato de la prueba de velocidad con la salida REAL de Rust
 * (golden de `speed_test/tests.rs`), y qué se compara con qué.
 */
import { describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "./fixtures/speed_test.golden.json";
import {
  SPEED_TEST_RUN_ID,
  automaticSplit,
  differsBeyondSplit,
  isSpeedTest,
  isSpeedTestRun,
  isSpeedTestStatus,
  speedTestResults,
  withTuning,
  type SpeedTestDto,
} from "../speedTest";
import { supervisorStatus } from "./inferenceTestKit";

const result = (index = 0) => structuredClone(golden.results[index]) as unknown as SpeedTestDto;

describe("contrato", () => {
  it("lo que serializa Rust lo cumple", async () => {
    expect(golden.results).toHaveLength(4);
    for (const sample of golden.results) expect(isSpeedTest(sample)).toBe(true);
    for (const sample of Object.values(golden.status)) expect(isSpeedTestStatus(sample)).toBe(true);
    invokeMock.mockResolvedValueOnce(golden.results);
    expect(await speedTestResults()).toHaveLength(4);
  });

  it("las de antes de medir la reescritura siguen valiendo, y se distinguen (T12)", () => {
    const old = result(3);
    expect([old.currentMethod, old.figuresA.rewrite, old.verdict?.slower]).toEqual([false, null, ["read"]]);
    expect(result().currentMethod).toBe(true);
    expect(isSpeedTest({ ...result(), currentMethod: undefined })).toBe(false);
  });

  it.each<[string, (test: SpeedTestDto) => void]>([
    ["sin cifra de escritura", (r) => void ((r.figuresA as { write: unknown }).write = null)],
    ["velocidad infinita", (r) => void (r.figuresA.write.median = Infinity)],
    ["dos medidas y un solo resultado", (r) => void (r.figuresB = null)],
    ["comparación sin veredicto", (r) => void (r.verdict = null)],
    ["gana alguien, pero no se sabe por cuánto", (r) => void (r.verdict!.gainPercent = null)],
    ["un estado de la caché desconocido", (r) => void ((r.a as { cache: string }).cache = "tibia")],
  ])("rechaza: %s", async (_, change) => {
    const bad = result();
    change(bad);
    invokeMock.mockResolvedValueOnce([bad]);
    await expect(speedTestResults()).rejects.toThrow("prueba de velocidad con forma inesperada");
  });

  it("rechaza un estado que no entiende", () => {
    const { running } = golden.status.running;
    expect(isSpeedTestStatus({ running: { ...running, step: "otra" }, last: null })).toBe(false);
    expect(isSpeedTestStatus({ running: { ...running, side: "c" }, last: null })).toBe(false);
    expect(isSpeedTestStatus({ running: null })).toBe(false);
  });
});

describe("qué se compara", () => {
  it("el reparto automático conserva lo que no es reparto", () => {
    expect(automaticSplit({ gpuLayers: 1, moeStore: "allRam", maxContext: 8192, kv: "q8_0" })).toEqual({
      maxContext: 8192,
      kv: "q8_0",
    });
    expect(automaticSplit({ maxContext: 8192 })).toBeNull();
    expect(automaticSplit({})).toBeNull();
  });

  it("dice si cambia algo más que el reparto", () => {
    const { a } = result();
    expect(differsBeyondSplit(a, { ...a, tuning: {} })).toBe(false);
    expect(differsBeyondSplit(a, { ...a, tuning: { ...a.tuning, kv: "q4_0" } })).toBe(true);
    // El motor eligió otro contexto por su cuenta.
    expect(differsBeyondSplit(a, { ...a, contextTokens: 4096 })).toBe(true);
  });

  it("al guardar sin ajustes no se escribe la clave", () => {
    const profile = { id: "x", name: "x", exePath: "e", modelPath: "m", port: 8080, tuning: { gpuLayers: 1 } };
    expect("tuning" in withTuning(profile, {})).toBe(false);
    expect(withTuning(profile, { kv: "q8_0" }).tuning).toEqual({ kv: "q8_0" });
  });

  it("el motor de una prueba no se confunde con el de un perfil", () => {
    expect(isSpeedTestRun(supervisorStatus({ active: true, profileId: SPEED_TEST_RUN_ID }))).toBe(true);
    expect(isSpeedTestRun(supervisorStatus({ active: false, profileId: SPEED_TEST_RUN_ID }))).toBe(false);
    expect(isSpeedTestRun(supervisorStatus({ active: true, profileId: "llama_mio" }))).toBe(false);
    expect(isSpeedTestRun(null)).toBe(false);
  });
});
