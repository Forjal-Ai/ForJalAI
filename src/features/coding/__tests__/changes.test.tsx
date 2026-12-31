/**
 * T8 · fase 3 — Programar: el modelo propone cambios y el usuario decide. Con la
 * `App` real y Rust imitado: aquí se comprueba qué se enseña y qué se manda; lo que
 * se escribe en el disco se prueba en Rust (`protected/changes/tests.rs`).
 */
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, channels } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  channels: {
    create: (_: (message: unknown) => void): { toJSON(): string } => ({ toJSON: () => "" }),
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class {
    private readonly inner: { toJSON(): string };
    constructor(onmessage: (message: unknown) => void) {
      this.inner = channels.create(onmessage);
    }
    toJSON(): string {
      return this.inner.toJSON();
    }
  },
}));

import type { ChangeDto } from "../../../lib/changes";
import { ChatApp, GPT, SLOW, go, messages, send } from "../../workspace/__tests__/chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const project = (kind: "folder" | "zip") => ({
  id: "p1",
  name: "mi-web",
  kind,
  path: kind === "zip" ? "D:\\mi-web.zip" : "D:\\mi-web",
  createdAtMs: 1,
  openedAtMs: 1,
});
const change = (more: Partial<ChangeDto> = {}): ChangeDto => ({
  position: 1,
  path: "src/rutas.ts",
  state: "proposed",
  creates: false,
  added: 1,
  removed: 1,
  hunks: [
    { oldStart: 7, newStart: 7, lines: [" const a = 1;", '-path: "/contato"', '+path: "/contacto"'] },
  ],
  result: "huella-1",
  moved: false,
  ...more,
});
const checked = (more: Partial<ChangeDto> = {}): ChangeDto => ({
  ...change(),
  problem: null,
  copyLeft: false,
  ...more,
});

let app: ChatApp;
let kind: "folder" | "zip";
/** Lo que contesta Rust a cada orden; una función puede fallar. */
let answers: Record<string, (args: Record<string, unknown>) => unknown>;
let ofProject: Set<string>;
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

beforeEach(() => {
  kind = "folder";
  ofProject = new Set();
  answers = {};
  app = new ChatApp(invokeMock, channels, { manualWorker: true });
  app.status = app.loaded(GPT);
  app.contextTokens = 32_768;
  app.intercept = (command, args) => {
    const own = answers[command];
    if (own !== undefined) return own(args);
    switch (command) {
      case "projects_list":
        return { projects: [], openId: null };
      case "project_choose":
        return { ...project(kind), problem: null };
      case "project_tree":
        return [];
      case "project_hidden_count":
        return { hidden: 0, cut: false };
      case "changes_check":
        return {};
      case "protected_conversations_list":
      case "project_conversations_list":
        return [];
      case "project_conversation_create":
        ofProject.add((args.input as { id: string }).id);
        return app.ipc.invoke("protected_conversation_create", { input: args.input });
      default:
        return undefined;
    }
  };
});
afterEach(() => {
  // Una respuesta a medias dejaría ocupada la prueba siguiente.
  if (app.ipc.activeTurnRequestId !== null) finish();
  app.close();
});

let index = 0;
async function emit(event: Record<string, unknown>): Promise<void> {
  index += 1;
  app.ipc.emit(app.ipc.lastChannelIndex, {
    requestId: app.ipc.activeTurnRequestId,
    index: 1_000 + index,
    ...event,
  });
}

async function ask(...changes: ChangeDto[]): Promise<void> {
  await app.open();
  await go("Programar");
  fireEvent.click(await screen.findByRole("button", { name: "Abrir una carpeta…" }, SLOW));
  await screen.findByRole("tab", { name: "Archivos" }, SLOW);
  await send("Arréglalo");
  await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
  for (const one of changes) await emit({ type: "change", change: one });
}
const finish = () => app.ipc.emitTerminalForActiveTurn("completed");
const card = (path = "src/rutas.ts") => screen.findByRole("article", { name: `Cambio en ${path}` });
const press = async (name: string) =>
  fireEvent.click(await screen.findByRole<HTMLButtonElement>("button", { name }));
const button = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const last = (command: string) => calls(command).slice(-1)[0];
const answerId = () => (last("change_apply") as { messageId: string }).messageId;

const APPLY = "Aplicar el cambio en src/rutas.ts";
const NO = "No aplicar el cambio en src/rutas.ts";
const UNDO = "Deshacer el cambio en src/rutas.ts";

