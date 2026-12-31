/**
 * T9 · fase 2c — Usar aplicaciones: el botón y su panel, «Usar» y `/`, la tarjeta que pide
 * permiso, los pasos y el aviso en otras secciones. En Programar van de una en una. Con la
 * `App` real y Rust imitado.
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

import type { PermissionDto } from "../../../lib/apps";
import type { StepDto } from "../../../lib/inference";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import {
  ChatApp,
  GPT,
  SLOW,
  box,
  go,
  messages,
  openConversation,
  send,
  type,
  wait,
} from "../../workspace/__tests__/chatAppKit";
import { CHAT_JARGON } from "../../workspace/plainText";
import { app as appOf, tool, type FakeApps } from "./fakeApps";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
let rust: FakeApps;
function start(options = {}): void {
  app = new ChatApp(invokeMock, channels, options);
  app.status = app.loaded(GPT);
  app.contextTokens = 32_768;
  rust = app.apps;
  rust.list = [
    appOf("documentos", {
      name: "Documentos",
      ready: "documents",
      folders: [{ path: "C:\\Trabajo\\Contratos", access: "read" }],
      tools: [tool("read"), tool("search")],
    }),
    appOf("internet", { name: "Internet", ready: "internet", internet: true }),
    appOf("notas", { state: "unconfirmed" }),
  ];
}
beforeEach(() => start());
afterEach(() => {
  if (app.ipc.activeTurnRequestId !== null) app.ipc.emitTerminalForActiveTurn("completed");
  app.close();
});

const press = async (name: string | RegExp) =>
  fireEvent.click(await screen.findByRole("button", { name }, SLOW));
const opener = () => screen.findByRole("button", { name: /^Aplicaciones: / }, SLOW);
const PANEL = /^(Aplicaciones de esta conversación|Usar una aplicación)$/;
const openPanel = async () => {
  fireEvent.click(await opener());
  return within(await screen.findByRole("group", { name: PANEL }, SLOW));
};
const toggle = (name: string) =>
  screen.findByRole<HTMLButtonElement>("switch", { name: `Encender «${name}»` }, SLOW);
const chip = () =>
  screen.queryByRole("button", { name: /^No usar .* en esta pregunta$/ })?.parentElement
    ?.textContent ?? null;
const lastApps = () => app.sent().slice(-1)[0]!.apps;

const step = (more: Partial<StepDto> = {}): StepDto => ({
  position: 1,
  source: "app",
  tool: "documentos/read",
  target: "Documentos",
  query: "nave-7.docx",
  status: "waiting",
  error: null,
  firstLine: null,
  lastLine: null,
  total: null,
  cut: false,
  dropped: false,
  elapsedMs: null,
  arguments: '{"source":"nave-7.docx","max_tokens":4000}',
  ...more,
});
const permission = (more: Partial<PermissionDto> = {}): PermissionDto => ({
  id: "permiso-1",
  kind: "app",
  app: "documentos",
  name: "Documentos",
  tool: "read",
  arguments: { source: "C:\\Trabajo\\Contratos\\nave-7.docx", max_tokens: 4000 },
  canLast: true,
  caged: true,
  canSend: false,
  folders: [{ path: "C:\\Trabajo\\Contratos", access: "read" }],
  hasRead: false,
  ...more,
});
let index = 1_000;
const emit = (event: Record<string, unknown>) =>
  app.ipc.emit(app.ipc.lastChannelIndex, {
    requestId: app.ipc.activeTurnRequestId,
    index: (index += 1),
    ...event,
  });
/** Pregunta algo y deja la respuesta en marcha. */
const answering = async (text = "¿Y la fianza?") => {
  await send(text);
  await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
};
const ask = (more: Partial<PermissionDto> = {}, waiting: Partial<StepDto> = {}) => {
  emit({ type: "step", step: step(waiting) });
  emit({ type: "permission", permission: permission(more) });
};
const card = (name = "Documentos quiere usar read") =>
  screen.findByRole("alertdialog", { name }, SLOW);

