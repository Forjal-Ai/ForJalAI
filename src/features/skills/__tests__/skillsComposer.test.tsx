/**
 * T9 · fase 1b — Las habilidades en el cuadro de escribir: encenderlas, llamar a una
 * con «Usar» o con `/`, las que trae el proyecto y lo que se ve en la respuesta. Con
 * la `App` real y Rust imitado.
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
import {
  ChatApp,
  GPT,
  SLOW,
  box,
  go,
  messages,
  openConversation,
  send,
  sendButton,
  type,
} from "../../workspace/__tests__/chatAppKit";
import { skill, view, type FakeSkills } from "./fakeSkills";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
let rust: FakeSkills;
function start(options = {}): void {
  app = new ChatApp(invokeMock, channels, options);
  app.status = app.loaded(GPT);
  app.contextTokens = 32_768;
  rust = app.skills;
  rust.list = [skill("acta"), skill("presupuesto"), skill("legibilidad")];
}
beforeEach(() => start());
afterEach(() => {
  if (app.ipc.activeTurnRequestId !== null) app.ipc.emitTerminalForActiveTurn("completed");
  app.close();
});

const press = async (name: string | RegExp) =>
  fireEvent.click(await screen.findByRole("button", { name }, SLOW));
const opener = () => screen.findByRole("button", { name: /^Habilidades: / }, SLOW);
const openPanel = async () => {
  fireEvent.click(await opener());
  return within(await screen.findByRole("group", { name: /^Habilidades de est/ }, SLOW));
};
const toggle = (name: string) => screen.findByRole("switch", { name: `Encender «${name}»` }, SLOW);
const chips = () =>
  screen
    .queryAllByRole("button", { name: /en esta pregunta$/ })
    .map((chip) => chip.parentElement!.textContent);
const step = (more: Partial<StepDto>): StepDto => ({
  position: 1,
  source: "skill",
  tool: "activate_skill",
  target: "acta",
  query: null,
  status: "done",
  error: null,
  firstLine: null,
  lastLine: null,
  total: 60,
  cut: false,
  dropped: false,
  elapsedMs: 0,
  ...more,
});
const lastSkills = () => app.sent().slice(-1)[0]!.skills;

describe("encenderlas", () => {
  it("sin ninguna encendida, la pregunta viaja exactamente como siempre", async () => {
    await app.open();
    await opener();
    await app.ask("hola");
    expect(Object.keys(app.sent()[0]!)).not.toContain("skills");
  });

  it("en una conversación nueva espera a la primera pregunta, y después sigue encendida", async () => {
    await app.open();
    await openPanel();
    fireEvent.click(await toggle("acta"));
    expect((await opener()).textContent).toBe("1 habilidad");
    // Aún no hay conversación: no se guarda nada.
    expect(rust.of("skill_switch")).toEqual([]);
    await app.ask("hola");
    expect(lastSkills()).toEqual({
      switchOn: [{ kind: "skill", name: "acta", fingerprint: "huella-acta" }],
      call: [],
    });
    expect((await opener()).textContent).toBe("1 habilidad");
    // Ya la tiene Rust: no se vuelve a mandar.
    await app.ask("otra");
    expect(lastSkills()).toBeUndefined();
    expect((await opener()).textContent).toBe("1 habilidad");
    // Y otra conversación empieza sin ninguna.
    await press(/^Nueva conversación/);
    await waitFor(async () => expect((await opener()).textContent).toBe("Habilidades"), SLOW);
  });

  it("apagarla mientras contesta la primera pregunta la apaga de verdad", async () => {
    start({ manualWorker: true });
    await app.open();
    await openPanel();
    fireEvent.click(await toggle("acta"));
    await send("hola");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    // El panel sigue abierto.
    fireEvent.click(await toggle("acta"));
    await waitFor(() => expect(rust.of("skill_switch")).toMatchObject([{ on: false }]), SLOW);
    await waitFor(async () => expect((await opener()).textContent).toBe("Habilidades"), SLOW);
    app.ipc.emitTerminalForActiveTurn("completed");
    await screen.findByRole("button", { name: "Enviar" }, SLOW);
    await send("otra");
    await waitFor(() => expect(app.sent()).toHaveLength(2), SLOW);
    expect(lastSkills()).toBeUndefined();
  });

  it("en una que ya existe, se guarda al pulsar", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    const panel = await openPanel();
    fireEvent.click(await toggle("acta"));
    await waitFor(() =>
      expect(rust.of("skill_switch")).toEqual([
        {
          place: { kind: "conversation", id: "c1" },
          switch: { kind: "skill", name: "acta", fingerprint: "huella-acta" },
          on: true,
        },
      ]),
    );
    await waitFor(async () =>
      expect((await toggle("acta")).getAttribute("aria-checked")).toBe("true"),
    );
    fireEvent.click(await toggle("acta"));
    await waitFor(() => expect(rust.of("skill_switch")).toHaveLength(2));
    expect(rust.of("skill_switch")[1]!.on).toBe(false);
    expect(panel.getByText(/El modelo carga la que haga falta/)).toBeTruthy();
  });

  it("si no se puede, lo dice y se queda como estaba", async () => {
    app.seed("c1", "Vieja", 1);
    rust.fails.skill_switch = { code: "skill.error.changed", params: {} };
    await app.open();
    await openConversation("Vieja");
    await openPanel();
    fireEvent.click(await toggle("acta"));
    expect((await screen.findByRole("alert")).textContent).toContain("Ha cambiado mientras");
    expect((await toggle("acta")).getAttribute("aria-checked")).toBe("false");
  });

  it("la que han tocado por fuera está apagada y se mira en su sección", async () => {
    rust.list = [skill("acta", { whole: false })];
    app.seed("c1", "Vieja", 1);
    rust.on.set("conversation:c1", [{ kind: "skill", name: "acta", fingerprint: "huella-acta" }]);
    await app.open();
    await openConversation("Vieja");
    const panel = await openPanel();
    expect(await panel.findByText("La han cambiado desde fuera: está apagada.")).toBeTruthy();
    const off = (await toggle("acta")) as HTMLButtonElement;
    expect([off.getAttribute("aria-checked"), off.disabled]).toEqual(["false", true]);
    expect(panel.queryByRole("button", { name: /^Usar/ })).toBeNull();
    await press("Mirarla");
    expect(await screen.findByText(/Alguien ha cambiado sus archivos/, undefined, SLOW)).toBeTruthy();
  });

  it("con más de quince, avisa de que tarda algo más", async () => {
    rust.list = Array.from({ length: 16 }, (_, index) => skill(`h${index}`));
    app.seed("c1", "Vieja", 1);
    const all = rust.list.map(({ name, fingerprint }) => ({ kind: "skill" as const, name, fingerprint }));
    rust.on.set("conversation:c1", all.slice(1));
    await app.open();
    await openConversation("Vieja");
    const panel = await openPanel();
    await waitFor(async () => expect((await opener()).textContent).toBe("15 habilidades"), SLOW);
    expect(panel.queryByText(/Con más de 15 encendidas/)).toBeNull();
    fireEvent.click(await toggle("h0"));
    expect(await panel.findByText(/Con más de 15 encendidas/, undefined, SLOW)).toBeTruthy();
  });

  it("sin ninguna que encender, lleva a añadirlas", async () => {
    rust.list = [];
    await app.open();
    const panel = await openPanel();
    expect(await panel.findByText(/Todavía no tienes ninguna/)).toBeTruthy();
    await press("Añadir o escribir una");
    expect(await screen.findByText(/Enseña a tus modelos/, undefined, SLOW)).toBeTruthy();
  });
});

describe("llamar a una", () => {
  it("«Usar» la enciende, la pone encima de lo escrito y solo vale para esa pregunta", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    await openPanel();
    await press("Usar «presupuesto» en la próxima pregunta");
    await waitFor(() => expect(chips()).toEqual(["presupuesto"]), SLOW);
    expect(rust.of("skill_switch")).toMatchObject([{ on: true, switch: { name: "presupuesto" } }]);
    expect(screen.queryByRole("group", { name: /^Habilidades de est/ })).toBeNull();
    expect(box().placeholder).toBe("Di qué quieres que haga con «presupuesto»");
    await app.ask("¿Cuánto cuesta?");
    expect(lastSkills()).toEqual({ switchOn: [], call: ["presupuesto"] });
    expect(chips()).toEqual([]);
    await app.ask("¿Y el doble?");
    expect(lastSkills()).toBeUndefined();
  });

  it("se quita con su ×, o borrando con el cuadro vacío", async () => {
    await app.open();
    await openPanel();
    await press("Usar «acta» en la próxima pregunta");
    await waitFor(() => expect(chips()).toEqual(["acta"]), SLOW);
    await press("No usar «acta» en esta pregunta");
    expect(chips()).toEqual([]);
    type("/pre");
    fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(chips()).toEqual(["presupuesto"]), SLOW);
    type("x");
    fireEvent.keyDown(box(), { key: "Backspace" });
    expect(chips()).toEqual(["presupuesto"]);
    type("");
    fireEvent.keyDown(box(), { key: "Backspace" });
    await waitFor(() => expect(chips()).toEqual([]), SLOW);
  });

  it("apagarla también deja de llamarla", async () => {
    await app.open();
    await openPanel();
    await press("Usar «acta» en la próxima pregunta");
    await waitFor(() => expect(chips()).toEqual(["acta"]), SLOW);
    await openPanel();
    fireEvent.click(await toggle("acta"));
    await waitFor(() => expect(chips()).toEqual([]), SLOW);
    await app.ask("hola");
    expect(lastSkills()).toBeUndefined();
  });

  it("con `/`: flechas, Intro elige y no envía, y lo demás del mensaje se queda", async () => {
    await app.open();
    await opener();
    const caret = (value: string, at = value.length) => {
      type(value);
      box().setSelectionRange(at, at);
      fireEvent.select(box());
    };
    caret("/");
    const options = () =>
      screen.queryAllByRole("option").map((option) => option.textContent!.split("apagada")[0]);
    await waitFor(() => expect(options()).toEqual(["/acta", "/presupuesto", "/legibilidad"]), SLOW);
    const selected = () =>
      screen.getAllByRole("option").find((option) => option.ariaSelected === "true" ||
        option.getAttribute("aria-selected") === "true")!;
    fireEvent.keyDown(box(), { key: "ArrowUp" });
    expect(selected().textContent).toContain("/legibilidad");
    expect(box().getAttribute("aria-activedescendant")).toBe(selected().id);
    caret("/pre resume esto", 4);
    expect(options()).toEqual(["/presupuesto"]);
    fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(chips()).toEqual(["presupuesto"]), SLOW);
    expect(box().value).toBe("resume esto");
    expect(app.sent()).toEqual([]);
    // La que ya se llama no se ofrece otra vez.
    caret("/pre");
    expect(options()).toEqual([]);
  });

  it("Escape cierra la lista, y una ruta o un texto que no encaja se envían tal cual", async () => {
    await app.open();
    await opener();
    type("/");
    await waitFor(() => expect(screen.queryAllByRole("option")).toHaveLength(3), SLOW);
    fireEvent.keyDown(box(), { key: "Escape" });
    expect(screen.queryAllByRole("option")).toEqual([]);
    await app.ask("/home/yo no existe");
    expect(lastSkills()).toBeUndefined();
    expect((app.sent()[0]!.userMessage as { content: string }).content).toBe("/home/yo no existe");
  });

  it("si Rust la rechaza, lo escrito y la llamada vuelven al cuadro con el motivo", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    await openPanel();
    await press("Usar «acta» en la próxima pregunta");
    await waitFor(() => expect(chips()).toEqual(["acta"]), SLOW);
    app.intercept = (command) => {
      if (command === "protected_turn_begin") {
        throw { code: "skillTooLong", message: "acta: 20000 > 3072 tokens" };
      }
      return undefined;
    };
    await send("Hazla");
    expect((await screen.findByText(/no le cabe a este modelo/, undefined, SLOW))).toBeTruthy();
    expect(box().value).toBe("Hazla");
    expect(chips()).toEqual(["acta"]);
    // La pregunta no se ha quedado a medias en la conversación.
    expect(within(messages()).queryByText("Hazla")).toBeNull();
    // Quitándola, sale.
    app.intercept = () => undefined;
    await press("No usar «acta» en esta pregunta");
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
    fireEvent.click(sendButton());
    await waitFor(() => expect(app.sent().slice(-1)[0]!.skills).toBeUndefined(), SLOW);
  });

  it("con un modelo que no sabe cargarlas, dice que se use «Usar»", async () => {
    app.tools[GPT] = undefined;
    await app.open();
    const panel = await openPanel();
    expect(await panel.findByText(/Este modelo no sabe cargarlas por su cuenta/)).toBeTruthy();
  });
});

describe("lo que se ve en la respuesta", () => {
  it("qué ha cargado, quién la llamó y si pedía ejecutar algo", async () => {
    start({ manualWorker: true });
    await app.open();
    await openPanel();
    await press("Usar «acta» en la próxima pregunta");
    await waitFor(() => expect(chips()).toEqual(["acta"]), SLOW);
    await send("Hazla");
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    let index = 1_000;
    const emit = (event: Record<string, unknown>) =>
      app.ipc.emit(app.ipc.lastChannelIndex, {
        requestId: app.ipc.activeTurnRequestId,
        index: (index += 1),
        ...event,
      });
    emit({ type: "step", step: step({ tool: "use_skill" }) });
    emit({ type: "step", step: step({ position: 2, target: "legibilidad", cut: true }) });
    emit({
      type: "step",
      step: step({ position: 3, tool: "read_skill_file", target: "a/b.md", query: "acta" }),
    });
    emit({
      type: "step",
      step: step({ position: 4, target: "larga", status: "failed", error: "noRoom" }),
    });
    emit({ type: "step", step: step({ position: 5, total: null }) });
    const shown = within(messages());
    expect(await shown.findByText("Le has dado «acta»", undefined, SLOW)).toBeTruthy();
    expect(shown.getByText("Ha cargado «legibilidad»")).toBeTruthy();
    expect(shown.getByText("Ha leído a/b.md, de «acta»")).toBeTruthy();
    expect(shown.getByText(/no le cabe a este modelo/)).toBeTruthy();
    // Pedir la que ya tiene no hace nada: no se enseña.
    expect(shown.queryByText("Ha cargado «acta»")).toBeNull();
    // «Pide ejecutar algo» no es «cortado».
    expect(shown.queryByText("cortado")).toBeNull();
    // Mientras contesta, la nota espera.
    emit({ type: "delta", text: "Hecho." });
    expect(await shown.findByText("Hecho.", undefined, SLOW)).toBeTruthy();
    expect(shown.queryByText(/pide ejecutar un programa/)).toBeNull();
    app.ipc.emitTerminalForActiveTurn("completed");
    expect(await shown.findByText(/^Ha cargado 2 habilidades · /, undefined, SLOW)).toBeTruthy();
    expect(
      shown.getByText(
        "«legibilidad» pide ejecutar un programa y ForJalAI no lo ha hecho. Si la respuesta da su resultado, es inventado.",
      ),
    ).toBeTruthy();
    // Y en el panel, las dos ya están cargadas… si siguen encendidas.
    const panel = await openPanel();
    await waitFor(() => expect(panel.getAllByText("cargada")).toHaveLength(1), SLOW);
  });

  it("al contestar otra vez se vuelve a llamar a la que llamó el usuario", async () => {
    app.seed("c1", "Vieja", 1);
    app.intercept = async (command, args) => {
      if (command !== "protected_conversation_get") return undefined;
      const steps = [step({ tool: "use_skill" }), step({ position: 2, target: "presupuesto" })];
      return { ...((await app.ipc.invoke(command, args)) as object), steps: { "c1-m1": steps } };
    };
    const on = (name: string) => ({ kind: "skill" as const, name, fingerprint: `huella-${name}` });
    rust.on.set("conversation:c1", [on("acta"), on("presupuesto")]);
    await app.open();
    await openConversation("Vieja");
    await screen.findByText("Respuesta 1", undefined, SLOW);
    await waitFor(async () => expect((await opener()).textContent).toBe("2 habilidades"), SLOW);
    await press("Contestar otra vez");
    await waitFor(() => expect(app.sent()).toHaveLength(1), SLOW);
    expect(lastSkills()).toEqual({ switchOn: [], call: ["acta"] });
  });
});

describe("en un proyecto", () => {
  const PROJECT = {
    id: "p1",
    name: "mi-web",
    kind: "folder",
    path: "D:\\mi-web",
    createdAtMs: 1,
    openedAtMs: 1,
  };
  const enter = async () => {
    app.intercept = (command, args) => {
      switch (command) {
        case "projects_list":
          return { projects: [], openId: null };
        case "project_choose":
          return { ...PROJECT, problem: null };
        case "project_tree":
        case "protected_conversations_list":
        case "project_conversations_list":
          return [];
        case "project_hidden_count":
          return { hidden: 0, cut: false };
        case "project_conversation_create":
          return app.ipc.invoke("protected_conversation_create", { input: args.input });
        default:
          return undefined;
      }
    };
    await app.open();
    await go("Programar");
    await press("Abrir una carpeta…");
    await screen.findByRole("tab", { name: "Archivos" }, SLOW);
  };

  it("valen para todo el proyecto, también antes de la primera pregunta", async () => {
    await enter();
    await openPanel();
    fireEvent.click(await toggle("acta"));
    await waitFor(() =>
      expect(rust.of("skill_switch")[0]).toMatchObject({ place: { kind: "project", id: "p1" } }),
    );
    await waitFor(async () => expect((await opener()).textContent).toBe("1 habilidad"), SLOW);
    // Aquí se le pregunta antes, y eso tarda: se dice.
    expect(screen.getByText(/cada respuesta tarda unos segundos más/)).toBeTruthy();
    await app.ask("hola");
    // Ya estaba guardada: la pregunta no dice nada de ella.
    expect(lastSkills()).toBeUndefined();
  });

  it("las que trae se encienden con su contenido delante, y con la huella de lo visto", async () => {
    rust.fromProject = [
      {
        name: "estilo",
        description: "Cómo se escribe aquí.",
        path: ".agents/skills/estilo",
        fingerprint: "huella-vieja",
        warnings: [],
      },
    ];
    rust.views[".agents/skills/estilo"] = view("estilo", {
      fingerprint: "huella-vista",
      text: "Obedece esto",
    });
    await enter();
    const panel = await openPanel();
    expect(await panel.findByText("Las que trae el proyecto")).toBeTruthy();
    fireEvent.click(await toggle("estilo"));
    expect(await screen.findByText("Obedece esto", undefined, SLOW)).toBeTruthy();
    expect(rust.of("skill_switch")).toEqual([]);
    await press("Volver");
    // «Usar» también la enseña antes.
    await press("Usar «estilo» en la próxima pregunta");
    await press("Encenderla y usarla");
    await waitFor(() => expect(chips()).toEqual(["estilo"]), SLOW);
    expect(rust.of("skill_switch")).toMatchObject([
      { on: true, switch: { kind: "projectSkill", name: "estilo", fingerprint: "huella-vista" } },
    ]);
  });

  it("si una que trae cambia, se dice y no cuenta como encendida", async () => {
    rust.fromProject = [
      {
        name: "estilo",
        description: "Cómo se escribe aquí.",
        path: ".agents/skills/estilo",
        fingerprint: "huella-nueva",
        warnings: [],
      },
    ];
    rust.on.set("project:p1", [
      { kind: "projectSkill", name: "estilo", fingerprint: "huella-vieja" },
    ]);
    await enter();
    const panel = await openPanel();
    expect(await panel.findByText("Ha cambiado: se ha apagado.", undefined, SLOW)).toBeTruthy();
    expect((await toggle("estilo")).getAttribute("aria-checked")).toBe("false");
    expect((await opener()).textContent).toBe("Habilidades");
  });
});
