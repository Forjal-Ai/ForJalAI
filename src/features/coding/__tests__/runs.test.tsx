/**
 * T10 · fase 1 — Programar: el modelo ejecuta en una copia y, si se le deja, escribe sin
 * preguntar. Con la `App` real y Rust imitado: aquí se comprueba qué se enseña y qué se
 * manda; ejecutar y escribir de verdad se prueban en Rust (`runs/`, `protected/runs`).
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
import type { StepDto } from "../../../lib/inference";
import type { AbilitiesDto, PackagesDto } from "../../../lib/projects";
import { ChatApp, GPT, SLOW, go, messages, send } from "../../workspace/__tests__/chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const project = {
  id: "p1",
  name: "mi-web",
  kind: "folder",
  path: "D:\\mi-web",
  createdAtMs: 1,
  openedAtMs: 1,
  problem: null,
};
const change = (more: Partial<ChangeDto> = {}): ChangeDto => ({
  position: 1,
  path: "a.js",
  state: "proposed",
  creates: false,
  added: 1,
  removed: 1,
  hunks: [{ oldStart: 1, newStart: 1, lines: ["-uno", "+dos"] }],
  result: "huella-1",
  moved: false,
  ...more,
});
const run = (more: Partial<StepDto> = {}): StepDto => ({
  position: 1,
  source: "run",
  tool: "run_command",
  target: null,
  query: "npm test",
  status: "done",
  error: null,
  firstLine: null,
  lastLine: null,
  total: 0,
  cut: false,
  elapsedMs: 420,
  dropped: false,
  ...more,
});

let app: ChatApp;
let abilities: AbilitiesDto;
let packages: PackagesDto;
/** Lo que contesta Rust a cada orden; una función puede fallar. */
let answers: Record<string, (args: Record<string, unknown>) => unknown>;
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