describe("encenderlas en el Chat", () => {
  it("sin ninguna encendida, la pregunta viaja exactamente como siempre", async () => {
    await app.open();
    await opener();
    await app.ask("hola");
    expect(Object.keys(app.sent()[0]!)).not.toContain("apps");
  });

  it("sin ninguna añadida no se pregunta nada, y el panel lleva a añadirlas", async () => {
    rust.list = [];
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    const panel = await openPanel();
    expect(await panel.findByText(/Todavía no tienes ninguna/)).toBeTruthy();
    expect(rust.of("apps_here")).toEqual([]);
    await press("Añadir una");
    expect(await screen.findByText("Da a tus modelos con qué trabajar", undefined, SLOW)).toBeTruthy();
  });

  it("en una conversación nueva espera a la primera pregunta, y después sigue encendida", async () => {
    await app.open();
    const panel = await openPanel();
    expect(panel.getByText("Contratos, solo leer · Sin Internet")).toBeTruthy();
    fireEvent.click(await toggle("Documentos"));
    expect((await opener()).textContent).toBe("1 aplicación");
    expect(rust.of("app_switch")).toEqual([]);
    await app.ask("hola");
    expect(lastApps()).toEqual({ switchOn: ["documentos"], call: null });
    expect((await opener()).textContent).toBe("1 aplicación");
    // Ya la tiene Rust: no se vuelve a mandar.
    await app.ask("otra");
    expect(lastApps()).toBeUndefined();
    await press(/^Nueva conversación/);
    await waitFor(async () => expect((await opener()).textContent).toBe("Aplicaciones"), SLOW);
  });

  it("en una que ya existe, se guarda al pulsar", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    await openPanel();
    fireEvent.click(await toggle("Internet"));
    await waitFor(() =>
      expect(rust.of("app_switch")).toEqual([{ conversationId: "c1", id: "internet", on: true }]),
    );
    await waitFor(async () =>
      expect((await toggle("Internet")).getAttribute("aria-checked")).toBe("true"),
    );
    fireEvent.click(await toggle("Internet"));
    await waitFor(() => expect(rust.of("app_switch")[1]).toMatchObject({ on: false }));
  });

  it("la que no está lista no se enciende, dice qué le falta y lleva a mirarla", async () => {
    await app.open();
    const panel = await openPanel();
    expect((await toggle("notas")).disabled).toBe(true);
    expect(panel.getByText("Falta confirmarla.")).toBeTruthy();
    await press("Mirar «notas»");
    expect(await screen.findByRole("heading", { name: "Ajustar «notas»" }, SLOW)).toBeTruthy();
  });

  it("con un modelo que no sabe usarlas, lo dice y no deja encenderlas", async () => {
    app.tools[GPT] = false;
    await app.open();
    const panel = await openPanel();
    expect(await panel.findByText(/Este modelo no sabe usar aplicaciones/)).toBeTruthy();
    expect((await toggle("Documentos")).disabled).toBe(true);
    expect(
      screen.getByRole<HTMLButtonElement>("button", { name: /^Usar «Documentos»/ }).disabled,
    ).toBe(true);
    // Ni salen al escribir «/».
    type("/");
    await wait(50);
    expect(screen.queryAllByRole("option")).toEqual([]);
  });

  it("con todas apagadas se dice, y se pueden encender desde ahí", async () => {
    rust.on = false;
    await app.open();
    const panel = await openPanel();
    expect(await panel.findByText("Las aplicaciones están apagadas.")).toBeTruthy();
    expect(screen.queryByRole("switch", { name: "Encender «Documentos»" })).toBeNull();
    await press("Encenderlas");
    expect(await toggle("Documentos")).toBeTruthy();
    expect(rust.of("apps_switch_all")).toEqual([{ on: true }]);
  });

  it("dice lo que ocupan: en Sencillo, en parte de su sitio; en Avanzado, en tokens", async () => {
    rust.list = [appOf("grande", { tools: [tool("a", { tokens: 9_000 })] })];
    await app.open();
    const panel = await openPanel();
    fireEvent.click(await toggle("grande"));
    expect(await panel.findByText("ocupan el 27 % de su sitio")).toBeTruthy();
    expect(panel.getByText(/Ocupan mucho sitio para este modelo/)).toBeTruthy();
    expect(screen.getByRole("group", { name: PANEL }).textContent).not.toMatch(CHAT_JARGON);
  });
});

