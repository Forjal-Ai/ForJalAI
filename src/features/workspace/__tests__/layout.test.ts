/**
 * Lógica pura del diseño del chat (T3, fase 2).
 */

import { describe, expect, it } from "vitest";
import { groupConversations, isNearBottom, NEAR_BOTTOM_PX } from "../layout";
import {
  conversationMeta,
  filterConversations,
  lastModelOf,
  whenLabel,
} from "../layout";

/** 14/12/2026 15:00 hora local. */
const NOW = new Date(2026, 11, 14, 15, 0, 0).getTime();

function at(daysBack: number, hours = 12, minutes = 0): number {
  return new Date(2026, 11, 14 - daysBack, hours, minutes, 0).getTime();
}

describe("groupConversations", () => {
  it("agrupa por día local: Hoy, Ayer, Últimos 7 días, Anteriores (solo grupos con elementos)", () => {
    const items = [
      { id: "viejo", updatedAtMs: at(30) },
      { id: "hoy-temprano", updatedAtMs: at(0, 0, 1) },
      { id: "ayer-noche", updatedAtMs: at(1, 23, 59) },
      { id: "anteayer", updatedAtMs: at(2, 23, 59) },
      { id: "hace-6", updatedAtMs: at(6, 0, 0) },
      { id: "hace-7", updatedAtMs: at(7, 23, 59) },
      { id: "hoy-tarde", updatedAtMs: at(0, 14) },
    ];
    const groups = groupConversations(items, NOW);
    expect(groups.map((group) => [group.label, group.items.map((item) => item.id)])).toEqual([
      ["Hoy", ["hoy-tarde", "hoy-temprano"]],
      ["Ayer", ["ayer-noche"]],
      ["Últimos 7 días", ["anteayer", "hace-6"]],
      ["Anteriores", ["hace-7", "viejo"]],
    ]);
  });

  it("de la más reciente a la más antigua; a igualdad, la posterior en la lista va primero", () => {
    const items = [
      { id: "a", updatedAtMs: at(0, 10) },
      { id: "b", updatedAtMs: at(0, 10) },
      { id: "c", updatedAtMs: at(0, 11) },
    ];
    expect(groupConversations(items, NOW)[0].items.map((item) => item.id)).toEqual([
      "c",
      "b",
      "a",
    ]);
  });

  it("una fecha futura (reloj desajustado) cuenta como «Hoy»; sin elementos, sin grupos", () => {
    const groups = groupConversations([{ id: "futuro", updatedAtMs: NOW + 86_400_000 }], NOW);
    expect(groups.map((group) => group.label)).toEqual(["Hoy"]);
    expect(groupConversations([], NOW)).toEqual([]);
  });

  it("no altera la lista recibida", () => {
    const items = [
      { id: "a", updatedAtMs: 1 },
      { id: "b", updatedAtMs: 2 },
    ];
    groupConversations(items, NOW);
    expect(items.map((item) => item.id)).toEqual(["a", "b"]);
  });
});

describe("isNearBottom", () => {
  it("abajo del todo, dentro del umbral y fuera de él", () => {
    expect(isNearBottom({ scrollTop: 600, clientHeight: 400, scrollHeight: 1000 })).toBe(true);
    expect(
      isNearBottom({ scrollTop: 600 - NEAR_BOTTOM_PX, clientHeight: 400, scrollHeight: 1000 }),
    ).toBe(true);
    expect(
      isNearBottom({ scrollTop: 599 - NEAR_BOTTOM_PX, clientHeight: 400, scrollHeight: 1000 }),
    ).toBe(false);
    expect(isNearBottom({ scrollTop: 0, clientHeight: 400, scrollHeight: 1000 })).toBe(false);
  });

  it("contenido más corto que la vista: siempre abajo", () => {
    expect(isNearBottom({ scrollTop: 0, clientHeight: 400, scrollHeight: 300 })).toBe(true);
  });
});

describe("barra de conversaciones (T3b)", () => {
  const now = new Date(2026, 11, 14, 18, 30).getTime();

  it("buscar: sin tildes ni mayúsculas; vacío o espacios, todo", () => {
    const items = [{ title: "Camión" }, { title: "ÁRBOL de navidad" }, { title: "pan" }];
    expect(filterConversations(items, "camion")).toEqual([{ title: "Camión" }]);
    expect(filterConversations(items, "arbol DE nav")).toEqual([{ title: "ÁRBOL de navidad" }]);
    expect(filterConversations(items, "  ")).toEqual(items);
    expect(filterConversations(items, "xyz")).toEqual([]);
  });

  it("cuándo: hora hoy, «ayer», día de la semana y fecha (con año si no es este)", () => {
    expect(whenLabel(new Date(2026, 11, 14, 9, 5).getTime(), now)).toBe("09:05");
    expect(whenLabel(new Date(2026, 11, 13, 23, 0).getTime(), now)).toBe("ayer");
    expect(whenLabel(new Date(2026, 11, 10, 12, 0).getTime(), now)).toMatch(/^jue$/);
    expect(whenLabel(new Date(2026, 10, 2, 12, 0).getTime(), now)).toBe("2 nov");
    expect(whenLabel(new Date(2025, 10, 2, 12, 0).getTime(), now)).toBe("2 nov 2025");
  });

  it("modelo: el de la última respuesta que lo declaró; sin él, solo el cuándo", () => {
    const messages = [
      { role: "assistant", meta: { model: "viejo" } },
      { role: "user" },
      { role: "assistant", meta: { model: "nuevo" } },
      { role: "assistant", meta: null },
    ];
    expect(lastModelOf(messages)).toBe("nuevo");
    expect(lastModelOf([{ role: "user" }, { role: "assistant", meta: { model: "" } }])).toBeNull();
    const at = new Date(2026, 11, 14, 9, 5).getTime();
    expect(conversationMeta({ messages, updatedAtMs: at }, now)).toBe("nuevo · 09:05");
    expect(conversationMeta({ messages: [], updatedAtMs: at }, now)).toBe("09:05");
  });
});
