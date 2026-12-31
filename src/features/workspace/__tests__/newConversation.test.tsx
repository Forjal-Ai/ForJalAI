/**
 * T6 · fase 5 — Escribir nada más entrar en el chat: la conversación nace al
 * enviar, con el título de su primera pregunta, y lo que está a medias no se
 * pierde.
 *
 * Se monta la `App` real con la ruta protegida (la que usa el usuario); solo se
 * simula el puente con Rust: `FakeProtectedIpc` hace de base de conversaciones
 * y sobrevive a `restart()`, que es cerrar la app y volver a abrirla.
 */
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

import App from "../../../App";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../../lib/preferences";
import {
  resetProtectedModeForTests,
  resetProtectedRuntimeForTests,
} from "../../../lib/protectedWorkspaceStore";
import type { MessageRecordDto } from "../../../lib/storage";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import enginesListGolden from "../../../lib/__tests__/fixtures/engines_list.golden.json";
import profilesListGolden from "../../../lib/__tests__/fixtures/profiles_list.golden.json";
import systemFactsGolden from "../../../lib/__tests__/fixtures/system_facts_get.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import {
  FakeProtectedIpc,
  type FakeProtectedBackendOptions,
} from "../../../lib/__tests__/protectedWorkspaceTestKit";
import { FakeBackend, SLOW, setPreferences } from "../../downloads/__tests__/fakeBackend";
import { managedStatusFor, strataServiceFor } from "../../engine-studio/__tests__/engineHomeKit";
import { CHAT_SUGGESTIONS } from "../ChatWelcome";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const MODEL = "modelo-de-prueba";
let backend: FakeBackend;
/** La base de conversaciones. */
let ipc: FakeProtectedIpc;
/** Lo que espera cada comando antes de llegar a la base. */
let before: (command: string) => Promise<void> | void;
/** Lo que espera la respuesta de cada comando, ya hecho en la base. */
let after: (command: string) => Promise<void> | void;
let ready: boolean;

function useBase(options: FakeProtectedBackendOptions = {}): void {
  ipc = new FakeProtectedIpc(options);
  channels.create = (onMessage) => ipc.createChannel(onMessage);
}

beforeEach(() => {
  localStorage.clear();
  setPreferences("es", "simple");
  resetProtectedModeForTests();
  resetProtectedRuntimeForTests();
  backend = new FakeBackend();
  backend.supervisor = supervisorStatus({
    state: "ready",
    active: true,
    generation: 3,
    profileId: profilesListGolden.basalt[0]!.profile.id,
  });
  ready = true;
  before = after = () => undefined;
  useBase();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command.startsWith("protected_")) {
      await before(command);
      const result = await ipc.invoke(command, args ?? {});
      await after(command);
      return result;
    }
    switch (command) {
      case "engines_list":
        return enginesListGolden;
      case "system_facts_get":
        return systemFactsGolden[0];
      case "profiles_list":
        return profilesListGolden.basalt;
      case "strata_profiles_list":
        return profilesListGolden.strata;
      case "paths_check":
        return [];
      case "managed_service_status":
        return {
          ...managedStatusFor(backend.supervisor, "basalt"),
          port: 8081,
          url: "http://127.0.0.1:8081",
          httpStatus: 200,
          identity: "verified",
          serviceVerified: true,
          models: [
            {
              id: MODEL,
              created: null,
              ownedBy: null,
              status: ready ? "loaded" : "loading",
              asleep: ready ? false : null,
              contextTokens: 4096,
              inputModalities: ["text"],
              outputModalities: ["text"],
            },
          ],
        };
      case "strata_service_status":
        return strataServiceFor(backend.supervisor, "basalt");
      case "engine_check":
        return {
          engine: "basalt",
          url: `http://127.0.0.1:${String(args?.port)}`,
          reachable: false,
          httpStatus: null,
          identity: "notChecked",
          models: [],
          checkedAtMs: 1_700_000_000_000,
          errorCode: null,
          error: null,
        };
      default:
        return backend.handle(command, args);
    }
  });
});
afterEach(() => {
  cleanup();
  backend.dropReplies();
  resetProtectedModeForTests();
  resetProtectedRuntimeForTests();
});

