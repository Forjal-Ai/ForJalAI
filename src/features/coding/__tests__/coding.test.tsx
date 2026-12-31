/**
 * T8 · fase 2 — Programar: abrir un proyecto, ver lo que mira el modelo y no
 * mezclar sus conversaciones con las del Chat. Con la `App` real y Rust imitado.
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

import type { StepDto } from "../../../lib/inference";
import { LAST_LAUNCH_STORAGE_KEY } from "../../../lib/lastLaunch";
import type { TreeItemDto } from "../../../lib/projects";
import {
  ChatApp,
  GPT,
  QWEN,
  SLOW,
  box,
  go,
  messages,
  openConversation,
  send,
  sendButton,
  type,
} from "../../workspace/__tests__/chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const WEB = {
  id: "p1",
  name: "mi-web",
  kind: "folder" as const,
  path: "D:\\codigo\\mi-web",
  createdAtMs: 1,
  openedAtMs: 1,
};
const item = (path: string, more: Partial<TreeItemDto> = {}): TreeItemDto => ({
  name: path.split("/").pop()!,
  path,
  folder: false,
  lock: null,
  shown: false,
  ...more,
});
const step = (more: Partial<StepDto>): StepDto => ({
  position: 1,
  source: "project",
  tool: "read_lines",
  target: "src/rutas.tsx",
  query: null,
  status: "done",
  error: null,
  firstLine: 1,
  lastLine: 80,
  total: 80,
  cut: false,
  dropped: false,
  elapsedMs: 5,
  ...more,
});

let app: ChatApp;
let known: (typeof WEB)[];
let problem: unknown;
let tree: Record<string, TreeItemDto[]>;
/** Conversaciones del proyecto; las demás son del Chat. */
let ofProject: Set<string>;
let proposal: unknown;
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

function start(options = {}): void {
  app = new ChatApp(invokeMock, channels, options);
  app.status = app.loaded(GPT);
  app.contextTokens = 32_768;
  const listed = async (mine: boolean) => {
    const all = (await app.ipc.invoke("protected_conversations_list", {})) as { id: string }[];
    return all.filter(({ id }) => ofProject.has(id) === mine);
  };
  app.intercept = (command, args) => {
    switch (command) {
      case "projects_list":
        return { projects: known, openId: null };
      case "project_choose":
      case "project_open":
        known = [WEB];
        return { ...WEB, problem };
      case "project_close":
        return { value: null };
      case "project_tree":
        return tree[String(args.path)] ?? [];
      case "project_show": {
        tree[""] = tree[""]!.map((entry) =>
          entry.path === args.path ? { ...entry, lock: null, shown: true } : entry,
        );
        return { value: null };
      }
      case "project_hidden_count":
        return { hidden: tree[""]!.filter(({ lock }) => lock === "hidden").length, cut: false };
      case "protected_conversations_list":
        return listed(false);
      case "project_conversations_list":
        return listed(true);
      case "project_conversation_create":
        ofProject.add((args.input as { id: string }).id);
        return app.ipc.invoke("protected_conversation_create", { input: args.input });
      case "llama_context_propose":
        return { now: {}, proposed: proposal };
      case "llama_profiles_update":
        return { schemaVersion: 1, createdAtMs: 1, updatedAtMs: 2, profile: args.profile };
      default:
        return undefined;
    }
  };
}

beforeEach(() => {
  known = [];
  problem = null;
  proposal = null;
  ofProject = new Set();
  tree = {
    "": [
      item("node_modules", { folder: true, lock: "hidden" }),
      item("src", { folder: true }),
      item(".env", { lock: "hidden" }),
      item("leeme.md"),
    ],
    src: [item("src/App.tsx"), item("src/rutas.tsx")],
  };
  start();
});
afterEach(() => app.close());

async function openProject(): Promise<void> {
  await app.open();
  await go("Programar");
  fireEvent.click(await screen.findByRole("button", { name: "Abrir una carpeta…" }, SLOW));
  await screen.findByRole("tab", { name: "Archivos" }, SLOW);
}

/** El canal del turno en marcha, como lo usaría Rust. */
let index = 0;
async function emit(event: Record<string, unknown>): Promise<void> {
  index += 1;
  app.ipc.emit(app.ipc.lastChannelIndex, {
    requestId: app.ipc.activeTurnRequestId,
    index: 1_000 + index,
    ...event,
  });
}