describe("lo que propone", () => {
  it("se ve con sus líneas y sus números, y hasta que acaba no se puede decidir", async () => {
    await ask(change());
    const shown = await card();
    const rows = [...shown.querySelectorAll(".law-diff__row")].map((row) =>
      [...row.children].map((cell) => cell.textContent),
    );
    expect(rows).toEqual([
      ["7", "7", " ", "const a = 1;"],
      ["8", "", "−", 'path: "/contato"'],
      ["", "8", "+", 'path: "/contacto"'],
    ]);
    expect(button(APPLY).disabled).toBe(true);
    expect(button(NO).disabled).toBe(true);
    finish();
    await waitFor(() => expect(button(APPLY).disabled).toBe(false));
    expect(screen.getByText(/Nada se escribe en tu carpeta hasta que pulsas/)).toBeTruthy();
    expect(calls("change_apply")).toEqual([]);
  });

  it("mientras lo escribe se ve el archivo y por dónde va", async () => {
    await ask();
    await emit({ type: "writing", tool: "propose_file", target: null, lines: 0, tail: "" });
    expect(await within(messages()).findByText("Escribiendo un cambio…")).toBeTruthy();
    await emit({
      type: "writing",
      tool: "propose_file",
      target: "juego.html",
      lines: 45,
      tail: "function pintar() {",
    });
    expect(await within(messages()).findByText("Escribiendo juego.html")).toBeTruthy();
    expect(within(messages()).getByText("45 líneas")).toBeTruthy();
    expect(within(messages()).getByText("function pintar() {")).toBeTruthy();
    await emit({ type: "change", change: change({ path: "juego.html", creates: true, removed: 0 }) });
    finish();
    expect(await card("juego.html")).toBeTruthy();
    await waitFor(() => expect(screen.queryByText("Escribiendo juego.html")).toBeNull());
  });

  it("si propone más en el mismo archivo, la tarjeta es la misma; si lo deja igual, se va", async () => {
    await ask(change(), change({ added: 9, result: "huella-2" }), change({ position: 2, path: "b.ts" }));
    expect(await within(await card()).findByText("+9")).toBeTruthy();
    expect(screen.getByText("Propone cambios en 2 archivos")).toBeTruthy();
    await emit({ type: "change", change: change({ position: 2, path: "b.ts", hunks: [] }) });
    await waitFor(() => expect(screen.queryByRole("article", { name: "Cambio en b.ts" })).toBeNull());
  });

  it("un cambio largo se corta y dice cuántas líneas son; uno solo de espacios se ve", async () => {
    const lines = Array.from({ length: 60 }, (_, n) => `+línea ${n}`);
    await ask(
      change({ creates: true, removed: 0, added: 60, hunks: [{ oldStart: 1, newStart: 1, lines }] }),
      change({
        position: 2,
        path: "b.py",
        hunks: [{ oldStart: 1, newStart: 1, lines: ["-  a = 1", "+\ta = 1", "\\"] }],
      }),
    );
    const long = await card();
    expect(long.querySelectorAll(".law-diff__row")).toHaveLength(18);
    fireEvent.click(within(long).getByRole("button", { name: "Ver las 60 líneas" }));
    expect(long.querySelectorAll(".law-diff__row")).toHaveLength(60);
    const code = [...(await card("b.py")).querySelectorAll(".law-diff__code")];
    expect(code.map((one) => one.textContent)).toEqual([
      "··a·=·1",
      "→\ta·=·1 (sin salto de línea al final)",
    ]);
  });
});