/* ─────────────── Lo que hace quien usa la app ─────────────── */

async function open(): Promise<void> {
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <ManagedEngineStatusProvider>
                <App />
              </ManagedEngineStatusProvider>
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  await go("Chat");
  await screen.findByRole("textbox", { name: "Mensaje" }, SLOW);
}
/** Cerrar la app y volver a abrirla, sobre la misma base. */
async function restart(): Promise<void> {
  cleanup();
  resetProtectedModeForTests();
  resetProtectedRuntimeForTests();
  await open();
}
async function go(page: string): Promise<void> {
  const menu = (await screen.findAllByRole("navigation", undefined, SLOW))[0]!;
  fireEvent.click(within(menu).getByRole("button", { name: page }));
}
const box = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensaje" });
const type = (value: string) => fireEvent.change(box(), { target: { value } });
const sendButton = () => screen.getByRole<HTMLButtonElement>("button", { name: "Enviar" });
const canSend = () => waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
async function send(text: string): Promise<void> {
  type(text);
  await canSend();
  fireEvent.click(sendButton());
}
/** Espera a que la respuesta en curso termine y quede guardada. */
async function answered(count = 1): Promise<void> {
  await waitFor(() => expect(ipc.callCount("protected_turn_confirm")).toBe(count), SLOW);
  await screen.findByRole("button", { name: "Enviar" }, SLOW);
}
function attach(...files: File[]): void {
  fireEvent.change(document.querySelector('input[type="file"]') as HTMLInputElement, {
    target: { files },
  });
}
const attached = () =>
  within(screen.getByRole("list", { name: "Adjuntos" }))
    .getAllByRole("listitem")
    .map((item) => item.querySelector(".law-attach__name")?.textContent);
const aside = () => screen.getByRole("complementary", { name: "Conversaciones" });
/** Títulos de la lista, de arriba abajo. */
const listed = () =>
  Array.from(aside().querySelectorAll(".law-workspace__convo-title")).map((item) => item.textContent);
const newButton = () => within(aside()).getByRole("button", { name: "Nueva conversación" });
const openConversation = async (title: string) =>
  fireEvent.click(await within(aside()).findByRole("button", { name: `Abrir ${title}` }, SLOW));
/** Abre el menú «⋯» de una conversación y pulsa una de sus acciones. */
async function manage(title: string, action: "Renombrar" | "Eliminar"): Promise<void> {
  fireEvent.click(await within(aside()).findByRole("button", { name: `Más acciones para ${title}` }, SLOW));
  fireEvent.click(within(aside()).getByRole("button", { name: `${action} ${title}` }));
}
const header = () => document.querySelector(".law-chat__title")?.textContent;
const questions = () =>
  Array.from(document.querySelectorAll(".law-workspace__message--user")).map((item) => item.textContent);
const alerts = () => screen.queryAllByRole("alert").map((item) => item.textContent);
/** Títulos guardados en la base. */
const stored = () => [...ipc.conversations.values()].map((item) => item.record.title);
const turns = () => ipc.calls.filter((call) => call.command === "protected_turn_begin");
const wait = (ms: number) => act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));
/** Una puerta que se abre cuando la prueba quiere. */
function gate(): { wait: Promise<void>; open: () => Promise<void> } {
  let release: () => void = () => undefined;
  const wait = new Promise<void>((resolve) => (release = resolve));
  return { wait, open: () => act(async () => release()) };
}

function seed(id: string, title: string, asked: string[] = []): void {
  const messages = asked.flatMap((content, index): MessageRecordDto[] => {
    const common = {
      conversationId: id,
      seq: 0,
      reasoningContent: null,
      requestId: null,
      profileId: null,
      modelId: null,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
      createdAtMs: 1_700_000_000_000 + index,
    };
    return [
      { ...common, id: `${id}-u${index}`, role: "user", content, status: null },
      { ...common, id: `${id}-a${index}`, role: "assistant", content: "vale", status: "completed" },
    ];
  });
  ipc.seedConversation(
    {
      id,
      title,
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1_700_000_000_000,
      updatedAtMs: 1_700_000_000_000 + ipc.conversations.size,
    },
    messages,
  );
}