describe("quitar uno de la lista", () => {
  it("la carpeta no se toca, sus conversaciones se guardan y dice cuántas son", async () => {
    known = [WEB, { ...WEB, id: "p2", name: "otra", path: "D:\\codigo\\otra" }];
    const before = app.intercept;
    app.intercept = (command, args) => {
      if (command !== "project_unlist") return before(command, args);
      known = known.filter(({ id }) => id !== args.projectId);
      return 3;
    };
    await app.open();
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: "Quitar otra de la lista" }, SLOW));
    expect((await screen.findByRole("status")).textContent).toBe(
      "«otra» ya no está en la lista. Su carpeta no se ha tocado, y sus 3 conversaciones se guardan: vuelven al abrirla otra vez.",
    );
    expect(calls("project_unlist")).toEqual([{ projectId: "p2" }]);
    await waitFor(() => expect(screen.queryByRole("button", { name: /^otra/ })).toBeNull());
    expect(screen.getByRole("button", { name: /^mi-web/ })).toBeTruthy();
    expect(calls("project_open")).toEqual([]);
  });

  it("el que está abierto no se ofrece", async () => {
    known = [WEB, { ...WEB, id: "p2", name: "otra" }];
    await app.open();
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: /^mi-web/ }, SLOW));
    fireEvent.click(await screen.findByRole("button", { name: /Proyecto mi-web/ }, SLOW));
    expect(screen.queryByRole("button", { name: "Quitar mi-web de la lista" })).toBeNull();
  });
});