describe("«Usar» una", () => {
  it("la enciende, la pone encima de lo escrito y solo vale para esa pregunta", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    await openPanel();
    await press("Usar «Documentos» en la próxima pregunta");
    await waitFor(() => expect(chip()).toBe("Documentos"), SLOW);
    expect(rust.of("app_switch")).toMatchObject([{ id: "documentos", on: true }]);
    expect(box().placeholder).toBe("Di qué quieres que haga con «Documentos»");
    await app.ask("¿De cuánto es la fianza?");
    expect(lastApps()).toEqual({ switchOn: [], call: "documentos" });
    expect(chip()).toBeNull();
    await app.ask("¿Y el aviso?");
    expect(lastApps()).toBeUndefined();
  });

  it("también con `/`, y se quita borrando con el cuadro vacío", async () => {
    await app.open();
    await opener();
    type("/doc resume el contrato");
    box().setSelectionRange(4, 4);
    fireEvent.select(box());
    const option = await screen.findByRole("option", undefined, SLOW);
    expect(option.textContent).toBe(
      "/documentosLee PDF, Word, Excel y PowerPoint.aplicación",
    );
    fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(chip()).toBe("Documentos"), SLOW);
    expect(box().value).toBe("resume el contrato");
    type("");
    fireEvent.keyDown(box(), { key: "Backspace" });
    await waitFor(() => expect(chip()).toBeNull(), SLOW);
  });

  it("si se quita la que estaba elegida o encendida, el borrador la suelta", async () => {
    await app.open();
    await openPanel();
    fireEvent.click(await toggle("Internet"));
    await press("Usar «Documentos» en la próxima pregunta");
    await waitFor(() => expect(chip()).toBe("Documentos"), SLOW);
    await go("Habilidades");
    fireEvent.click(await screen.findByRole("tab", { name: "Aplicaciones" }, SLOW));
    for (const name of ["Documentos", "Internet"]) {
      await press(`Más acciones para «${name}»`);
      await press("Quitar");
      const ask = await screen.findByRole("alertdialog", { name: `Quitar «${name}»` }, SLOW);
      fireEvent.click(within(ask).getByRole("button", { name: "Quitar" }));
      await screen.findByText(`«${name}» quitada.`, undefined, SLOW);
    }
    await go("Chat");
    await waitFor(() => expect(chip()).toBeNull(), SLOW);
    await app.ask("hola");
    expect(lastApps()).toBeUndefined();
  });

  it("si Rust la rechaza, lo escrito y la elegida vuelven al cuadro con el motivo", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    await openPanel();
    await press("Usar «Documentos» en la próxima pregunta");
    await waitFor(() => expect(chip()).toBe("Documentos"), SLOW);
    app.intercept = (command) => {
      if (command === "protected_turn_begin") throw { code: "appNotReady", message: "x" };
      return undefined;
    };
    await send("Léelo");
    expect(
      await screen.findByText(/Esa aplicación no está lista para usarse/, undefined, SLOW),
    ).toBeTruthy();
    expect([box().value, chip()]).toEqual(["Léelo", "Documentos"]);
    expect(within(messages()).queryByText("Léelo")).toBeNull();
    app.intercept = () => undefined;
  });

  it("al contestar otra vez se vuelve a elegir la que eligió el usuario", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await openConversation("Vieja");
    await openPanel();
    await press("Usar «Documentos» en la próxima pregunta");
    await waitFor(() => expect(chip()).toBe("Documentos"), SLOW);
    await app.ask("¿La fianza?");
    fireEvent.click((await screen.findAllByRole("button", { name: "Contestar otra vez" }, SLOW)).slice(-1)[0]!);
    await waitFor(() => expect(app.sent()).toHaveLength(2), SLOW);
    expect(lastApps()).toEqual({ switchOn: [], call: "documentos" });
  });
});

