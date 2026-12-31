/** T13: el contrato de los archivos adjuntos con la salida REAL de Rust (golden de
 *  `protected/documents/tests.rs`). */
import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "./fixtures/attachments.golden.json";
import {
  dropFile,
  fromStored,
  isAttachmentDto,
  isFile,
  isStoredAttachment,
  readDocument,
  readFile,
  readProgress,
  stopReading,
} from "../attachments";
import { isUiText } from "../uiText";

beforeEach(() => invokeMock.mockReset());
const bytes = new Uint8Array([1, 2, 3]);

describe("contrato", () => {
  it("lo que serializa Rust lo cumple", async () => {
    invokeMock.mockResolvedValue(golden.attachment);
    const read = await readFile("papeles.zip", bytes, "l-1");
    if (!isFile(read)) throw new Error("es un documento");
    expect(read.facts.documents.map(({ name }) => name)).toEqual([
      "papeles/contrato.pdf",
      "ventas.xlsx",
      "notas.txt",
    ]);
    expect(isUiText(golden.problem)).toBe(true);
    invokeMock.mockResolvedValue(golden.progress);
    expect(await readProgress("l-1")).toEqual({ done: 3, total: 112 });
    for (const shown of golden.shown) {
      invokeMock.mockResolvedValue(shown);
      expect(await readDocument("c", "18f-0", 0)).toEqual(shown);
    }
  });

  it("cada orden va con lo suyo; el nombre, sin tildes sueltas, en una cabecera", async () => {
    invokeMock.mockResolvedValue(golden.attachment);
    await readFile("Nóminas 2026 «ñ».pdf", bytes, "l-2");
    expect(invokeMock).toHaveBeenLastCalledWith("attachment_read", bytes, {
      headers: { "x-name": encodeURIComponent("Nóminas 2026 «ñ».pdf"), "x-ticket": "l-2" },
    });
    invokeMock.mockResolvedValue(null);
    expect(await readProgress("l-2")).toBeNull();
    expect(invokeMock).toHaveBeenLastCalledWith("attachment_progress", { ticket: "l-2" });
    await stopReading("l-2");
    expect(invokeMock).toHaveBeenLastCalledWith("attachment_stop", { ticket: "l-2" });
    await dropFile("18f-0");
    expect(invokeMock).toHaveBeenLastCalledWith("attachment_drop", { id: "18f-0" });
    expect(await readDocument(null, "18f-0", 2)).toBeNull();
    expect(invokeMock).toHaveBeenLastCalledWith("attachment_text", {
      conversationId: null,
      id: "18f-0",
      document: 2,
    });
  });

  it("una forma que no se conoce no pasa por buena", async () => {
    const { facts } = golden.attachment;
    for (const wrong of [
      null,
      {},
      { ...golden.attachment, kind: "image" },
      { ...golden.attachment, bytes: -1 },
      { ...golden.attachment, facts: { ...facts, documents: [{ name: "a" }] } },
      { ...golden.attachment, facts: { ...facts, skipped: ["foto.png"] } },
    ]) {
      expect(isAttachmentDto(wrong), JSON.stringify(wrong)).toBe(false);
      invokeMock.mockResolvedValue(wrong);
      await expect(readFile("a.pdf", bytes, "l")).rejects.toThrow();
    }
    invokeMock.mockResolvedValue({ done: 1 });
    await expect(readProgress("l")).rejects.toThrow();
    invokeMock.mockResolvedValue({ ...golden.shown[1], tables: [{ name: "Enero" }] });
    await expect(readDocument("c", "a", 0)).rejects.toThrow();
  });

  it("una ficha guardada que se ha dañado no impide abrir la conversación", () => {
    const damaged = { ...golden.attachment, facts: null };
    expect(isStoredAttachment(damaged)).toBe(true);
    expect(fromStored(damaged as never).facts).toEqual({ documents: [], skipped: [] });
    expect(fromStored(golden.attachment as never)).toEqual(golden.attachment);
  });
});