describe("abrir un proyecto", () => {
  it("la ruta la pone Rust: la interfaz solo dice si es una carpeta o un .zip", async () => {
    await openProject();
    const [request] = calls("project_choose");
    expect(request).toEqual({
      request: {
        zip: false,
        newId: expect.any(String),
        dialogTitle: "Elige la carpeta del proyecto",
        fileType: "Archivo .zip",
      },
    });
    expect(screen.getByRole("button", { name: /Proyecto mi-web/ })).toBeTruthy();
  });

  it("si no se puede abrir, dice por qué y sigue ofreciendo elegir", async () => {
    await app.open();
    const before = app.intercept;
    app.intercept = (command, args) => {
      if (command === "project_choose") throw { code: "project.error.wholeUser", params: {} };
      return before(command, args);
    };
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: "Abrir una carpeta…" }, SLOW));
    expect((await screen.findByRole("alert")).textContent).toContain("contraseñas guardadas");
    expect(screen.getByRole("button", { name: "Abrir un .zip…" })).toBeTruthy();
  });

  it("cancelar la ventana de Windows no cambia nada", async () => {
    await app.open();
    const before = app.intercept;
    app.intercept = (command, args) =>
      command === "project_choose" ? { value: null } : before(command, args);
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: "Abrir un .zip…" }, SLOW));
    await waitFor(() =>
      expect(
        screen.getByRole<HTMLButtonElement>("button", { name: "Abrir un .zip…" }).disabled,
      ).toBe(false),
    );
    expect(screen.queryByRole("tab", { name: "Archivos" })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("el árbol", () => {
  it("lee cada carpeta al abrirla y no antes", async () => {
    await openProject();
    const folder = await screen.findByRole("button", { name: "src" }, SLOW);
    expect(calls("project_tree")).toEqual([{ projectId: "p1", path: "" }]);
    fireEvent.click(folder);
    expect(await screen.findByText("rutas.tsx")).toBeTruthy();
    expect(calls("project_tree")).toHaveLength(2);
  });

  it("de una carpeta enorme enseña las primeras filas y dice cuántas faltan", async () => {
    tree[""] = Array.from({ length: 1_800 }, (_, n) => item(`foto-${String(n).padStart(4, "0")}.png`));
    await openProject();
    expect(await screen.findByText("foto-0000.png", undefined, SLOW)).toBeTruthy();
    expect(document.querySelectorAll(".law-tree__row")).toHaveLength(500);
    expect(screen.getByText(/1300 más/)).toBeTruthy();
  });

  it("lo oculto se cuenta y no se ve hasta pedirlo; se enseña uno", async () => {
    await openProject();
    expect(await screen.findByText("2 ocultos", undefined, SLOW)).toBeTruthy();
    expect(screen.queryByText(".env")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Enseñar uno…" }));
    // Una carpeta no se enseña entera.
    expect(screen.getByText("node_modules")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Enseñar node_modules/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Enseñar .env al modelo" }));
    await waitFor(() =>
      expect(calls("project_show")).toEqual([{ projectId: "p1", path: ".env" }]),
    );
    // Se ve aunque se vuelva a esconder lo demás.
    fireEvent.click(await screen.findByRole("button", { name: "Dejar de ver los ocultos" }));
    expect(await screen.findByText(".env")).toBeTruthy();
    expect(screen.queryByText("node_modules")).toBeNull();
  });
});

describe("una pregunta", () => {
  beforeEach(() => {
    app.close();
    start({ manualWorker: true });
  });

  it("cada paso se ve mientras ocurre, y al acabar quedan en una línea", async () => {
    await openProject();
    fireEvent.click(await screen.findByRole("button", { name: "src" }, SLOW));
    await send("¿Por qué no carga?");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    await emit({
      type: "step",
      step: step({ tool: "search_text", target: null, query: "contacto", status: "running", total: null }),
    });
    expect(await within(messages()).findByText("Buscando «contacto»")).toBeTruthy();
    await emit({
      type: "step",
      step: step({ tool: "search_text", target: null, query: "contacto", total: 4 }),
    });
    expect(await within(messages()).findByText("Ha buscado «contacto» · 4 resultados")).toBeTruthy();
    await emit({ type: "reading", processed: 40, total: 100 });
    expect(await within(messages()).findByText("Leyendo… 40 %")).toBeTruthy();
    await emit({ type: "step", step: step({ position: 2 }) });
    await emit({
      type: "step",
      step: step({ position: 3, target: ".env", status: "failed", error: "hidden" }),
    });
    expect(await within(messages()).findByText(/está oculto: no se ha leído/)).toBeTruthy();
    // El punto: lo ha leído el modelo. Lo que no pudo leer no lo lleva.
    expect(screen.getAllByText("Lo ha leído el modelo en esta conversación")).toHaveLength(1);

    await emit({ type: "delta", text: "La ruta está mal escrita." });
    app.ipc.emitTerminalForActiveTurn("completed");
    const line = await within(messages()).findByText(/^Ha mirado 1 archivo en 3 pasos · /);
    expect(line.tagName).toBe("SUMMARY");
    expect((line.parentElement as HTMLDetailsElement).open).toBe(false);
  });

  it("detener deja dicho qué paso se cortó", async () => {
    await openProject();
    await send("Busca");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    await emit({ type: "step", step: step({ status: "running" }) });
    await within(messages()).findByText("Leyendo src/rutas.tsx");
    app.ipc.emitTerminalForActiveTurn("cancelled");
    expect(await within(messages()).findByText(/— detenido/)).toBeTruthy();
  });

  it("mientras contesta en Programar, en el Chat se espera", async () => {
    await openProject();
    await send("Busca");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    await go("Chat");
    type("hola");
    expect(await screen.findByText(/contestando en Programar/)).toBeTruthy();
    expect(sendButton().disabled).toBe(true);
    app.ipc.emitTerminalForActiveTurn("completed");
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
    // Y al volver, la respuesta está con su proyecto.
    await go("Programar");
    expect(await screen.findByRole("tab", { name: "Archivos" })).toBeTruthy();
    expect(within(messages()).getByText("Busca")).toBeTruthy();
  });

  it("si se le para, dice por qué", async () => {
    await openProject();
    await send("Busca");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    await emit({ type: "delta", text: "No sé." });
    await emit({ type: "finish", reason: "toolRepeat" });
    app.ipc.emitTerminalForActiveTurn("completed");
    expect(await within(messages()).findByText(/Pedía lo mismo una y otra vez/)).toBeTruthy();
  });
});

describe("sus conversaciones", () => {
  it("no salen en el Chat, ni las del Chat aquí", async () => {
    app.seed("del-chat", "Recetas", 1);
    app.seed("de-la-web", "La ruta de contacto", 1);
    ofProject.add("de-la-web");
    await openProject();
    fireEvent.click(screen.getByRole("tab", { name: "Conversaciones" }));
    expect(
      await screen.findByRole("button", { name: "Abrir La ruta de contacto" }, SLOW),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Abrir Recetas" })).toBeNull();
    await go("Chat");
    expect(await screen.findByRole("button", { name: "Abrir Recetas" }, SLOW)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Abrir La ruta de contacto" })).toBeNull();
  });

  it("una pregunta nueva crea la suya dentro del proyecto", async () => {
    await openProject();
    await app.ask("¿Qué hace?");
    expect(calls("project_conversation_create")).toEqual([
      { projectId: "p1", input: expect.objectContaining({ title: "¿Qué hace?" }) },
    ]);
    expect(calls("protected_conversation_create")).toEqual([]);
    // Las herramientas las pone Rust: la interfaz no manda nada de eso.
    expect(JSON.stringify(app.sent())).not.toMatch(/tool|project/i);
  });

  it("también se adjuntan documentos, y viajan con la pregunta (T13)", async () => {
    await openProject();
    const input = document.querySelector('input[type="file"]') as HTMLInputElement;
    fireEvent.change(input, { target: { files: [new File(["%PDF"], "pliego.pdf")] } });
    expect(await screen.findByText("3 páginas", undefined, SLOW)).toBeTruthy();
    // Aquí las ideas son sobre el proyecto: el clip ya está a la vista.
    expect(screen.queryByRole("button", { name: /^Pregunta por un PDF/ })).toBeNull();
    await app.ask("¿Cumple la web este pliego?");
    expect(app.sent()[0]).toMatchObject({ attachments: ["archivo-1"] });
    const asked = within(messages()).getByRole("list", { name: "Archivos adjuntos" });
    expect(asked.textContent).toContain("pliego.pdf");
  });

  it("si la carpeta ya no está, se leen, pero no se puede preguntar", async () => {
    app.seed("de-la-web", "La ruta de contacto", 1);
    ofProject.add("de-la-web");
    problem = { code: "project.error.missing", params: {} };
    known = [WEB];
    await app.open();
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: /^mi-web/ }, SLOW));
    await openConversation("La ruta de contacto");
    expect(await within(messages()).findByText("Respuesta 1", undefined, SLOW)).toBeTruthy();
    expect(screen.getByText(/ya no está donde estaba/)).toBeTruthy();
    expect(screen.queryByRole("tab", { name: "Archivos" })).toBeNull();
    expect(box().disabled || box().readOnly).toBe(true);
    problem = null;
    fireEvent.click(screen.getByRole("button", { name: "Volver a intentarlo" }));
    expect(await screen.findByRole("tab", { name: "Archivos" }, SLOW)).toBeTruthy();
  });
});

describe("sin ningún motor en marcha", () => {
  it("«Tu motor» sale dentro del proyecto, lo arranca, y al estar en marcha desaparece", async () => {
    app.status = { ...app.loaded(GPT), state: "stopped", active: false, profileId: null, pid: null };
    localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine: "llama-cpp", profileId: GPT }));
    await openProject();
    expect(await screen.findByRole("region", { name: "Tu motor" }, SLOW)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /^Cargar / }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Tu motor" })).toBeNull(), SLOW);
    expect(app.orders).toEqual([`start ${GPT}`]);
  });
});