describe("el permiso", () => {
  beforeEach(() => start({ manualWorker: true }));

  it("enseña todo lo que se envía, y los botones no valen hasta medio segundo después", async () => {
    await app.open();
    await answering();
    ask();
    const shown = await card();
    expect(shown.textContent).toContain("C:\\Trabajo\\Contratos\\nave-7.docx");
    expect(shown.textContent).toContain("max_tokens4000");
    expect(shown.textContent).toContain("Encerrada: solo lee «Contratos» y no tiene Internet.");
    expect(shown.textContent).toContain("No caduca");
    // Un clic que ya se iba a dar no concede nada.
    const once = within(shown).getByRole<HTMLButtonElement>("button", { name: "Permitir una vez" });
    expect(once.disabled).toBe(true);
    fireEvent.click(once);
    expect(rust.of("app_permit")).toEqual([]);
    // Lo dice también el cuadro de escribir, y el foco no se ha movido de él.
    expect(screen.getByRole("status", { name: "Estado del chat" }).textContent).toContain(
      "Esperando tu permiso",
    );
    expect(document.activeElement).toBe(box());
    await waitFor(() => expect(once.disabled).toBe(false), { timeout: 2_000 });
    fireEvent.click(once);
    await waitFor(() =>
      expect(rust.of("app_permit")).toEqual([{ call: "permiso-1", reply: "once" }]),
    );
    // Dos clics seguidos no son dos respuestas.
    expect(once.disabled).toBe(true);
    emit({ type: "step", step: step({ status: "running", decision: "once" }) });
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  });

  it("mientras espera a que contestes no se mueve nada: puede ser mucho rato", async () => {
    await app.open();
    await answering();
    const moving = () => document.querySelectorAll(".law-chat__round-ring, .law-chat__live").length;
    await waitFor(() => expect(moving()).toBe(2), SLOW);
    ask();
    await card();
    expect(moving()).toBe(0);
    // Y se sigue pudiendo detener.
    expect(screen.getByRole("button", { name: "Detener" })).toBeTruthy();
  });

  it("«En esta conversación» y «No» dicen justo eso", async () => {
    await app.open();
    await answering();
    ask();
    let shown = await card();
    await waitFor(
      () =>
        expect(
          within(shown).getByRole<HTMLButtonElement>("button", { name: "En esta conversación" })
            .disabled,
        ).toBe(false),
      { timeout: 2_000 },
    );
    fireEvent.click(within(shown).getByRole("button", { name: "En esta conversación" }));
    emit({ type: "step", step: step({ status: "done", decision: "conversation" }) });
    ask({ id: "permiso-2", tool: "search", arguments: {} }, { position: 2 });
    shown = await card("Documentos quiere usar search");
    // La siguiente vuelve a esperar su medio segundo.
    const no = within(shown).getByRole<HTMLButtonElement>("button", { name: "No" });
    expect(no.disabled).toBe(true);
    expect(shown.textContent).toContain("No se le envía ningún dato.");
    await waitFor(() => expect(no.disabled).toBe(false), { timeout: 2_000 });
    fireEvent.click(no);
    await waitFor(() =>
      expect(rust.of("app_permit")).toEqual([
        { call: "permiso-1", reply: "conversation" },
        { call: "permiso-2", reply: "no" },
      ]),
    );
  });

  it("si puede salir del equipo, avisa y no ofrece dejarlo para siempre", async () => {
    await app.open();
    await answering();
    ask({
      app: "internet",
      name: "Internet",
      tool: "search",
      canLast: false,
      canSend: true,
      hasRead: true,
      folders: [],
      arguments: { query: "fianza\u200Bsecreta" },
    });
    const shown = await card("Internet quiere usar search");
    expect(shown.textContent).toContain("ya ha leído archivos o páginas");
    expect(shown.textContent).toContain("Encerrada: no ve tus archivos y usa Internet.");
    expect(within(shown).queryByRole("button", { name: "En esta conversación" })).toBeNull();
    // Lo que no se ve de un texto se marca: podría ir algo escondido.
    expect(within(shown).getByTitle("Carácter que no se ve: U+200B")).toBeTruthy();
  });

  it("si no se puede contestar, se dice y se puede volver a intentar", async () => {
    rust.fails.app_permit = { code: "app.error.tooLate", params: {} };
    await app.open();
    await answering();
    ask();
    const once = within(await card()).getByRole<HTMLButtonElement>("button", {
      name: "Permitir una vez",
    });
    await waitFor(() => expect(once.disabled).toBe(false), { timeout: 2_000 });
    fireEvent.click(once);
    expect((await within(await card()).findByRole("alert")).textContent).toContain(
      "Ya no espera tu permiso.",
    );
    expect(once.disabled).toBe(false);
  });

  it("en otra sección lo avisa el menú; en otra conversación, un aviso que lleva a ella", async () => {
    app.seed("c1", "Vieja", 1);
    await app.open();
    await answering("la nueva");
    ask();
    await card();
    await openConversation("Vieja");
    expect(await screen.findByText("El modelo espera tu permiso en otra conversación.")).toBeTruthy();
    await go("Sistema");
    const alert = await screen.findByRole("button", { name: "Chat: esperando tu permiso" }, SLOW);
    fireEvent.click(alert);
    await press("Ir a contestar");
    expect(await card()).toBeTruthy();
    // Donde ya se está, el menú no lo repite.
    expect(screen.queryByRole("button", { name: "Chat: esperando tu permiso" })).toBeNull();
  });

  it("«Detener» mientras espera quita la tarjeta y el paso queda detenido", async () => {
    await app.open();
    await answering();
    ask();
    await card();
    app.ipc.emitTerminalForActiveTurn("cancelled");
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull(), SLOW);
    expect(await screen.findByText(/— detenido/, undefined, SLOW)).toBeTruthy();
  });
});