/* ─────────────── Escribir nada más entrar ─────────────── */

describe("escribir sin crear antes la conversación", () => {
  it("al entrar se escribe, se adjunta y se usan las sugerencias; entrar y salir no crea nada", async () => {
    seed("vieja", "Receta de pan", ["¿cómo hago pan?"]);
    await open();
    // Una conversación en blanco, no la última; y el cuadro ya tiene el foco.
    expect(header()).toBe("Nueva conversación");
    expect(document.activeElement).toBe(box());
    await waitFor(() => expect(listed()).toEqual(["Receta de pan"]), SLOW);
    expect(header()).toBe("Nueva conversación");
    expect(newButton().getAttribute("aria-current")).toBe("page");

    const suggestion = CHAT_SUGGESTIONS[0]!;
    fireEvent.click(screen.getByRole("button", { name: suggestion.label }));
    expect(box().value).toBe(suggestion.text);
    attach(new File(["hola"], "notas.txt"));
    await waitFor(() => expect(attached()).toEqual(["notas.txt"]), SLOW);
    fireEvent.click(newButton());
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    await go("Motores");
    await go("Chat");
    await wait(50);
    expect(ipc.callCount("protected_conversation_create")).toBe(0);
    expect(stored()).toEqual(["Receta de pan"]);
  });

  it("al enviar, primero se crea y luego se envía a esa", async () => {
    await open();
    await send("¿Cuántos planetas hay?");
    await answered();
    const order = ipc.calls
      .map((call) => call.command)
      .filter((command) => /create|turn_begin/.test(command));
    expect(order).toEqual(["protected_conversation_create", "protected_turn_begin"]);
    // Nace ya con su título: no hace falta cambiárselo después.
    const { input } = ipc.lastCall("protected_conversation_create").args as { input: { title: string } };
    expect(input.title).toBe("¿Cuántos planetas hay?");
    expect(ipc.callCount("protected_conversation_rename")).toBe(0);
    const [id] = [...ipc.conversations.keys()];
    const begun = turns()[0]!.args.input as { conversationId: string };
    expect(begun.conversationId).toBe(id);
    // El Chat no usa herramientas ni manda nada más que esto.
    expect(Object.keys(begun).sort()).toEqual([
      "assistantMessage",
      "conversationId",
      "messages",
      "model",
      "profileId",
      "stream",
      "userMessage",
    ]);
    expect(header()).toBe("¿Cuántos planetas hay?");
    expect(questions()).toEqual([expect.stringContaining("¿Cuántos planetas hay?")]);
    expect(box().value).toBe("");
  });

  it("con el modelo cargando se escribe, se adjunta y se envía: sale solo, una vez, al estar listo", async () => {
    ready = false;
    await open();
    await screen.findByText(/Cargando modelo/, undefined, SLOW);
    expect(box().disabled).toBe(false);
    type("lo voy escribiendo");
    attach(new File(["hola"], "notas.txt"));
    await waitFor(() => expect(attached()).toEqual(["notas.txt"]), SLOW);
    fireEvent.keyDown(box(), { key: "Enter" });
    fireEvent.keyDown(box(), { key: "Enter" });
    await wait(30);
    // Hasta que el modelo esté listo no se crea nada ni sale nada.
    expect(ipc.callCount("protected_conversation_create")).toBe(0);
    expect(box().value).toBe("lo voy escribiendo");

    ready = true;
    await answered();
    expect(stored()).toEqual(["lo voy escribiendo"]);
    expect(turns()).toHaveLength(1);
    expect(box().value).toBe("");
  });

  it("si la app no puede guardar conversaciones, no deja escribir algo que se perdería", async () => {
    useBase({
      statusOverrides: {
        storageAvailable: false,
        storageError: { code: "storageOpenFailed", message: "no se pudo abrir" },
      },
    });
    await open();
    await waitFor(() => expect(box().disabled).toBe(true), SLOW);
    expect(
      screen.getByRole<HTMLButtonElement>("button", { name: "Adjuntar archivos" }).disabled,
    ).toBe(true);
    // Soltar un archivo encima ni lo adjunta ni lo abre en la ventana.
    const main = document.querySelector(".law-chat__main") as HTMLElement;
    const files = [new File(["hola"], "notas.txt")];
    const dataTransfer = { types: ["Files"], files, dropEffect: "copy" };
    expect(fireEvent.dragOver(main, { dataTransfer })).toBe(false);
    expect(dataTransfer.dropEffect).toBe("none");
    expect(fireEvent.drop(main, { dataTransfer })).toBe(false);
    await wait(30);
    expect(screen.queryByRole("list", { name: "Adjuntos" })).toBeNull();
  });
});

