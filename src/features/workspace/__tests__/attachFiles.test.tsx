/**
 * T13 — Adjuntar documentos en el Chat: PDF, Word, Excel, ZIP… Con la `App` real y Rust
 * imitado (`FakeFiles`): leerlos de verdad se prueba en Rust (`documents`).
 */
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

import type { AssistantMessageDto } from "../../../lib/inferenceController";
import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { MessageItem } from "../MessageItem";
import {
  ChatApp,
  QWEN,
  SLOW,
  box,
  go,
  messages,
  openConversation,
  send,
  sendButton,
  type,
  wait,
} from "./chatAppKit";
import { attachment, documentFacts, sheetFacts } from "./fakeFiles";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
});
afterEach(() => app.close());

const file = (name: string, text = "contenido") => new File([text], name);
function attach(...files: File[]): void {
  fireEvent.change(document.querySelector('input[type="file"]') as HTMLInputElement, {
    target: { files },
  });
}
/** Las fichas del cuadro de escribir, como se leen. */
const chips = (): (string | undefined)[] => {
  const list = screen.queryByRole("list", { name: "Adjuntos" });
  return list === null
    ? []
    : Array.from(list.children).map((item) =>
        Array.from(item.querySelectorAll(".law-attach__name, .law-attach__size"))
          .map((part) => part.textContent)
          .join(" · "),
      );
};
const alerts = () => screen.queryAllByRole("alert").map((item) => item.textContent);
const answered = async (times: number) => {
  await waitFor(() => expect(app.ipc.callCount("protected_turn_confirm")).toBe(times), SLOW);
  await screen.findByRole("button", { name: "Enviar" }, SLOW);
};
const sentIds = () => app.sent().map(({ attachments }) => attachments);
/** Los botones de las fichas de una pregunta enviada. */
const inQuestion = (at = 0) =>
  within(screen.getAllByRole("list", { name: "Archivos adjuntos" })[at]!)
    .getAllByRole("button")
    .map((button) => button.textContent);