beforeEach(() => {
  answers = {};
  abilities = {
    write: false,
    run: false,
    canWrite: true,
    languages: [
      { id: "node", ready: true, canRemove: false, downloadBytes: 37_000_000 },
      { id: "python", ready: false, canRemove: false, downloadBytes: 46_000_000 },
    ],
    adding: null,
    problem: null,
  };
  packages = {
    asked: 0,
    missing: 0,
    names: [],
    manager: null,
    canInstall: true,
    working: null,
    problem: null,
  };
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
      case "project_create":
        return project;
      case "project_tree":
        return [];
      case "project_hidden_count":
        return { hidden: 0, cut: false };
      case "project_abilities":
        return abilities;
      case "project_packages":
        return packages;
      case "project_birthplace":
        return { path: "C:\\Users\\Ana\\Documents\\ForJalAI", usual: true };
      case "project_ability_set":
        abilities = { ...abilities, [args.ability as string]: args.on };
        return abilities;
      case "app_permit":
        return null;
      case "changes_check":
        return {};
      case "protected_conversations_list":
      case "project_conversations_list":
        return [];
      case "project_conversation_create":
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
const emit = (event: Record<string, unknown>) =>
  app.ipc.emit(app.ipc.lastChannelIndex, {
    requestId: app.ipc.activeTurnRequestId,
    index: 1_000 + (index += 1),
    ...event,
  });
const finish = () => app.ipc.emitTerminalForActiveTurn("completed");

async function open(): Promise<void> {
  await app.open();
  await go("Programar");
  fireEvent.click(await screen.findByRole("button", { name: "Abrir una carpeta…" }, SLOW));
  await screen.findByRole("tab", { name: "Archivos" }, SLOW);
}
async function ask(): Promise<void> {
  await open();
  await send("Arréglalo");
  await waitFor(() => expect(app.ipc.activeTurnRequestId).not.toBeNull(), SLOW);
}
const button = (name: string | RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const power = (name: string) => screen.getByRole<HTMLButtonElement>("switch", { name });
const openPowers = async () => {
  fireEvent.click(await screen.findByRole("button", { name: /^Permisos en este proyecto/ }, SLOW));
  return screen.findByRole("group", { name: "Lo que puede hacer en este proyecto" });
};

const permission = {
  id: "permiso-9",
  kind: "run",
  app: "",
  name: "",
  tool: "run_command",
  arguments: { command: "node a.js\u202Etxt" },
  canLast: true,
  caged: true,
  canSend: false,
  folders: [],
  hasRead: true,
};

describe("cuando quiere ejecutar", () => {
  it("enseña la orden entera, con lo que no se ve marcado, y dice dónde se ejecuta", async () => {
    await ask();
    emit({ type: "step", step: run({ status: "waiting", total: null, elapsedMs: null }) });
    emit({ type: "permission", permission });
    const card = await screen.findByRole("alertdialog", { name: "El modelo quiere ejecutar esto" });
    expect(within(card).getByRole("group", { name: "La orden" }).textContent).toContain("node a.js");
    expect(card.querySelectorAll("mark")).toHaveLength(1);
    expect(card.textContent).toContain("no toca tus archivos");
    // Al principio los botones no valen: un clic que ya se iba a dar no concede nada.
    const once = within(card).getByRole<HTMLButtonElement>("button", { name: "Permitir una vez" });
    fireEvent.click(once);
    expect(calls("app_permit")).toEqual([]);
    await waitFor(() => expect(once.disabled).toBe(false));
    fireEvent.click(once);
    await waitFor(() => expect(calls("app_permit")).toEqual([{ call: "permiso-9", reply: "once" }]));
  });

  it("«Siempre en este proyecto» queda encendido en los permisos", async () => {
    await ask();
    emit({ type: "permission", permission });
    const always = await screen.findByRole<HTMLButtonElement>("button", {
      name: "Siempre en este proyecto",
    });
    await waitFor(() => expect(always.disabled).toBe(false));
    abilities = { ...abilities, run: true };
    fireEvent.click(always);
    expect(
      await screen.findByRole("button", { name: "Permisos en este proyecto: ejecuta solo" }),
    ).toBeTruthy();
    expect(calls("app_permit")).toEqual([{ call: "permiso-9", reply: "conversation" }]);
  });
});

describe("lo que ha ejecutado", () => {
  const line = () => within(messages()).getByRole("list", { name: "Lo que ha hecho" });

  it("se ve mientras espera, mientras corre y cómo acaba; lo que escribió, al abrirlo", async () => {
    await ask();
    emit({ type: "step", step: run({ status: "waiting", total: null, elapsedMs: null }) });
    await waitFor(() =>
      expect(line().textContent).toContain("Quiere ejecutar npm test · esperando tu permiso"),
    );
    emit({ type: "step", step: run({ status: "running", total: null, elapsedMs: null }) });
    await waitFor(() => expect(line().textContent).toContain("Ejecutando npm test"));
    emit({ type: "step", step: run({ total: 1, reads: "Error: 1 !== 2" }) });
    await waitFor(() =>
      expect(line().textContent).toContain(
        "Ha ejecutado npm test · 420 ms — acabó con error (código 1)",
      ),
    );
    expect(within(line()).getByRole("group", { name: /^Lo que ha escrito/ }).textContent).toBe(
      "Error: 1 !== 2",
    );
    emit({ type: "step", step: run({ position: 2, reads: "" }) });
    await waitFor(() => expect(line().textContent).toContain("No ha escrito nada."));
    emit({ type: "delta", text: "Ya va." });
    finish();
    expect(await screen.findByText(/Ha ejecutado 2 cosas, la última bien/)).toBeTruthy();
  });

  it("lo que no llegó a arrancar no dice que se haya ejecutado", async () => {
    await ask();
    const tell = async (step: Partial<StepDto>, text: string) => {
      emit({ type: "step", step: run({ total: null, elapsedMs: null, ...step }) });
      await waitFor(() => expect(line().textContent).toContain(text));
      expect(line().textContent).not.toContain("Ha ejecutado");
    };
    await tell({ status: "failed", error: "denied" }, "No se ha ejecutado npm test");
    await tell({ status: "failed", error: "noPython" }, "— falta Python: se añade en los permisos");
    await tell({ status: "failed", error: "install" }, "— quería bajar paquetes");
    await tell({ status: "cancelled" }, "Ejecutando npm test — detenido");
  });

  it("si no acababa, o le faltaba un paquete, lo dice", async () => {
    await ask();
    emit({ type: "step", step: run({ total: 2 ** 40, elapsedMs: 60_000 }) });
    await waitFor(() => expect(line().textContent).toContain("— no acababa: se paró al minuto"));
    emit({ type: "step", step: run({ total: 2 ** 40 + 1 }) });
    await waitFor(() => expect(line().textContent).toContain("— escribía sin parar"));
    emit({ type: "step", step: run({ total: 2 ** 40 + 2 }) });
    await waitFor(() =>
      expect(line().textContent).toContain("— le falta un paquete que no está instalado"),
    );
    emit({ type: "step", step: run({ total: 2 ** 40 + 3 }) });
    await waitFor(() =>
      expect(line().textContent).toContain("— no había ninguna prueba que hacer"),
    );
  });
});

describe("los permisos del proyecto", () => {
  it("empiezan apagados; encender y apagar se guarda, y el botón lo dice", async () => {
    await open();
    await openPowers();
    expect(power("Escribir sin preguntar").getAttribute("aria-checked")).toBe("false");
    expect(power("Ejecutar sin preguntar").getAttribute("aria-checked")).toBe("false");
    fireEvent.click(power("Escribir sin preguntar"));
    expect(
      await screen.findByRole("button", { name: "Permisos en este proyecto: escribe solo" }),
    ).toBeTruthy();
    fireEvent.click(power("Ejecutar sin preguntar"));
    expect(
      await screen.findByRole("button", { name: "Permisos en este proyecto: escribe y ejecuta" }),
    ).toBeTruthy();
    fireEvent.click(power("Escribir sin preguntar"));
    await screen.findByRole("button", { name: "Permisos en este proyecto: ejecuta solo" });
    expect(calls("project_ability_set")).toEqual([
      { projectId: "p1", ability: "write", on: true },
      { projectId: "p1", ability: "run", on: true },
      { projectId: "p1", ability: "write", on: false },
    ]);
  });

  it("lo que no se puede encender dice por qué, y lo encendido se puede apagar", async () => {
    abilities = {
      ...abilities,
      run: true,
      canWrite: false,
      languages: abilities.languages.map((language) => ({ ...language, ready: false })),
    };
    await open();
    const panel = await openPowers();
    expect(power("Escribir sin preguntar").disabled).toBe(true);
    expect(panel.textContent).toContain("En un .zip no se escribe.");
    expect(panel.textContent).toContain("Falta con qué ejecutar.");
    fireEvent.click(power("Ejecutar sin preguntar"));
    await waitFor(() =>
      expect(power("Ejecutar sin preguntar").getAttribute("aria-checked")).toBe("false"),
    );
    expect(power("Ejecutar sin preguntar").disabled).toBe(true);
  });

  it("si no se puede guardar, lo dice y sigue como estaba", async () => {
    answers.project_ability_set = () => {
      throw { code: "project.error.notOpen", params: {} };
    };
    await open();
    await openPowers();
    fireEvent.click(power("Escribir sin preguntar"));
    expect((await screen.findByRole("alert")).textContent).toContain("No se ha podido cambiar");
    expect(power("Escribir sin preguntar").getAttribute("aria-checked")).toBe("false");
  });

  it("añade Python con un clic, dice por dónde va y al acabar está listo", async () => {
    const python = (more: Partial<AbilitiesDto["languages"][number]>) =>
      abilities.languages.map((language) =>
        language.id === "python" ? { ...language, ...more } : language,
      );
    answers.project_language = () => {
      abilities = { ...abilities, adding: { id: "python", received: 23, total: 46 } };
      return abilities;
    };
    await open();
    const panel = await openPowers();
    fireEvent.click(button("Añadir Python"));
    await waitFor(() => expect(panel.textContent).toContain("Bajando… 50 %"));
    expect(calls("project_language")).toEqual([{ projectId: "p1", id: "python", action: "add" }]);
    abilities = { ...abilities, adding: { id: "python", received: 0, total: 0 } };
    await waitFor(() => expect(panel.textContent).toContain("Preparando…"), SLOW);
    abilities = { ...abilities, adding: null, languages: python({ ready: true, canRemove: true }) };
    await waitFor(() => expect(button("Quitar Python")).toBeTruthy(), SLOW);
    // Al acabar ya no se mira más.
    const looked = calls("project_abilities").length;
    await new Promise((resolve) => setTimeout(resolve, 900));
    expect(calls("project_abilities")).toHaveLength(looked);
  });
});

describe("los paquetes del proyecto", () => {
  const row = () => screen.getByRole("group", { name: "Paquetes del proyecto" });
  const some = { asked: 6, missing: 5, names: ["a", "b", "c", "d", "e"] };

  it("los que faltan se instalan con un botón, y se ve cómo va", async () => {
    packages = { ...packages, ...some };
    answers.project_packages_do = () => {
      packages = { ...packages, working: { stage: "copying", done: 0, total: 0 } };
      return packages;
    };
    await open();
    await openPowers();
    expect(row().textContent).toContain("Faltan 5 de los 6 que pide package.json");
    expect(row().textContent).toContain("a, b, c, d…");
    fireEvent.click(button("Instalar"));
    await waitFor(() => expect(row().textContent).toContain("Preparando los paquetes…"));
    expect(calls("project_packages_do")).toEqual([{ projectId: "p1", action: "install" }]);
    packages = { ...packages, working: { stage: "installing", done: 3 * 1024 * 1024, total: 0 } };
    await waitFor(() => expect(row().textContent).toContain("Instalando… 3 MB"), SLOW);
    packages = { ...packages, working: { stage: "copying", done: 1, total: 8 } };
    await waitFor(() => expect(row().textContent).toContain("Copiando los paquetes… 12 %"), SLOW);
    const trees = calls("project_tree").length;
    packages = { ...packages, missing: 0, names: [], working: null };
    await waitFor(() => expect(row().textContent).toContain("Los 6 que pide, instalados"), SLOW);
    // La carpeta tiene cosas nuevas. Y ya no se mira más.
    await waitFor(() => expect(calls("project_tree").length).toBeGreaterThan(trees));
    const looked = calls("project_packages").length;
    await new Promise((resolve) => setTimeout(resolve, 900));
    expect(calls("project_packages")).toHaveLength(looked);
  });

  it("si se cancela, o no se puede, lo dice", async () => {
    packages = {
      ...packages,
      ...some,
      working: { stage: "installing", done: 0, total: 0 },
    };
    answers.project_packages_do = () => {
      const problem = { code: "packages.error.offline", params: {} };
      packages = { ...packages, working: null, problem };
      return packages;
    };
    await open();
    await openPowers();
    fireEvent.click(within(row()).getByRole("button", { name: "Cancelar" }));
    expect((await within(row()).findByRole("alert")).textContent).toContain("Internet");
    expect(calls("project_packages_do")).toEqual([{ projectId: "p1", action: "cancel" }]);
    expect(within(row()).getByRole("button", { name: "Instalar" })).toBeTruthy();
  });

  it("los que se instalan con otro programa, o sin Node, no se tocan", async () => {
    packages = { ...packages, ...some, manager: "pnpm" };
    await open();
    const panel = await openPowers();
    expect(row().textContent).toContain("Este proyecto usa pnpm");
    expect(within(row()).queryByRole("button")).toBeNull();
    packages = { ...packages, manager: null, canInstall: false };
    fireEvent.click(await screen.findByRole("button", { name: /^Permisos en este proyecto/ }));
    await openPowers();
    await waitFor(() => expect(row().textContent).toContain("falta JavaScript y TypeScript"));
    expect(within(row()).getByRole<HTMLButtonElement>("button").disabled).toBe(true);
    expect(panel.isConnected).toBe(true);
  });

  it("un proyecto que no pide ninguno no dice nada", async () => {
    await open();
    await openPowers();
    expect(screen.queryByRole("group", { name: "Paquetes del proyecto" })).toBeNull();
  });

  it("al aplicar un package.json se ve, junto a él, que se están poniendo", async () => {
    await ask();
    packages = { ...packages, asked: 1, working: { stage: "copying", done: 1, total: 2 } };
    emit({ type: "change", change: change({ path: "web/package.json" }) });
    await screen.findByRole("button", { name: "Aplicar el cambio en web/package.json" });
    expect(screen.queryByRole("group", { name: "Paquetes del proyecto" })).toBeNull();
    emit({ type: "change", change: change({ path: "web/package.json", state: "applied" }) });
    finish();
    await waitFor(() => expect(row().textContent).toBe("Copiando los paquetes… 50 %Cancelar"), SLOW);
  });
});

describe("cuando quiere instalar paquetes", () => {
  const install = (packages: unknown, command = "npm install x") => ({
    ...permission,
    kind: "install",
    arguments: { command, packages },
    canLast: false,
  });
  const show = async (asked: ReturnType<typeof install>, name: string) => {
    await ask();
    emit({ type: "permission", permission: asked });
    return screen.findByRole("alertdialog", { name });
  };
  const names = (card: HTMLElement, group: string) =>
    within(within(card).getByRole("region", { name: group }))
      .getAllByRole("listitem")
      .map((item) => item.textContent);

  it("enseña cuáles, avisa de los nombres y no deja permitirlo para siempre", async () => {
    const card = await show(
      install([
        { name: "vitest@^4", how: "missing" },
        { name: "zod", how: "add" },
        { name: "react\u202E", how: "add" },
        { name: "express", how: "declared" },
        { name: "viejo", how: "remove" },
        { how: "add" },
      ]),
      "El modelo quiere instalar paquetes",
    );
    expect(names(card, "Nuevos en el proyecto")[0]).toBe("zod");
    expect(names(card, "Nuevos en el proyecto")).toHaveLength(2);
    expect(card.querySelectorAll("mark")).toHaveLength(1);
    expect(names(card, "Los pide package.json y no están")).toEqual(["vitest@^4"]);
    expect(names(card, "Los quita")).toEqual(["viejo"]);
    expect(within(card).queryByRole("region", { name: /^Los que ya tienes/ })).toBeNull();
    expect(card.textContent).toContain("La orden: npm install x");
    expect(card.textContent).toContain("nombres parecidos");
    expect(within(card).queryByRole("button", { name: "Siempre en este proyecto" })).toBeNull();
    const once = within(card).getByRole<HTMLButtonElement>("button", { name: "Permitir una vez" });
    await waitFor(() => expect(once.disabled).toBe(false));
    fireEvent.click(once);
    await waitFor(() => expect(calls("app_permit")).toEqual([{ call: "permiso-9", reply: "once" }]));
  });

  it("si solo quita, lo dice, y si ya están todos, también", async () => {
    const card = await show(
      install([{ name: "viejo", how: "remove" }]),
      "El modelo quiere quitar paquetes",
    );
    expect(card.textContent).not.toContain("nombres parecidos");
    emit({ type: "permission", permission: install([{ name: "a@1", how: "declared" }]) });
    const other = await screen.findByRole("alertdialog", {
      name: "El modelo quiere instalar paquetes",
    });
    expect(names(other, "Los que ya tienes, por si falta algo")).toEqual(["a@1"]);
  });

  it("mientras se prepara o se instala, el paso dice cómo va", async () => {
    await ask();
    const line = () => within(messages()).getByRole("list", { name: "Lo que ha hecho" });
    emit({ type: "step", step: run({ status: "running", total: null, elapsedMs: null }) });
    emit({ type: "working", working: { stage: "copying", done: 45, total: 100 } });
    await waitFor(() =>
      expect(line().textContent).toBe("Ejecutando npm test · Copiando los paquetes… 45 %"),
    );
    emit({ type: "working", working: { stage: "installing", done: 2 ** 20, total: 0 } });
    await waitFor(() => expect(line().textContent).toContain("Instalando… 1 MB"));
    emit({ type: "working", working: null });
    await waitFor(() => expect(line().textContent).toBe("Ejecutando npm test"));
    emit({ type: "working", working: { stage: "installing", done: 1, total: 0 } });
    emit({ type: "step", step: run({ total: 2 ** 40 + 4, query: "npm install" }) });
    await waitFor(() =>
      expect(line().textContent).toContain("Ha ejecutado npm install · bien · 420 ms"),
    );
    // Solo ha instalado: lo que propone sigue sin probar.
    emit({ type: "change", change: change() });
    finish();
    expect(await screen.findByText("Estos cambios están sin probar.")).toBeTruthy();
  });
});

describe("escribir sin preguntar", () => {
  it("dice que se guardará al acabar; lo que se queda sin guardar, por qué", async () => {
    abilities = { ...abilities, write: true };
    await ask();
    emit({ type: "change", change: change() });
    expect(await screen.findByText(/^Al acabar se guardan en tu carpeta/)).toBeTruthy();
    emit({ type: "change", change: change({ state: "applied" }) });
    await waitFor(() => expect(button("Deshacer el cambio en a.js")).toBeTruthy());
    expect(screen.queryByText(/^Al acabar se guardan/)).toBeNull();
    emit({ type: "change", change: change({ position: 2, path: "b.js" }) });
    finish();
    expect(await screen.findByText(/^Estos no se han guardado solos/)).toBeTruthy();
  });
});

describe("lo que no ha llegado a probar", () => {
  it("lo dice la pantalla, al acabar la respuesta y no antes", async () => {
    await ask();
    emit({ type: "step", step: run({ tool: "propose_change", source: "project", target: "a.js" }) });
    emit({ type: "change", change: change() });
    emit({
      type: "step",
      step: run({ position: 2, status: "failed", error: "noPackage", total: null }),
    });
    await waitFor(() =>
      expect(messages().textContent).toContain("— es de un paquete que no está instalado"),
    );
    expect(screen.queryByText("Estos cambios están sin probar.")).toBeNull();
    finish();
    expect(await screen.findByText("Estos cambios están sin probar.")).toBeTruthy();
  });
});

describe("todos a la vez", () => {
  const applied = (args: Record<string, unknown>) => ({
    change: {
      ...change({ position: args.position as number, path: `${args.position}.js`, state: "applied" }),
      problem: null,
      copyLeft: false,
    },
    written: true,
  });
  const two = () => {
    for (const position of [1, 2]) {
      emit({
        type: "change",
        change: change({ position, path: `${position}.js`, result: `huella-${position}` }),
      });
    }
  };

  it("se aplican los dos por orden, y se deshacen al revés", async () => {
    answers.change_apply = applied;
    answers.change_undo = (args) => ({ ...applied(args).change, state: "undone" });
    await ask();
    two();
    const all = await screen.findByRole<HTMLButtonElement>("button", { name: "Aplicar los 2" });
    expect(all.disabled).toBe(true);
    finish();
    await waitFor(() => expect(all.disabled).toBe(false));
    fireEvent.click(all);
    fireEvent.click(await screen.findByRole("button", { name: "Deshacer los 2" }, SLOW));
    await waitFor(() => expect(calls("change_undo")).toHaveLength(2), SLOW);
    const which = (command: string) =>
      calls(command).map((args) => (args as { position: number }).position);
    expect(which("change_apply")).toEqual([1, 2]);
    expect(which("change_undo")).toEqual([2, 1]);
  });

  it("si el primero no se puede, se para ahí y lo dice", async () => {
    answers.change_apply = () => {
      throw { code: "project.error.notOpen", params: {} };
    };
    await ask();
    two();
    finish();
    const all = await screen.findByRole<HTMLButtonElement>("button", { name: "Aplicar los 2" });
    await waitFor(() => expect(all.disabled).toBe(false));
    fireEvent.click(all);
    expect((await screen.findByRole("alert")).textContent).toContain("no está abierto");
    expect(calls("change_apply")).toHaveLength(1);
  });
});

describe("un proyecto nuevo", () => {
  it("se le pone nombre, y ForJalAI crea la carpeta y la abre", async () => {
    await app.open();
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: "Empezar uno nuevo…" }, SLOW));
    expect(button("Crear").disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("¿Cómo se va a llamar?"), {
      target: { value: "  mi web " },
    });
    fireEvent.click(button("Crear"));
    await screen.findByRole("tab", { name: "Archivos" }, SLOW);
    expect(calls("project_create")).toEqual([{ name: "mi web", newId: expect.any(String) }]);
  });

  it("dice dónde se va a crear, y se puede cambiar de sitio y volver", async () => {
    let place = { path: "C:\\Users\\Ana\\Documents\\ForJalAI", usual: true };
    answers.project_birthplace = ({ action }) => {
      if (action === "choose") place = { path: "D:\\Trabajo", usual: false };
      if (action === "reset") place = { ...place, path: "C:\\Doc\\ForJalAI", usual: true };
      return place;
    };
    await app.open();
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: "Empezar uno nuevo…" }, SLOW));
    const where = await screen.findByRole("group", { name: "Se creará aquí" });
    expect(where.textContent).toContain("C:\\Users\\Ana\\Documents\\ForJalAI\\mi-web");
    expect(screen.queryByRole("button", { name: "Volver a Documentos" })).toBeNull();
    fireEvent.change(screen.getByLabelText("¿Cómo se va a llamar?"), { target: { value: "tienda" } });
    fireEvent.click(button("Cambiar de sitio…"));
    await waitFor(() => expect(where.textContent).toContain("D:\\Trabajo\\tienda"));
    fireEvent.click(button("Volver a Documentos"));
    await waitFor(() => expect(where.textContent).toContain("C:\\Doc\\ForJalAI\\tienda"));
    const title = "¿Dónde quieres crear el proyecto?";
    const asked = calls("project_birthplace").map(({ action }) => action as string);
    expect(asked.filter((action) => action !== "see")).toEqual(["choose", "reset"]);
    expect(calls("project_birthplace")[0]).toEqual({ action: "see", dialogTitle: title });
  });

  it("vacío, las ideas son para crear algo", async () => {
    await open();
    fireEvent.click(await screen.findByRole("button", { name: "Una página web" }));
    expect(screen.getByRole<HTMLTextAreaElement>("textbox").value).toBe("Crea una página web para ");
    expect(screen.queryByRole("button", { name: "Dónde está algo" })).toBeNull();
    expect(screen.getByText(/La carpeta está vacía/)).toBeTruthy();
  });

  it("con archivos, las ideas son sobre lo que hay", async () => {
    answers.project_tree = () => [
      { name: "a.js", path: "a.js", folder: false, lock: null, shown: false },
    ];
    await open();
    await screen.findByText("a.js");
    expect(screen.getByRole("button", { name: "Dónde está algo" })).toBeTruthy();
    expect(screen.queryByText(/La carpeta está vacía/)).toBeNull();
  });

  it("si el nombre no vale, lo dice y se puede corregir", async () => {
    answers.project_create = () => {
      throw { code: "project.error.badName", params: {} };
    };
    await app.open();
    await go("Programar");
    fireEvent.click(await screen.findByRole("button", { name: "Empezar uno nuevo…" }, SLOW));
    const name = screen.getByLabelText<HTMLInputElement>("¿Cómo se va a llamar?");
    fireEvent.change(name, { target: { value: "con" } });
    fireEvent.click(button("Crear"));
    expect((await screen.findByRole("alert")).textContent).toContain("Ese nombre no vale");
    expect(name.value).toBe("con");
  });
});