/* ─────────────── Título ─────────────── */

describe("título de la conversación", () => {
  it("es el de la primera pregunta y sigue ahí al volver a abrir la app", async () => {
    await open();
    await send("  ¿Cómo   se hace\nel pan?  ");
    await answered();
    expect(listed()).toEqual(["¿Cómo se hace el pan?"]);
    await send("¿Y sin horno?");
    await answered(2);
    expect(listed()).toEqual(["¿Cómo se hace el pan?"]);

    await restart();
    await waitFor(() => expect(listed()).toEqual(["¿Cómo se hace el pan?"]), SLOW);
    expect(stored()).toEqual(["¿Cómo se hace el pan?"]);
  });

  it("si solo se envían archivos, el nombre del primero", async () => {
    await open();
    attach(new File(["fn main() {}"], "main.rs"), new File(["a"], "notas.txt"));
    await waitFor(() => expect(attached()).toEqual(["main.rs", "notas.txt"]), SLOW);
    await canSend();
    fireEvent.click(sendButton());
    await answered();
    await restart();
    await waitFor(() => expect(listed()).toEqual(["main.rs"]), SLOW);
  });

  it("no pisa el que puso el usuario, ni en pantalla ni en la base", async () => {
    seed("mia", "Nueva conversación");
    await open();
    await manage("Nueva conversación", "Renombrar");
    fireEvent.change(within(aside()).getByRole("textbox", { name: /^Nuevo título de / }), {
      target: { value: "Cosas de casa" },
    });
    fireEvent.click(within(aside()).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(listed()).toEqual(["Cosas de casa"]), SLOW);
    await openConversation("Cosas de casa");
    await send("¿Cada cuánto se limpia un filtro?");
    await answered();
    expect(header()).toBe("Cosas de casa");
    expect(listed()).toEqual(["Cosas de casa"]);
    expect(stored()).toEqual(["Cosas de casa"]);
  });

  it("una vacía que se quedó sin título lo toma de su primera pregunta, y se guarda", async () => {
    // Creada en inglés por una versión anterior: también es el nombre de la app.
    seed("vacia", "New conversation");
    await open();
    await openConversation("New conversation");
    await send("¿Qué es un átomo?");
    await answered();
    await waitFor(() => expect(stored()).toEqual(["¿Qué es un átomo?"]), SLOW);
    await restart();
    await waitFor(() => expect(listed()).toEqual(["¿Qué es un átomo?"]), SLOW);
  });

  it("una antigua que ya tiene preguntas no cambia de título al seguirla", async () => {
    seed("antigua", "Nueva conversación", ["¿cómo hago pan?"]);
    await open();
    await openConversation("Nueva conversación");
    await screen.findByText("¿cómo hago pan?", undefined, SLOW);
    await send("¿y sin horno?");
    await answered();
    await wait(30);
    expect(ipc.callCount("protected_conversation_rename")).toBe(0);
    expect(stored()).toEqual(["Nueva conversación"]);
    expect(listed()).toEqual(["Nueva conversación"]);
  });

  it("si el título no se puede guardar, el mensaje se envía igual", async () => {
    useBase({ renameReject: { code: "storageFailed", message: "disco lleno" } });
    seed("vacia", "Nueva conversación");
    await open();
    await openConversation("Nueva conversación");
    await send("¿Qué es un átomo?");
    await answered();
    expect(turns()).toHaveLength(1);
    expect(header()).toBe("¿Qué es un átomo?");
    expect(stored()).toEqual(["Nueva conversación"]);
  });
});

/* ─────────────── Lo que está a medias ─────────────── */