describe("adjuntar un documento", () => {
  it("se lee, se ve qué tiene, y viaja con la pregunta sin meterse en ella", async () => {
    await app.open();
    attach(file("contrato.pdf", "%PDF"), file("Ventas de año.xlsx"));
    await waitFor(
      () => expect(chips()).toEqual(["contrato.pdf · 3 páginas", "Ventas de año.xlsx · 1200 filas"]),
      SLOW,
    );
    expect(app.files.read).toEqual([
      { name: "contrato.pdf", text: "%PDF" },
      { name: "Ventas de año.xlsx", text: "contenido" },
    ]);
    await send("¿Cuánto es la fianza?");
    await answered(1);
    // Solo los identificadores: qué es cada uno lo dice Rust.
    expect(sentIds()).toEqual([["archivo-1", "archivo-2"]]);
    expect(app.sent()[0]!.messages).toMatchObject([
      { role: "user", content: "¿Cuánto es la fianza?" },
    ]);
    expect(chips()).toEqual([]);
    expect(inQuestion()).toEqual(["contrato.pdf3 páginas", "Ventas de año.xlsx1200 filas"]);

    // Al volver a abrir la app siguen ahí, y la pregunta siguiente no los repite.
    await app.restart();
    await openConversation("¿Cuánto es la fianza?");
    await waitFor(
      () => expect(inQuestion()).toEqual(["contrato.pdf3 páginas", "Ventas de año.xlsx1200 filas"]),
      SLOW,
    );
    await app.ask("¿Y el plazo?");
    expect(app.sent()[1]).not.toHaveProperty("attachments");
    expect(app.sent()[1]!.messages).toHaveLength(3);
  });

  it("solo el archivo, sin escribir nada, también se envía; y da nombre a la conversación", async () => {
    await app.open();
    attach(file("Acta de marzo.docx"));
    await waitFor(() => expect(chips()).toHaveLength(1), SLOW);
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
    fireEvent.click(sendButton());
    await answered(1);
    expect(app.sent()[0]!.userMessage).toMatchObject({ content: "" });
    expect(sentIds()).toEqual([["archivo-1"]]);
    await waitFor(
      () => expect([...app.ipc.conversations.values()][0]!.record.title).toBe("Acta de marzo.docx"),
      SLOW,
    );
  });

  it("el código y los textos cortos van en el mensaje, como siempre; uno que no cabe lo lee Rust", async () => {
    await app.open();
    attach(file("main.rs", "fn main() {}"), file("registro.log", "x".repeat(30_000)));
    await waitFor(() => expect(chips()).toEqual(["registro.log · 3 páginas", "main.rs · 12 B"]), SLOW);
    expect(app.files.read.map(({ name }) => name)).toEqual(["registro.log"]);
    await send("Mira esto");
    await answered(1);
    expect(app.sent()[0]!.userMessage).toMatchObject({
      content: "Mira esto\n\nArchivo adjunto: main.rs\n```rust\nfn main() {}\n```",
    });
    expect(sentIds()).toEqual([["archivo-1"]]);
  });

  it("por el principio se sabe qué es: un documento sin su final también se lee", async () => {
    await app.open();
    attach(new File([new Uint8Array([0x25, 0x50, 0x44, 0x46, 0, 1, 2])], "sin-final"));
    await waitFor(() => expect(chips()).toEqual(["sin-final · 3 páginas"]), SLOW);
  });

  it("si no se puede leer se dice por qué, y no se queda a medias", async () => {
    app.files.problems = { "nomina.pdf": "password" };
    await app.open();
    attach(file("nomina.pdf"), file("contrato.pdf"));
    await waitFor(() => expect(chips()).toEqual(["contrato.pdf · 3 páginas"]), SLOW);
    const said = alerts().join(" ");
    expect(said).toContain("nomina.pdf");
    expect(said).toContain("contraseña");
    // Al adjuntar otro, los avisos de antes se van.
    attach(file("otro.pdf"));
    await waitFor(() => expect(chips()).toHaveLength(2), SLOW);
    expect(alerts()).toEqual([]);
  });

  it("caben veinte, y uno enorme no se llega a abrir", async () => {
    await app.open();
    const huge = file("enorme.pdf");
    Object.defineProperty(huge, "size", { value: 101 * 1024 * 1024 });
    attach(huge, ...Array.from({ length: 21 }, (_, at) => file(`n${at}.pdf`)));
    await waitFor(() => expect(chips()).toHaveLength(20), SLOW);
    expect(alerts().join(" ")).toContain("«enorme.pdf» pasa de 100 MB");
    expect(alerts().join(" ")).toContain("Caben 20 archivos en una pregunta.");
    expect(app.files.read).toHaveLength(20);
  });

  it("al empezar hay un botón para elegirlos; en cuanto hay mensajes, el clip", async () => {
    await app.open();
    const input = document.querySelector('input[type="file"]') as HTMLInputElement;
    const picked = vi.spyOn(input, "click").mockImplementation(() => undefined);
    fireEvent.click(screen.getByRole("button", { name: "Pregunta por un PDF, un Excel, una imagen…" }));
    fireEvent.click(screen.getByRole("button", { name: "Adjuntar archivos" }));
    expect(picked).toHaveBeenCalledTimes(2);
  });

  it("en inglés, todo en inglés", async () => {
    setPreferences("en", "simple");
    await app.open("en");
    expect(screen.getByRole("button", { name: "Attach files" })).toBeTruthy();
    attach(file("contract.pdf"));
    expect(await screen.findByText("3 pages", undefined, SLOW)).toBeTruthy();
  });
});