describe("lo que se ve en la respuesta", () => {
  beforeEach(() => start({ manualWorker: true }));

  it("qué se usó, qué se envió, qué leyó el modelo y qué decidiste", async () => {
    await app.open();
    await answering();
    emit({
      type: "step",
      step: step({
        status: "done",
        decision: "once",
        elapsedMs: 5,
        reads: "La fianza es de 1.350 €.",
      }),
    });
    emit({
      type: "step",
      step: step({ position: 2, tool: "documentos/search", query: "fianza", status: "done", decision: "before", elapsedMs: 12, reads: "" }),
    });
    emit({
      type: "step",
      step: step({ position: 3, status: "failed", error: "appSilent", decision: "once" }),
    });
    emit({ type: "delta", text: "Son 1.350 €." });
    app.ipc.emitTerminalForActiveTurn("completed");
    const shown = within(messages());
    expect(await shown.findByText(/^Ha usado Documentos · 3 pasos/, undefined, SLOW)).toBeTruthy();
    const read = shown.getByText("Documentos · read «nave-7.docx» · 5 ms · permitido una vez");
    const inside = read.closest("details")!;
    expect(inside.textContent).toContain("max_tokens4000");
    expect(inside.textContent).toContain("La fianza es de 1.350 €.");
    expect(inside.textContent).toContain("No se guarda");
    expect(
      shown.getByText("Documentos · search «fianza» · 12 ms · ya permitido en esta conversación"),
    ).toBeTruthy();
    expect(shown.getByText("No contestó nada.")).toBeTruthy();
    expect(shown.getByText(/no contestó a tiempo/)).toBeTruthy();
  });

  it("lo que se tarda en contestar al permiso no cuenta como tiempo del modelo", async () => {
    // El controlador se queda con el reloj al crearse: se cambia antes.
    const real = Date.now;
    let late = 0;
    const clock = vi.spyOn(Date, "now").mockImplementation(() => real() + late);
    await app.open();
    await answering();
    ask();
    await card();
    late = 90_000;
    emit({ type: "step", step: step({ status: "running", decision: "once" }) });
    emit({ type: "step", step: step({ status: "done", decision: "once", elapsedMs: 5 }) });
    emit({ type: "delta", text: "Son 1.350 €." });
    app.ipc.emitTerminalForActiveTurn("completed");
    const line = await within(messages()).findByText(/^Ha usado Documentos · /, undefined, SLOW);
    clock.mockRestore();
    expect(line.textContent).toMatch(/ s$/);
    expect(line.textContent).not.toContain("min");
  });

  it("si dices que no, lo dice la pantalla, conteste lo que conteste el modelo", async () => {
    await app.open();
    await answering();
    emit({
      type: "step",
      step: step({ tool: "notas/write_note", target: "Notas", query: "lunes.md", status: "failed", error: "denied", decision: "no" }),
    });
    emit({ type: "delta", text: "Ya está apuntado." });
    emit({ type: "finish", reason: "toolDenied" });
    app.ipc.emitTerminalForActiveTurn("completed");
    const shown = within(messages());
    expect(
      await shown.findByText(/^No se ha hecho nada · dijiste que no a 1 llamada/, undefined, SLOW),
    ).toBeTruthy();
    expect(shown.getByText("No se ha hecho: Notas · write_note «lunes.md»")).toBeTruthy();
    expect(shown.getByText(/Has dicho que no dos veces/)).toBeTruthy();
  });

  it("al volver a abrirla se ve lo que se envió, y que lo que contestó no se guarda", async () => {
    app.seed("c1", "Vieja", 1);
    app.intercept = async (command, args) => {
      if (command !== "protected_conversation_get") return undefined;
      const steps = [step({ status: "done", decision: "once" })];
      return { ...((await app.ipc.invoke(command, args)) as object), steps: { "c1-m1": steps } };
    };
    await app.open();
    await openConversation("Vieja");
    const shown = within(messages());
    const line = await shown.findByText(/^Documentos · read «nave-7\.docx»/, undefined, SLOW);
    expect(line.closest("details")!.textContent).toContain("Lo que contestó no se guarda.");
  });
});