describe("lo que se deja a medio escribir", () => {
  it("texto y adjuntos siguen ahí al cambiar de sección, en cada conversación", async () => {
    seed("vieja", "Receta de pan", ["¿cómo hago pan?"]);
    await open();
    type("para la nueva");
    attach(new File(["uno"], "uno.txt"));
    await waitFor(() => expect(attached()).toEqual(["uno.txt"]), SLOW);
    await openConversation("Receta de pan");
    expect(box().value).toBe("");
    type("para la de siempre");
    attach(new File(["dos"], "dos.txt"));
    await waitFor(() => expect(attached()).toEqual(["dos.txt"]), SLOW);

    await go("Motores");
    await go("Chat");
    // Se vuelve a la que estaba abierta.
    expect(header()).toBe("Receta de pan");
    expect(box().value).toBe("para la de siempre");
    expect(attached()).toEqual(["dos.txt"]);
    fireEvent.click(newButton());
    expect(box().value).toBe("para la nueva");
    expect(attached()).toEqual(["uno.txt"]);
  });

  it("un archivo que se estaba leyendo al salir está al volver", async () => {
    await open();
    const reading = gate();
    const file = new File(["hola"], "lento.txt");
    file.arrayBuffer = async () => {
      await reading.wait;
      return new TextEncoder().encode("hola").buffer as ArrayBuffer;
    };
    attach(file);
    type("con el archivo");
    // Mientras se lee, el envío lo espera: no se va sin él.
    await wait(30);
    expect(sendButton().disabled).toBe(true);
    await go("Motores");
    await reading.open();
    await go("Chat");
    await waitFor(() => expect(attached()).toEqual(["lento.txt"]), SLOW);
    expect(box().value).toBe("con el archivo");
    await canSend();
  });

  it("lo que se escribe mientras se acepta un envío no se borra", async () => {
    const begin = gate();
    before = (command) => (command === "protected_turn_begin" ? begin.wait : undefined);
    await open();
    await send("la primera");
    await waitFor(() => expect(box().value).toBe(""), SLOW);
    type("la siguiente");
    await begin.open();
    await answered();
    expect(box().value).toBe("la siguiente");
  });

  it("al eliminar una conversación se va también lo que tenía a medias", async () => {
    seed("vieja", "Receta de pan", ["¿cómo hago pan?"]);
    await open();
    await openConversation("Receta de pan");
    type("a medias");
    await manage("Receta de pan", "Eliminar");
    fireEvent.click(within(aside()).getByRole("button", { name: "Sí, eliminar" }));
    await waitFor(() => expect(listed()).toEqual([]), SLOW);
    expect(stored()).toEqual([]);
    expect(box().value).toBe("");
  });
});

/* ─────────────── Cuando algo falla o se cruza ─────────────── */