describe("lo que no se puede", () => {
  it.each([
    [false, /^Este modelo no sabe pedir archivos/],
    // Un motor que no lo dice (T10, fase 2): no se supone ni que sí ni que no.
    [undefined, /^Este motor no dice si su modelo sabe pedir archivos/],
  ])("si el modelo no sabe pedir archivos, o no se sabe (%s), lo dice", async (tools, says) => {
    app.tools[GPT] = tools;
    await openProject();
    type("hola");
    expect(await screen.findByText(says, undefined, SLOW)).toBeTruthy();
    expect(sendButton().disabled).toBe(true);
    // Los archivos se ven igual, y en el Chat no cambia nada.
    expect(screen.getByRole("tab", { name: "Archivos" })).toBeTruthy();
    await go("Chat");
    type("hola");
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
  });
});

describe("poco sitio", () => {
  beforeEach(() => {
    app.status = app.loaded(QWEN);
    app.contextTokens = 8_192;
  });

  it("avisa, deja preguntar y ofrece el mayor que cabe, diciendo lo que cuesta", async () => {
    proposal = { tuning: { maxContext: 32_768, kv: "q8_0" }, contextTokens: 32_768, eightBits: true };
    await openProject();
    expect(await screen.findByText(/unas 600 líneas de código/, undefined, SLOW)).toBeTruthy();
    type("hola");
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);

    fireEvent.click(screen.getByRole("button", { name: "Ver cuánto le cabe" }));
    const apply = await screen.findByRole(
      "button",
      { name: "Dárselo con 8 bits y volver a cargar" },
      SLOW,
    );
    expect(screen.getByText(/4 veces más sitio.*No se sabe si así contesta peor/)).toBeTruthy();
    // Hasta aquí solo se ha parado para medir: el perfil no se ha tocado.
    expect(app.orders).toEqual(["stop"]);
    expect(calls("llama_profiles_update")).toEqual([]);
    fireEvent.click(apply);
    await waitFor(() => expect(app.orders).toEqual(["stop", `start ${QWEN}`]), SLOW);
    expect(calls("llama_profiles_update")).toEqual([
      {
        profile: expect.objectContaining({
          id: QWEN,
          tuning: { maxContext: 32_768, kv: "q8_0" },
        }),
      },
    ]);
  });

  it("dejarlo como estaba vuelve a cargar el modelo sin tocar el perfil", async () => {
    proposal = { tuning: { maxContext: 16_384 }, contextTokens: 16_384, eightBits: false };
    await openProject();
    fireEvent.click(await screen.findByRole("button", { name: "Ver cuánto le cabe" }, SLOW));
    fireEvent.click(await screen.findByRole("button", { name: "Dejarlo como estaba" }, SLOW));
    await waitFor(() => expect(app.orders).toEqual(["stop", `start ${QWEN}`]), SLOW);
    expect(calls("llama_profiles_update")).toEqual([]);
  });

  it("si el perfil ha cambiado desde el cálculo, no lo pisa y lo dice", async () => {
    proposal = { tuning: { maxContext: 16_384 }, contextTokens: 16_384, eightBits: false };
    await openProject();
    fireEvent.click(await screen.findByRole("button", { name: "Ver cuánto le cabe" }, SLOW));
    const apply = await screen.findByRole("button", { name: "Dárselo y volver a cargar" }, SLOW);
    // Lo cambia el usuario en Motores mientras tanto.
    const profiles = app.backend.llamaProfiles as { profile: { id: string; tuning: object } }[];
    const at = profiles.findIndex(({ profile }) => profile.id === QWEN);
    profiles[at] = {
      ...profiles[at]!,
      profile: { ...profiles[at]!.profile, tuning: { cpuMoeLayers: 3 } },
    };
    fireEvent.click(apply);
    expect(await screen.findByText(/Has cambiado ese perfil/, undefined, SLOW)).toBeTruthy();
    expect(calls("llama_profiles_update")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Volver a cargar el modelo" }));
    await waitFor(() => expect(app.orders).toEqual(["stop", `start ${QWEN}`]), SLOW);
  });

  it("con un modelo ya cargado, la oferta se olvida", async () => {
    proposal = { tuning: { maxContext: 16_384 }, contextTokens: 16_384, eightBits: false };
    await openProject();
    fireEvent.click(await screen.findByRole("button", { name: "Ver cuánto le cabe" }, SLOW));
    await screen.findByRole("button", { name: "Dejarlo como estaba" }, SLOW);
    // Se carga desde el Chat, que no sabe nada de esto.
    await go("Chat");
    app.contextTokens = 32_768;
    fireEvent.click(await screen.findByRole("button", { name: /^Cargar / }, SLOW));
    await waitFor(() => expect(app.orders).toHaveLength(2), SLOW);
    await go("Programar");
    await waitFor(
      () => expect(screen.queryByRole("button", { name: "Dejarlo como estaba" })).toBeNull(),
      SLOW,
    );
    type("hola");
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
  });

  it("avisa si la conversación se guarda en 4 bits", async () => {
    const profiles = app.backend.llamaProfiles as { profile: { id: string; tuning: object } }[];
    profiles.find(({ profile }) => profile.id === QWEN)!.profile.tuning = { kv: "q4_0" };
    await openProject();
    expect(await screen.findByText(/en 4 bits \(q4_0\)/, undefined, SLOW)).toBeTruthy();
  });
});
