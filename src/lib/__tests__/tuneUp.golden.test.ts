/**
 * T12: el contrato de «Afinar para este equipo» con la salida REAL de Rust (golden de
 * `speed_test/tune_up/tests.rs`).
 */
import { describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "./fixtures/tune_up.golden.json";
import { isSpeedTestStatus } from "../speedTest";
import { tuneUps, type TuneUpDto } from "../tuneUp";

const done = (index = 0) => structuredClone(golden.list[index]) as unknown as TuneUpDto;

describe("contrato", () => {
  it("lo que serializa Rust lo cumple", async () => {
    invokeMock.mockResolvedValueOnce(golden.list);
    expect((await tuneUps()).map(({ decision, after }) => [decision, after !== null])).toEqual([
      ["pending", true],
      ["kept", true],
      ["pending", false],
    ]);
    for (const status of Object.values(golden.status)) expect(isSpeedTestStatus(status)).toBe(true);
  });

  it.each<[string, (tune: TuneUpDto) => void]>([
    ["propone algo sin haberlo medido", (it) => void (it.figuresAfter = null)],
    ["una ganancia que no es un número", (it) => void (it.gains[0]!.gainPercent = NaN)],
    ["un resultado de intento desconocido", (it) => void ((it.attempts[0] as { outcome: string }).outcome = "regular")],
    ["un cambio que no es un número", (it) => void ((it.attempts[0]!.changes as { read: unknown }).read = "mucho")],
    ["una decisión desconocida", (it) => void ((it as { decision: string }).decision = "quizá")],
    ["un equipo sin tarjetas apuntadas", (it) => void ((it.machine as { cards: unknown }).cards = null)],
  ])("rechaza: %s", async (_, change) => {
    const bad = done();
    change(bad);
    invokeMock.mockResolvedValueOnce([bad]);
    await expect(tuneUps()).rejects.toThrow("prueba de velocidad con forma inesperada");
  });

  it("rechaza un avance que no entiende", () => {
    const { running } = golden.status.trying;
    const tune = running.tune;
    const status = (change: object) => ({ running: { ...running, tune: { ...tune, ...change } }, last: null });
    expect(isSpeedTestStatus(status({}))).toBe(true);
    expect(isSpeedTestStatus(status({ stage: "otra" }))).toBe(false);
    // Si prueba algo, dice qué.
    expect(isSpeedTestStatus(status({ knob: null }))).toBe(false);
    expect(isSpeedTestStatus({ running: { ...running, tune: undefined }, last: null })).toBe(false);
  });
});