describe("sin duplicados ni pérdidas", () => {
  it("si falla la creación, texto y adjuntos siguen, se explica y se puede repetir", async () => {
    const options: FakeProtectedBackendOptions = {
      createReject: { code: "storageFailed", message: "disco lleno" },
    };
    useBase(options);
    await open();
    attach(new File(["hola"], "notas.txt"));
    await waitFor(() => expect(attached()).toEqual(["notas.txt"]), SLOW);
    await send("¿Qué dice?");
    await waitFor(() => expect(alerts().join()).toMatch(/No se pudo crear la conversación: .*disco lleno/), SLOW);
    expect(box().value).toBe("¿Qué dice?");
    expect(attached()).toEqual(["notas.txt"]);
    expect(turns()).toHaveLength(0);
    // Sigue explicado, y con todo, al ir a otra sección y volver.
    await go("Motores");
    await go("Chat");
    expect(alerts().join()).toMatch(/disco lleno/);
    expect(box().value).toBe("¿Qué dice?");

    options.createReject = null;
    await canSend();
    fireEvent.click(sendButton());
    await answered();
    expect(alerts()).toEqual([]);
    expect(stored()).toEqual(["¿Qué dice?"]);
    const { userMessage } = turns()[0]!.args.input as { userMessage: { content: string } };
    expect(userMessage.content).toContain("notas.txt");
    expect(userMessage.content).toContain("hola");
  });

  it("si la app está ocupada no se da por creada: se dice y no se pierde nada", async () => {
    seed("vieja", "Receta de pan");
    const rename = gate();
    before = (command) => (command === "protected_conversation_rename" ? rename.wait : undefined);
    await open();
    await manage("Receta de pan", "Renombrar");
    fireEvent.change(within(aside()).getByRole("textbox", { name: /^Nuevo título de / }), {
      target: { value: "Pan" },
    });
    fireEvent.click(within(aside()).getByRole("button", { name: "Guardar" }));
    // Repetirlo ahora no haría nada: el botón espera.
    expect(within(aside()).getByRole<HTMLButtonElement>("button", { name: "Guardar" }).disabled).toBe(true);
    await send("mientras se renombra");
    await waitFor(() => expect(alerts().join()).toContain("está terminando otra operación"), SLOW);
    expect(box().value).toBe("mientras se renombra");
    expect(ipc.callCount("protected_conversation_create")).toBe(0);
    await rename.open();
    await waitFor(() => expect(listed()).toEqual(["Pan"]), SLOW);
    fireEvent.click(sendButton());
    await answered();
    expect(stored()).toEqual(["Pan", "mientras se renombra"]);
  });

  it("si falla el envío, la pregunta y sus archivos quedan en la conversación con «Reintentar»", async () => {
    const reject = { now: true };
    const invoke = ipc.invoke.bind(ipc);
    ipc.invoke = async (command, args) => {
      if (command === "protected_turn_begin" && reject.now) {
        throw { code: "engineUnreachable", message: "el motor no responde" };
      }
      return invoke(command, args);
    };
    await open();
    attach(new File(["hola"], "notas.txt"));
    await waitFor(() => expect(attached()).toEqual(["notas.txt"]), SLOW);
    await send("¿Qué dice?");
    const retry = await screen.findByRole("button", { name: "Reintentar" }, SLOW);
    expect(questions()).toEqual([expect.stringContaining("¿Qué dice?")]);
    expect(questions()[0]).toContain("notas.txt");
    // El motivo, una sola vez: en la respuesta que no llegó.
    expect(alerts()).toEqual(["el motor no responde"]);

    reject.now = false;
    fireEvent.click(retry);
    await answered();
    const { userMessage } = turns()[0]!.args.input as { userMessage: { content: string } };
    expect(userMessage.content).toContain("¿Qué dice?");
    expect(userMessage.content).toContain("notas.txt");
    expect(stored()).toEqual(["¿Qué dice?"]);
  });

  it.each([
    ["Intro dos veces", () => [0, 1].forEach(() => fireEvent.keyDown(box(), { key: "Enter" }))],
    ["doble clic", () => [1, 2].forEach((detail) => fireEvent.click(sendButton(), { detail }))],
  ])("%s: una sola conversación y un solo envío", async (_, twice) => {
    const create = gate();
    before = (command) => (command === "protected_conversation_create" ? create.wait : undefined);
    await open();
    type("una vez");
    await canSend();
    twice();
    // Mientras se crea: se ve lo escrito, no se puede tocar y se dice qué pasa.
    await screen.findByText("Creando la conversación…", undefined, SLOW);
    expect(box().value).toBe("una vez");
    expect(box().readOnly).toBe(true);
    expect(sendButton().disabled).toBe(true);
    twice();
    // Tampoco al salir y volver a mitad.
    await go("Motores");
    await go("Chat");
    fireEvent.keyDown(box(), { key: "Enter" });
    await create.open();
    await answered();
    await wait(50);
    expect(stored()).toEqual(["una vez"]);
    expect(turns()).toHaveLength(1);
    expect(questions()).toHaveLength(1);
    expect(alerts()).toEqual([]);
  });

  it("el segundo clic de un doble clic en «Enviar» no detiene la respuesta", async () => {
    useBase({ manualWorker: true });
    await open();
    type("cuéntame");
    await canSend();
    sendButton().focus();
    fireEvent.click(sendButton());
    const stop = await screen.findByRole("button", { name: "Detener" }, SLOW);
    // El foco ha vuelto al cuadro: otro Intro no pulsa «Detener».
    expect(document.activeElement).toBe(box());
    fireEvent.click(stop, { detail: 2 });
    await wait(30);
    expect(ipc.callCount("protected_turn_cancel")).toBe(0);
    fireEvent.click(stop, { detail: 1 });
    await waitFor(() => expect(ipc.callCount("protected_turn_cancel")).toBe(1), SLOW);
  });

  it("si se cambia de conversación mientras se crea, el mensaje va a la nueva y no a la otra", async () => {
    seed("vieja", "Receta de pan", ["¿cómo hago pan?"]);
    const create = gate();
    before = (command) => (command === "protected_conversation_create" ? create.wait : undefined);
    await open();
    await waitFor(() => expect(listed()).toEqual(["Receta de pan"]), SLOW);
    await send("para la nueva");
    await openConversation("Receta de pan");
    await create.open();
    await answered();
    const created = [...ipc.conversations.values()].find((item) => item.record.id !== "vieja")!;
    expect(created.record.title).toBe("para la nueva");
    expect(created.messages.map((message) => message.content)[0]).toBe("para la nueva");
    expect(ipc.conversations.get("vieja")!.messages).toHaveLength(2);
    // Quien se cambió se queda donde está, con su cuadro vacío.
    expect(header()).toBe("Receta de pan");
    expect(box().value).toBe("");
    expect(questions()).toEqual([expect.stringContaining("¿cómo hago pan?")]);
    await openConversation("para la nueva");
    expect(questions()).toEqual([expect.stringContaining("para la nueva")]);
  });

  it("crear mientras aún se lee la lista: ni aviso falso ni conversación duplicada", async () => {
    seed("vieja", "Receta de pan");
    const list = gate();
    before = (command) => (command === "protected_conversations_list" ? list.wait : undefined);
    // La respuesta de la creación llega cuando la lista ya trae esa fila.
    after = (command) =>
      command === "protected_conversation_create"
        ? new Promise((resolve) => setTimeout(resolve, 120))
        : undefined;
    await open();
    await send("nada más abrir");
    await waitFor(() => expect(ipc.conversations.size).toBe(2), SLOW);
    await list.open();
    await answered();
    expect(alerts()).toEqual([]);
    expect(stored()).toEqual(["Receta de pan", "nada más abrir"]);
    expect(header()).toBe("nada más abrir");
    expect(listed().sort()).toEqual(["Receta de pan", "nada más abrir"]);
  });
});