describe("lo que decide el usuario", () => {
  it("«Aplicar» manda lo que se ve, y «Deshacer» lo devuelve", async () => {
    answers.change_apply = () => ({ change: checked({ state: "applied" }), written: true });
    answers.change_undo = () => checked({ state: "undone" });
    await ask(change());
    finish();
    await waitFor(() => expect(button(APPLY).disabled).toBe(false));
    await press(APPLY);
    expect(await within(await card()).findByText("Aplicado")).toBeTruthy();
    expect(calls("change_apply")).toEqual([
      { messageId: expect.any(String), position: 1, seen: "huella-1" },
    ]);
    // Lo decidido se pliega, y se puede volver a mirar.
    expect((await card()).querySelector(".law-diff")).toBeNull();
    await press(UNDO);
    expect(await within(await card()).findByText("Deshecho")).toBeTruthy();
    expect(calls("change_undo")).toEqual([{ messageId: answerId(), position: 1 }]);
    expect(button(APPLY).disabled).toBe(false);
  });

  it("si ya no saldría lo que se veía, no se da por aplicado y se enseña lo de ahora", async () => {
    const fresh = checked({ moved: true, result: "huella-2", added: 5 });
    answers.change_apply = () => ({ change: fresh, written: false });
    await ask(change());
    finish();
    await waitFor(() => expect(button(APPLY).disabled).toBe(false));
    await press(APPLY);
    expect(await screen.findByText(/El archivo ha cambiado desde que lo leyó/)).toBeTruthy();
    expect(screen.queryByText("Aplicado")).toBeNull();
    expect(within(await card()).getByText("+5")).toBeTruthy();
    await press(APPLY);
    await waitFor(() => expect(calls("change_apply")).toHaveLength(2));
    expect((calls("change_apply")[1] as { seen: string }).seen).toBe("huella-2");
  });

  it("«No» lo deja sin aplicar, y se puede cambiar de idea", async () => {
    answers.change_reject = () => checked({ state: "rejected" });
    await ask(change());
    finish();
    await waitFor(() => expect(button(NO).disabled).toBe(false));
    await press(NO);
    expect(await within(await card()).findByText("No aplicado")).toBeTruthy();
    expect(calls("change_apply")).toEqual([]);
    expect(button(APPLY).disabled).toBe(false);
  });

  it("si Rust se niega, dice por qué y todo sigue como estaba", async () => {
    answers.change_apply = () => {
      throw { code: "change.refused.inUse", params: {} };
    };
    await ask(change());
    finish();
    await waitFor(() => expect(button(APPLY).disabled).toBe(false));
    await press(APPLY);
    const alert = await within(await card()).findByRole("alert");
    expect(alert.textContent).toContain("Lo está usando otro programa");
    await waitFor(() => expect(button(APPLY).disabled).toBe(false));
  });

  it("uno que ya no se puede deshacer lo dice y ofrece guardar la copia", async () => {
    const stuck = checked({
      state: "applied",
      problem: { code: "change.refused.changed", params: {} },
      copyLeft: true,
    });
    answers.changes_check = () => ({ [lastAnswer()]: [stuck] });
    answers.change_save_copy = () => "rutas-antes.ts";
    await ask(change({ state: "applied" }));
    finish();
    expect(await screen.findByText(/no se deshace: se perdería lo nuevo/)).toBeTruthy();
    expect(button(UNDO).disabled).toBe(true);
    await press("Guardar en otro sitio lo que había antes…");
    expect(await screen.findByText("Guardado como rutas-antes.ts.")).toBeTruthy();
  });
});

/** La respuesta que se está mirando, como la nombra la interfaz. */
const lastAnswer = (): string => {
  const begun = last("protected_turn_begin") as {
    input: { assistantMessage: { id: string } };
  };
  return begun.input.assistantMessage.id;
};

describe("se compara con el disco", () => {
  it("al acabar la respuesta y al volver a la ventana, y nunca en reposo", async () => {
    await ask(change());
    expect(calls("changes_check")).toEqual([]);
    finish();
    await waitFor(() => expect(calls("changes_check")).toHaveLength(1));
    answers.changes_check = () => ({
      [lastAnswer()]: [checked({ problem: { code: "change.refused.unfit", params: {} } })],
    });
    window.dispatchEvent(new Event("focus"));
    expect(await screen.findByText(/este cambio ya no encaja/)).toBeTruthy();
    expect(button(APPLY).disabled).toBe(true);
    expect(button(NO).disabled).toBe(false);
    expect(calls("changes_check")).toHaveLength(2);
  });
});

describe("un .zip", () => {
  it("se guarda antes en una carpeta y se sigue con ella", async () => {
    kind = "zip";
    answers.project_unpack = () => ({ ...project("folder"), problem: null });
    answers.change_apply = () => ({ change: checked({ state: "applied" }), written: true });
    await ask(change());
    finish();
    const name = "Guardar el proyecto en una carpeta y aplicar el cambio en src/rutas.ts";
    expect(await screen.findByText(/Un \.zip no se toca/)).toBeTruthy();
    await waitFor(() => expect(button(name).disabled).toBe(false));
    await press(name);
    expect(await within(await card()).findByText("Aplicado")).toBeTruthy();
    expect(calls("project_unpack")).toEqual([
      { projectId: "p1", dialogTitle: "Elige una carpeta vacía para el proyecto" },
    ]);
    // Es el mismo proyecto: la conversación sigue a la vista.
    expect(within(messages()).getByText("Arréglalo")).toBeTruthy();
  });

  it("si se cancela la ventana, no se aplica nada", async () => {
    kind = "zip";
    answers.project_unpack = () => ({ value: null });
    await ask(change());
    finish();
    const name = "Guardar el proyecto en una carpeta y aplicar el cambio en src/rutas.ts";
    await waitFor(() => expect(button(name).disabled).toBe(false));
    await press(name);
    await waitFor(() => expect(calls("project_unpack")).toHaveLength(1));
    await waitFor(() => expect(button(name).disabled).toBe(false));
    expect(calls("change_apply")).toEqual([]);
  });
});