describe("mientras se lee", () => {
  it("dice por dónde va; lo que se envíe espera, y sale solo una vez", async () => {
    const open = app.files.hold("largo.pdf");
    app.files.progress["largo.pdf"] = { done: 11, total: 112 };
    await app.open();
    attach(file("largo.pdf"));
    await waitFor(() => expect(chips()).toEqual(["largo.pdf · Leyendo 12 de 112…"]), SLOW);
    await send("¿De qué trata?");
    expect(await screen.findByText("Se enviará en cuanto acabe de leer los archivos.", undefined, SLOW)).toBeTruthy();
    expect(app.sent()).toHaveLength(0);
    // Se puede pensar mejor.
    fireEvent.click(screen.getByRole("button", { name: "No enviarlo todavía" }));
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
    fireEvent.click(sendButton());
    open();
    await answered(1);
    await wait(30);
    expect(sentIds()).toEqual([["archivo-1"]]);
  });

  it("si al final no se puede leer, no se envía sin él", async () => {
    const open = app.files.hold("largo.pdf");
    await app.open();
    attach(file("largo.pdf"));
    await send("¿De qué trata?");
    app.files.problems["largo.pdf"] = "damaged";
    open();
    await waitFor(() => expect(alerts().join(" ")).toContain("largo.pdf"), SLOW);
    await wait(50);
    expect(app.sent()).toHaveLength(0);
    expect(box().value).toBe("¿De qué trata?");
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
  });

  it("quitarlo lo para, sin decir nada; y quitar uno leído lo borra", async () => {
    app.files.hold("largo.pdf");
    await app.open();
    attach(file("largo.pdf"), file("corto.pdf"));
    await waitFor(() => expect(chips()).toContain("corto.pdf · 3 páginas"), SLOW);
    fireEvent.click(screen.getByRole("button", { name: "Dejar de leer largo.pdf" }));
    await waitFor(() => expect(app.files.stopped).toEqual(["largo.pdf"]), SLOW);
    fireEvent.click(screen.getByRole("button", { name: "Quitar corto.pdf" }));
    await waitFor(() => expect(app.files.dropped).toEqual(["archivo-1"]), SLOW);
    expect(chips()).toEqual([]);
    await wait(30);
    expect(alerts()).toEqual([]);
  });

  it("si acaba de leerse justo al quitarlo, no vuelve, y lo leído se borra", async () => {
    app.files.hold("largo.pdf");
    app.files.tooLateToStop = true;
    await app.open();
    attach(file("largo.pdf"));
    fireEvent.click(await screen.findByRole("button", { name: "Dejar de leer largo.pdf" }, SLOW));
    await waitFor(() => expect(app.files.dropped).toEqual(["archivo-1"]), SLOW);
    expect(chips()).toEqual([]);
    expect(alerts()).toEqual([]);
  });

  it("si se quita el que se esperaba, el mensaje no sale solo sin él", async () => {
    app.files.hold("largo.pdf");
    await app.open();
    attach(file("largo.pdf"));
    await screen.findByRole("button", { name: "Dejar de leer largo.pdf" }, SLOW);
    await send("Resume");
    expect(await screen.findByText(/en cuanto acabe de leer/, undefined, SLOW)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Dejar de leer largo.pdf" }));
    await waitFor(() => expect(chips()).toEqual([]), SLOW);
    await wait(100);
    expect(app.sent()).toHaveLength(0);
    expect(box().value).toBe("Resume");
    // Pero se puede enviar así, si se quiere.
    expect(sendButton().disabled).toBe(false);
  });

  it("al cambiar de sección sigue leyéndose, y está al volver", async () => {
    const open = app.files.hold("largo.pdf");
    await app.open();
    attach(file("largo.pdf"));
    type("con el archivo");
    await go("Motores");
    open();
    await go("Chat");
    await waitFor(() => expect(chips()).toEqual(["largo.pdf · 3 páginas"]), SLOW);
    expect(box().value).toBe("con el archivo");
  });

  it("con todo leído no se pregunta nada más", async () => {
    const open = app.files.hold("largo.pdf");
    await app.open();
    attach(file("largo.pdf"));
    await waitFor(
      () => expect(invokeMock.mock.calls.some(([name]) => name === "attachment_progress")).toBe(true),
      SLOW,
    );
    open();
    await waitFor(() => expect(chips()).toEqual(["largo.pdf · 3 páginas"]), SLOW);
    const asked = () => invokeMock.mock.calls.filter(([name]) => name === "attachment_progress").length;
    const before = asked();
    await wait(900);
    expect(asked()).toBe(before);
  });
});

describe("al volver sobre una pregunta con archivos", () => {
  beforeEach(async () => {
    await app.open();
    attach(file("contrato.pdf"), file("ventas.xlsx"));
    await waitFor(() => expect(chips()).toHaveLength(2), SLOW);
    await send("Resume");
    await answered(1);
  });

  it("«Contestar otra vez» lleva los mismos", async () => {
    fireEvent.click(screen.getByRole("button", { name: "Contestar otra vez" }));
    await answered(2);
    expect(sentIds()).toEqual([
      ["archivo-1", "archivo-2"],
      ["archivo-1", "archivo-2"],
    ]);
  });

  it("al cambiarla se pueden quitar, y lo leído no se borra: es de la otra versión", async () => {
    fireEvent.click(screen.getByRole("button", { name: "Editar y reenviar" }));
    await waitFor(() => expect(chips()).toEqual(["contrato.pdf · 3 páginas", "ventas.xlsx · 1200 filas"]), SLOW);
    fireEvent.click(screen.getByRole("button", { name: "Quitar contrato.pdf" }));
    await send("Resume las ventas");
    await answered(2);
    expect(sentIds()[1]).toEqual(["archivo-2"]);
    expect(inQuestion()).toEqual(["ventas.xlsx1200 filas"]);
    // En la otra versión siguen los dos.
    fireEvent.click(screen.getByRole("button", { name: "Versión anterior" }));
    await waitFor(() => expect(inQuestion()).toHaveLength(2), SLOW);
  });
});

it("si un archivo ya no está, la pregunta vuelve al cuadro con el motivo", async () => {
  await app.open();
  attach(file("contrato.pdf"));
  await waitFor(() => expect(chips()).toHaveLength(1), SLOW);
  app.intercept = (command) => {
    if (command !== "protected_turn_begin") return undefined;
    throw { code: "attachmentGone", message: "ya no está" };
  };
  await send("Resume");
  await waitFor(
    () => expect(alerts().join(" ")).toContain("Uno de los archivos adjuntos ya no está."),
    SLOW,
  );
  expect(box().value).toBe("Resume");
  expect(chips()).toEqual(["contrato.pdf · 3 páginas"]);
  expect(messages().querySelector(".law-workspace__message")).toBeNull();
});

describe("lo que no le cabe al modelo", () => {
  it("lo que se adjuntó sin modelo y no cabe en el que se carga pasa a leerlo Rust", async () => {
    let loading = true;
    app.contextTokens = 4_096;
    app.intercept = (command) =>
      loading && command === "supervisor_status"
        ? { ...app.loaded(QWEN), state: "starting" }
        : undefined;
    app.status = { ...app.status, state: "starting" };
    await app.open();
    attach(file("notas.txt", "x".repeat(7_000)), file("corto.txt", "hola"));
    await waitFor(() => expect(chips()).toEqual(["notas.txt · 6,8 KB", "corto.txt · 4 B"]), SLOW);
    loading = false;
    app.status = app.loaded(QWEN);
    // Los que caben se quedan en el mensaje; el largo, no.
    await waitFor(() => expect(chips()).toEqual(["notas.txt · 3 páginas", "corto.txt · 4 B"]), {
      timeout: 10_000,
    });
    expect(app.files.read).toEqual([{ name: "notas.txt", text: "x".repeat(7_000) }]);
    expect(alerts()).toEqual([]);
  }, 15_000);

  it("un modelo que no sabe buscar lo dice, con otro a un clic; uno que sabe, no", async () => {
    app.files.facts["largo.pdf"] = { documents: [documentFacts("largo.pdf", { letters: 90_000 })] };
    app.tools[QWEN] = false;
    await app.open();
    attach(file("corto.pdf"));
    await waitFor(() => expect(chips()).toHaveLength(1), SLOW);
    expect(screen.queryByText(/no sabe buscar en los archivos/)).toBeNull();
    attach(file("largo.pdf"));
    expect(await screen.findByText(/no sabe buscar en los archivos/, undefined, SLOW)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Elegir otro modelo" }));
    expect(await screen.findByRole("button", { name: /gpt-oss-20b/ }, SLOW)).toBeTruthy();
  });

  it("con uno que sabe, no se dice nada", async () => {
    app.files.facts["largo.pdf"] = { documents: [documentFacts("largo.pdf", { letters: 90_000 })] };
    await app.open();
    attach(file("largo.pdf"));
    await waitFor(() => expect(chips()).toHaveLength(1), SLOW);
    await wait(30);
    expect(screen.queryByText(/no sabe buscar en los archivos/)).toBeNull();
  });
});

describe("ver lo que se ha leído", () => {
  const dialog = () => screen.findByRole("dialog", undefined, SLOW);

  it("antes de enviar: las páginas y las tablas, con las cifras en su idioma", async () => {
    app.files.facts["todo.zip"] = {
      documents: [documentFacts("acta.pdf", { scanned: 1 }), sheetFacts("ventas.xlsx", 400)],
      skipped: [{ name: "foto.png", why: "unknown" }],
    };
    app.files.texts = {
      "archivo-1/0": { name: "acta.pdf", unit: "page", lines: [], parts: ["Primera", " "], tables: [], cut: true },
      "archivo-1/1": {
        name: "ventas.xlsx",
        unit: "part",
        lines: [],
        parts: [],
        tables: [
          {
            name: "Enero",
            title: "Ventas de 2026",
            columns: ["Quién", "Importe"],
            rows: [["Marta", 1234.5], [null, 2026]],
            total: 400,
          },
        ],
        cut: false,
      },
    };
    await app.open();
    attach(file("todo.zip"));
    fireEvent.click(await screen.findByRole("button", { name: /^Ver lo que se ha leído de todo\.zip/ }, SLOW));
    const view = within(await dialog());
    expect(await view.findByText("Primera", undefined, SLOW)).toBeTruthy();
    expect(view.getByText("Página 2")).toBeTruthy();
    expect(view.getByText("En esta página no hay nada escrito.")).toBeTruthy();
    expect(view.getByText("Es muy largo: aquí no se enseña entero.")).toBeTruthy();
    expect(view.getByText(/^Leído de una imagen/)).toBeTruthy();
    expect(view.getByText(/foto\.png/)).toBeTruthy();
    fireEvent.click(view.getByRole("button", { name: "ventas.xlsx" }));
    expect(await view.findByText("1234,5", undefined, SLOW)).toBeTruthy();
    // Un año no lleva punto de millar.
    expect(view.getByText("2026")).toBeTruthy();
    expect(view.getByText("Las primeras 2 filas de 400")).toBeTruthy();
    fireEvent.click(view.getByRole("button", { name: "Cerrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(app.files.shown).toContainEqual([null, "archivo-1", 0]);
    expect(app.files.shown[app.files.shown.length - 1]).toEqual([null, "archivo-1", 1]);
  });

  it("después, desde su pregunta; y si ya no está, se dice", async () => {
    await app.open();
    attach(file("contrato.pdf"));
    await waitFor(() => expect(chips()).toHaveLength(1), SLOW);
    await send("Resume");
    await answered(1);
    fireEvent.click(within(messages()).getByRole("button", { name: /^Ver lo que se ha leído de contrato\.pdf/ }));
    expect(await within(await dialog()).findByText("Lo que se leyó de este archivo ya no está.", undefined, SLOW)).toBeTruthy();
    const [conversation] = [...app.ipc.conversations.keys()];
    expect(app.files.shown[app.files.shown.length - 1]).toEqual([conversation, "archivo-1", 0]);
  });
});

describe("los pasos de la respuesta", () => {
  const answer = (technical: boolean) =>
    render(
      <MessageItem
        technical={technical}
        figures={false}
        message={
          {
            id: "r",
            role: "assistant",
            content: "Suman 1.200 €.",
            reasoningContent: null,
            createdAtMs: 1,
            requestId: "p",
            profileId: "x",
            phase: "completed",
            meta: null,
            finishReason: "stop",
            usage: null,
            timings: null,
            error: null,
            clientStartedAtMs: null,
            clientEndedAtMs: null,
            cancelUncertain: null,
            eventsDropped: null,
            deltaCount: null,
            steps: [
              {
                position: 1,
                source: "document",
                tool: "consultar_tabla",
                target: null,
                query: "SELECT sum(importe) FROM ventas",
                status: "done",
                error: null,
                firstLine: null,
                lastLine: null,
                total: 1,
                cut: false,
                dropped: false,
                elapsedMs: 30,
              },
            ],
          } as AssistantMessageDto
        }
      />,
    );

  it("la cuenta que ha hecho se ve en Avanzado; en Sencillo, solo que la ha hecho", () => {
    const simple = answer(false);
    expect(simple.container.textContent).toContain("Ha hecho una cuenta en la tabla");
    expect(simple.container.textContent).not.toContain("SELECT");
    simple.unmount();
    expect(answer(true).container.textContent).toContain(
      "Ha hecho una cuenta en la tabla: SELECT sum(importe) FROM ventas",
    );
  });
});

it("una pregunta guardada con una ficha dañada se abre igual", async () => {
  app.seed("vieja", "Vieja", 1);
  const damaged = { ...attachment("a", "roto.pdf"), facts: null } as never;
  app.ipc.conversations.get("vieja")!.attachments = new Map([["vieja-m0", [damaged]]]);
  await app.open();
  await openConversation("Vieja");
  await waitFor(() => expect(inQuestion()).toEqual(["roto.pdf0 archivos"]), SLOW);
});