/* ─────────────── Cifras de cada respuesta ─────────────── */

describe("cifras en «Detalles» (Avanzado)", () => {
  it("bajo cada respuesta, lo mismo que en Sencillo; las anteriores, en su lista", async () => {
    setPreferences("es", "advanced");
    await open();
    for (const [index, question] of ["la primera", "la segunda", "la tercera"].entries()) {
      await send(question);
      await answered(index + 1);
    }
    for (const answer of document.querySelectorAll(".law-workspace__message--assistant")) {
      expect(answer.textContent).not.toMatch(/tok\/s|tokens/);
      expect(within(answer as HTMLElement).getByRole("button", { name: "Copiar mensaje" })).toBeTruthy();
    }
    const details = within(screen.getByRole("region", { name: "Detalles técnicos" }));
    expect(details.getByRole("region", { name: "Última respuesta" }).textContent).toContain("850,0 tok/s");
    // De la más reciente a la más antigua, sin la última (está arriba).
    const past = details.getByText("Respuestas anteriores (2)").closest("details")!;
    expect(past.open).toBe(false);
    const rows = Array.from(past.querySelectorAll<HTMLElement>("li"));
    expect(rows.map((row) => row.querySelector(".law-details__past-question")?.textContent)).toEqual([
      "la segunda",
      "la primera",
    ]);
    expect(rows[0]!.textContent).toMatch(/\d{1,2}:\d{2} · 850,0 tok\/s · 34 tokens · 45 ms/);
    // Al desplegarla, lo que antes estaba en «Más».
    expect(rows[0]!.textContent).toMatch(/Escritura40 ms/);
    expect(rows[0]!.textContent).toMatch(/Peticiónreq-2/);
    expect(rows[0]!.textContent).toMatch(/Motivo de cierrestop/);
  });
});