describe("en Programar", () => {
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

  it("no se encienden: se elige una en cada pregunta, y el panel dice por qué", async () => {
    await enter();
    const panel = await openPanel();
    expect(await panel.findByText(/Aquí van de una en una/)).toBeTruthy();
    expect(panel.queryByRole("switch")).toBeNull();
    await press("Usar «Documentos» en la próxima pregunta");
    await waitFor(() => expect(chip()).toBe("Documentos"), SLOW);
    expect((await opener()).textContent).toBe("1 aplicación");
    expect(rust.of("app_switch")).toEqual([]);
    await send("¿Qué dice la documentación?");
    await waitFor(() => expect(app.sent()).toHaveLength(1), SLOW);
    expect(lastApps()).toEqual({ switchOn: [], call: "documentos" });
    await waitFor(() => expect(chip()).toBeNull(), SLOW);
    expect(rust.of("apps_here")).toEqual([]);
  });
});

describe("en inglés", () => {
  it("la tarjeta y los pasos salen en inglés, con el nombre de la preparada", async () => {
    start({ manualWorker: true });
    setPreferences("en", "simple");
    await app.open("en");
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "hi" } });
    await waitFor(() =>
      expect(screen.getByRole<HTMLButtonElement>("button", { name: "Send" }).disabled).toBe(false),
    );
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
    ask();
    const shown = await card("Documents wants to use read");
    expect(shown.textContent).toContain("Confined: it only reads “Contratos” and has no Internet.");
  });
});
