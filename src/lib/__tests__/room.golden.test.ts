/** T12: el contrato de «Hacer sitio» con la salida REAL de Rust (golden de `system/room/tests.rs`). */
import { describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "./fixtures/room.golden.json";
import { isClose, isRoom, roomClose, roomPrograms, shortageOf } from "../room";

describe("contrato", () => {
  it("lo que serializa Rust lo cumple", async () => {
    invokeMock.mockResolvedValueOnce(golden.room);
    expect((await roomPrograms()).programs.map(({ name, windows }) => [name, windows])).toEqual([
      ["Estudio", 1],
      ["navegador", 2],
      ["Razer Synapse", 0],
    ]);
    expect(golden.closed.map(({ outcome }) => outcome)).toEqual(["closed", "asking", "background", "refused"]);
    expect(golden.closed.every(isClose)).toBe(true);
    invokeMock.mockResolvedValueOnce(golden.closed[0]);
    await roomClose("abc");
    expect(invokeMock).toHaveBeenLastCalledWith("room_close", { id: "abc" });
  });

  it("rechaza lo que no entiende", async () => {
    const [one] = golden.room.programs;
    for (const bad of [{ ...one, id: "" }, { ...one, ramBytes: -1 }, { ...one, windows: 1.5 }, { ...one, cardBytes: "x" }])
      expect(isRoom({ ...golden.room, programs: [bad] })).toBe(false);
    invokeMock.mockResolvedValueOnce({ outcome: "forzado", freeRamBytes: 1 });
    await expect(roomClose("abc")).rejects.toThrow("lista de programas con forma inesperada");
  });
});

describe("cuánta memoria falta", () => {
  const failure = (code: string, params: object) => ({ code: "insufficientMemory", message: { code, params }, issues: [] });

  it("lo dice el propio fallo", () => {
    const fits = failure("strataServe.error.insufficientMemory", { neededGb: 12.1, freeGb: 10 });
    expect(shortageOf(fits)).toBeCloseTo(2.1e9, -3);
    expect(shortageOf(failure("strataServe.error.expertRam", { wantedGb: 8, freeGb: 7.5 }))).toBeCloseTo(5e8, -3);
    // El texto suelto, como viene en el catálogo.
    expect(shortageOf({ code: "recommender.exclusion.needsRoom", params: { missingGb: 1.5 } })).toBeCloseTo(1.5e9, -3);
  });

  it("si ha fallado otra cosa, o no se sabe, no se ofrece nada", () => {
    for (const other of [
      failure("strataServe.error.wrongCard", {}),
      failure("strataServe.error.insufficientMemory", { neededGb: 12.1 }),
      failure("strataServe.error.insufficientMemory", { neededGb: 9, freeGb: 10 }),
      { code: "recommender.exclusion.doesNotFit", params: {} },
      new Error("x"),
      "una frase",
      null,
    ])
      expect(shortageOf(other)).toBeNull();
  });
});
