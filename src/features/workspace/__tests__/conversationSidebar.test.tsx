/**
 * T3b · fase 3 — barra de conversaciones: buscador, línea «modelo · hora»,
 * menú «⋯» (solo renombrar con base; eliminar directo sin base), sin número
 * de mensajes ni nota explicativa, atajo declarado y botón de ocultar.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ConversationDto } from "../../../lib/inferenceController";
import { ConversationSidebar, type ConversationSidebarProps } from "../ConversationSidebar";

afterEach(() => cleanup());

const NOW = new Date(2026, 11, 14, 18, 30).getTime();

function conversation(id: string, title: string, model: string | null): ConversationDto {
  return {
    id,
    title,
    system: null,
    createdAtMs: NOW - 60_000,
    updatedAtMs: new Date(2026, 11, 14, 9, 5).getTime(),
    persisted: true,
    messages:
      model === null
        ? []
        : [
            { id: `${id}-u`, role: "user", content: "hola", createdAtMs: NOW - 60_000 },
            {
              id: `${id}-a`,
              role: "assistant",
              content: "respuesta",
              reasoningContent: null,
              createdAtMs: NOW - 59_000,
              requestId: null,
              profileId: null,
              phase: "completed",
              meta: { chatId: null, model, created: null },
              finishReason: "stop",
              usage: null,
              timings: null,
              error: null,
              clientStartedAtMs: null,
              clientEndedAtMs: null,
              cancelUncertain: null,
              eventsDropped: null,
              deltaCount: null,
            },
          ],
  };
}

const LIST = [
  conversation("c1", "Camión de mudanzas", "qwen3-14b"),
  conversation("c2", "Receta de pan", null),
];

function renderSidebar(overrides: Partial<ConversationSidebarProps> = {}) {
  const props: ConversationSidebarProps = {
    conversations: LIST,
    activeId: "c1",
    nowMs: NOW,
    persistent: true,
    managing: false,
    technical: true,
    loading: false,
    loadError: null,
    renamingId: null,
    renameDraft: "",
    deletingId: null,
    onHide: vi.fn(),
    onCreate: vi.fn(),
    onSelect: vi.fn(),
    onRenameDraft: vi.fn(),
    onStartRename: vi.fn(),
    onCommitRename: vi.fn(),
    onCancelRename: vi.fn(),
    onStartDelete: vi.fn(),
    onCancelDelete: vi.fn(),
    onDelete: vi.fn(),
    ...overrides,
  };
  render(<ConversationSidebar {...props} />);
  return props;
}

function rows(): string[] {
  return Array.from(document.querySelectorAll(".law-workspace__convo-title")).map(
    (node) => node.textContent ?? "",
  );
}

describe("barra de conversaciones (T3b)", () => {
  it("título, ocultar y «Nueva conversación» con Ctrl+N declarado (fuera del nombre)", () => {
    const props = renderSidebar();
    expect(screen.getByRole("heading", { name: "Conversaciones" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Ocultar conversaciones" }));
    expect(props.onHide).toHaveBeenCalledTimes(1);
    const create = screen.getByRole("button", { name: "Nueva conversación" });
    expect(create.getAttribute("aria-keyshortcuts")).toBe("Control+N");
    expect(create.textContent).toContain("Ctrl+N");
    fireEvent.click(create);
    expect(props.onCreate).toHaveBeenCalledTimes(1);
  });

  it("el buscador filtra por título sin tildes ni mayúsculas y dice cuando no hay nada", () => {
    renderSidebar();
    const search = screen.getByRole("searchbox", { name: "Buscar conversaciones" });
    fireEvent.change(search, { target: { value: "CAMION" } });
    expect(rows()).toEqual(["Camión de mudanzas"]);
    fireEvent.change(search, { target: { value: "zzz" } });
    expect(rows()).toEqual([]);
    expect(screen.getByRole("status").textContent).toBe("Ninguna conversación se llama así.");
    fireEvent.change(search, { target: { value: "  " } });
    expect(rows()).toHaveLength(2);
  });

  it("cada fila: título y «modelo · hora» (sin modelo, solo la hora); sin número ni nota", () => {
    renderSidebar();
    const metas = Array.from(document.querySelectorAll(".law-workspace__convo-meta")).map(
      (node) => node.textContent,
    );
    // Misma hora de actividad: el orden lo decide la lista (no se fija aquí).
    expect([...metas].sort()).toEqual(["09:05", "qwen3-14b · 09:05"]);
    expect(document.querySelector(".law-workspace__convo-count")).toBeNull();
    expect(document.body.textContent).not.toMatch(/sobreviven|base de|Solo esta sesión/);
  });

  it("menú «⋯»: cerrado no hay acciones; abierto, Renombrar y Eliminar; Escape lo cierra", () => {
    const props = renderSidebar();
    const aside = screen.getByRole("complementary", { name: "Conversaciones" });
    expect(within(aside).queryByRole("button", { name: /^Renombrar/ })).toBeNull();
    const toggle = within(aside).getByRole("button", {
      name: "Más acciones para Camión de mudanzas",
    });
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    fireEvent.keyDown(document, { key: "Escape" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");

    fireEvent.click(toggle);
    fireEvent.click(screen.getByRole("button", { name: "Renombrar Camión de mudanzas" }));
    expect(props.onStartRename).toHaveBeenCalledWith(LIST[0]);
    // Elegir una acción cierra el menú.
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    fireEvent.click(screen.getByRole("button", { name: "Eliminar Camión de mudanzas" }));
    expect(props.onStartDelete).toHaveBeenCalledWith(LIST[0]);
    expect(props.onDelete).not.toHaveBeenCalled();
  });

  it("un menú a la vez; con una escritura en curso, las acciones se deshabilitan", () => {
    renderSidebar({ managing: true });
    fireEvent.click(screen.getByRole("button", { name: "Más acciones para Camión de mudanzas" }));
    fireEvent.click(screen.getByRole("button", { name: "Más acciones para Receta de pan" }));
    expect(screen.queryByRole("button", { name: "Renombrar Camión de mudanzas" })).toBeNull();
    const rename = screen.getByRole("button", { name: "Renombrar Receta de pan" });
    expect((rename as HTMLButtonElement).disabled).toBe(true);
    expect(
      (screen.getByRole("button", { name: "Eliminar Receta de pan" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });

  it("sin base (memoria de sesión): solo Eliminar, directo como antes", () => {
    const props = renderSidebar({ persistent: false });
    fireEvent.click(screen.getByRole("button", { name: "Más acciones para Receta de pan" }));
    expect(screen.queryByRole("button", { name: /^Renombrar/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Eliminar Receta de pan" }));
    expect(props.onDelete).toHaveBeenCalledWith(LIST[1]);
    expect(props.onStartDelete).not.toHaveBeenCalled();
  });

  it("T6 · fase 5: con otra escritura en curso, confirmar espera (no haría nada)", () => {
    const props = renderSidebar({ renamingId: "c1", renameDraft: "Otro", deletingId: "c2", busy: true });
    const save = screen.getByRole<HTMLButtonElement>("button", { name: "Guardar" });
    const remove = screen.getByRole<HTMLButtonElement>("button", { name: "Sí, eliminar" });
    expect([save.disabled, remove.disabled]).toEqual([true, true]);
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(props.onCommitRename).not.toHaveBeenCalled();
    cleanup();
    const free = renderSidebar({ renamingId: "c1", renameDraft: "Otro", deletingId: "c2" });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    fireEvent.click(screen.getByRole("button", { name: "Sí, eliminar" }));
    expect(free.onCommitRename).toHaveBeenCalledTimes(1);
    expect(free.onDelete).toHaveBeenCalledWith(LIST[1]);
  });

  it("T6 · fase 5: con la conversación nueva a la vista, el botón queda señalado", () => {
    renderSidebar({ activeId: null, creatingNew: true });
    const create = () => screen.getByRole("button", { name: "Nueva conversación" });
    expect(create().getAttribute("aria-current")).toBe("page");
    cleanup();
    renderSidebar();
    expect(create().hasAttribute("aria-current")).toBe(false);
  });

  it("con la confirmación de borrado abierta, la fila no ofrece el menú", () => {
    renderSidebar({ deletingId: "c1" });
    expect(
      screen.queryByRole("button", { name: "Más acciones para Camión de mudanzas" }),
    ).toBeNull();
    expect(screen.getByRole("alert").textContent).toContain("¿Eliminar «Camión de mudanzas»");
  });
});
