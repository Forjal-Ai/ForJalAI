/** T12: el contrato de la memoria en disco con la salida REAL de Rust (golden de
 *  `protected/disk_memory.rs`). */
import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "./fixtures/disk_memory.golden.json";
import {
  conversationMemory,
  conversationOpened,
  diskMemoryClear,
  diskMemoryLimit,
  diskMemoryStatus,
  formatKept,
  isConversationMemory,
  isDiskMemory,
} from "../diskMemory";

beforeEach(() => invokeMock.mockReset());

describe("contrato", () => {
  it("lo que serializa Rust lo cumple", async () => {
    invokeMock.mockResolvedValue(golden.empty);
    expect(await diskMemoryStatus()).toMatchObject({ maxGb: 10, choicesGb: [0, 5, 10, 20, 50], bytes: 0 });
    expect(isDiskMemory(golden.used)).toBe(true);
    expect(isConversationMemory(golden.unknown)).toBe(true);
    invokeMock.mockResolvedValue(golden.recovered);
    expect(await conversationMemory("a")).toEqual({
      works: true,
      bytes: 391_000_000,
      recoveredMs: 520,
      rereadMs: 8_210,
    });
  });

  it("cada orden va con lo suyo", async () => {
    invokeMock.mockResolvedValue(golden.empty);
    await diskMemoryLimit(20);
    expect(invokeMock).toHaveBeenLastCalledWith("disk_memory_limit", { maxGb: 20 });
    await diskMemoryClear();
    expect(invokeMock).toHaveBeenLastCalledWith("disk_memory_clear", undefined);
    await conversationOpened(null);
    expect(invokeMock).toHaveBeenLastCalledWith("conversation_opened", { conversationId: null });
  });

  it("rechaza lo que no entiende", async () => {
    for (const bad of [
      null,
      { ...golden.empty, maxGb: -1 },
      { ...golden.empty, choicesGb: ["5"] },
      { ...golden.empty, bytes: null },
      { ...golden.empty, enoughToday: 0 },
      { ...golden.empty, strataBytes: "1" },
    ])
      expect(isDiskMemory(bad)).toBe(false);
    for (const bad of [{ ...golden.recovered, works: null }, { ...golden.recovered, bytes: "391" }])
      expect(isConversationMemory(bad)).toBe(false);
    invokeMock.mockResolvedValue({});
    await expect(diskMemoryStatus()).rejects.toThrow("memoria en disco con forma inesperada");
    await expect(conversationMemory("a")).rejects.toThrow("memoria en disco con forma inesperada");
  });

  it("los tamaños se dicen en lo que se entiende", () => {
    expect([79e6, 391.4e6, 3.24e9, 12e9].map((bytes) => formatKept(bytes))).toEqual([
      "79 MB",
      "391 MB",
      "3,2 GB",
      "12,0 GB",
    ]);
    expect(formatKept(3.24e9, "en")).toBe("3.2 GB");
  });
});
