/**
 * T13 — Imágenes en el Chat: pegarlas, verlas y que las vea el modelo. Con la `App` real y Rust
 * imitado (`FakeFiles`); abrir y reducir una imagen es cosa de la ventana de verdad
 * (`picture.ts`), que aquí no existe.
 */
import { createEvent, fireEvent, screen, waitFor, within } from "@testing-library/react";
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
vi.mock("../picture", async (original) => ({
  ...(await original<typeof import("../picture")>()),
  preparePicture: async (source: File) => {
    if (/heic|roto/i.test(source.name)) throw new Error("no se puede abrir");
    return { blob: new Blob(["reducida"], { type: "image/png" }), width: 640, height: 480 };
  },
  grayOf: async () => ({ width: 640, height: 480, gray: new Uint8Array(640 * 480) }),
}));

import { managedStatusFor } from "../../engine-studio/__tests__/engineHomeKit";
import { LAST_LAUNCH_STORAGE_KEY } from "../../../lib/lastLaunch";
import { fitScale, isPicture } from "../picture";
import { sightOf, shortModel, type SightInput } from "../sight";
import {
  ChatApp,
  GPT,
  MODEL,
  QWEN,
  SLOW,
  box,
  messages,
  openConversation,
  send,
  sendButton,
  type,
  wait,
} from "./chatAppKit";
import { image } from "./fakeFiles";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  let next = 0;
  URL.createObjectURL = () => `blob:${(next += 1)}`;
  URL.revokeObjectURL = () => undefined;
});

let app: ChatApp;
const PACK = "Ornith+vision";
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.files.visions = [
    {
      profileId: QWEN,
      modelName: "Qwen3.8 27B",
      packId: PACK,
      bytes: 921_704_672,
      ready: true,
      smallPrint: true,
    },
  ];
});
afterEach(() => app.close());

const png = (name = "image.png") => new File(["x"], name, { type: "image/png" });
/** Ctrl+V en el cuadro, o donde esté el cursor. */
function paste(files: File[], text = "", where: Element = box()): boolean {
  const event = createEvent.paste(where, {
    clipboardData: { files, getData: () => text },
  });
  return fireEvent(where, event);
}
function attach(...files: File[]): void {
  fireEvent.change(document.querySelector('input[type="file"]') as HTMLInputElement, {
    target: { files },
  });
}
const thumbs = () =>
  screen
    .queryAllByRole("button", { name: /^Ver .* en grande$/ })
    .map((button) => button.getAttribute("aria-label"));
const alerts = () => screen.queryAllByRole("alert").map((item) => item.textContent);
const answered = async (times: number) => {
  await waitFor(() => expect(app.ipc.callCount("protected_turn_confirm")).toBe(times), SLOW);
  await screen.findByRole("button", { name: "Enviar" }, SLOW);
};
const starts = () => app.orders.filter((order) => order.startsWith("start"));

describe("una imagen en la pregunta", () => {
  beforeEach(() => app.alwaysSee.add(QWEN));

  it("se pega, se ve, viaja y se queda en la conversación", async () => {
    await app.open();
    expect(paste([png()])).toBe(false);
    await waitFor(() => expect(thumbs()).toEqual(["Ver captura.png en grande"]), SLOW);
    // La que se manda es la que ha preparado la ventana, no el archivo.
    const [, bytes, options] = invokeMock.mock.calls.find(([name]) => name === "attachment_image")!;
    expect(new TextDecoder().decode(bytes)).toBe("reducida");
    expect(options).toEqual({ headers: { "x-name": "captura.png" } });
    await send("¿Qué pone aquí?");
    await answered(1);
    expect(app.sent()[0]).toMatchObject({ attachments: ["imagen-1"] });
    expect(app.sent()[0]!.messages).toEqual([
      expect.objectContaining({ role: "user", content: "¿Qué pone aquí?" }),
    ]);
    const sent = within(messages()).getByRole("list", { name: "Imágenes de la pregunta" });
    expect(sent.querySelectorAll("img")).toHaveLength(1);
    // Cargado ya para ver: nada que volver a cargar.
    expect(app.orders).toEqual([]);

    await app.restart();
    await openConversation("¿Qué pone aquí?");
    await waitFor(() => expect(thumbs()).toEqual(["Ver captura.png en grande"]), SLOW);
    const [conversation] = [...app.ipc.conversations.keys()];
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("attachment_picture", {
        conversationId: conversation,
        id: "imagen-1",
      }),
    );
  });

  it("al pulsarla se ve entera, con lo que mide", async () => {
    await app.open();
    attach(png("plano.png"));
    fireEvent.click(await screen.findByRole("button", { name: "Ver plano.png en grande" }, SLOW));
    const view = await screen.findByRole("dialog", undefined, SLOW);
    expect(within(view).getByRole("heading").textContent).toBe("plano.png");
    expect(view.textContent).toContain("640 × 480");
    expect(within(view).getByRole("img", { name: "plano.png" })).toBeTruthy();
    fireEvent.click(within(view).getByRole("button", { name: "Cerrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "Quitar plano.png" }));
    await waitFor(() => expect(app.files.dropped).toEqual(["imagen-1"]), SLOW);
    expect(thumbs()).toEqual([]);
  });

  it("si lo copiado también es texto, como unas celdas de Excel, se pega el texto", async () => {
    await app.open();
    expect(paste([png()], "Marta\t10,5")).toBe(true);
    await wait(30);
    expect(thumbs()).toEqual([]);
  });

  it("también con el cursor fuera del cuadro, pero no si se está escribiendo en otro sitio", async () => {
    app.seed("vieja", "Vieja", 1);
    await app.open();
    const search = await screen.findByPlaceholderText("Buscar", undefined, SLOW);
    expect(paste([png()], "", search)).toBe(true);
    await wait(30);
    expect(thumbs()).toEqual([]);
    // Al abrir, el cursor ya está en el cuadro: se saca para ver que vuelve.
    box().blur();
    expect(document.activeElement).toBe(document.body);
    expect(paste([png()], "", document.body)).toBe(false);
    await waitFor(() => expect(thumbs()).toEqual(["Ver captura.png en grande"]), SLOW);
    expect(document.activeElement).toBe(box());
    // En el cuadro, una sola vez aunque lo oiga también la ventana.
    paste([png()]);
    await waitFor(() => expect(thumbs()).toHaveLength(2), SLOW);
    await wait(50);
    expect(thumbs()).toHaveLength(2);
  });

  it("la que no se puede abrir se dice, con qué hacer", async () => {
    await app.open();
    attach(new File(["x"], "IMG_1.HEIC"), new File(["x"], "roto.tiff"), png("bien.png"));
    await waitFor(() => expect(thumbs()).toEqual(["Ver bien.png en grande"]), SLOW);
    await waitFor(() => expect(alerts().join(" ")).toContain("Ábrela con Fotos de Windows"), SLOW);
    expect(alerts().join(" ")).toContain("«roto.tiff» no se puede abrir como imagen.");
  });

  it("si ya no está, se dice en su sitio", async () => {
    app.seed("vieja", "Vieja", 1);
    const files = new Map([["vieja-m0", [image("perdida", "foto.png")]]]);
    app.ipc.conversations.get("vieja")!.attachments = files;
    app.intercept = (command) =>
      command === "attachment_picture" ? { value: new ArrayBuffer(0) } : undefined;
    await app.open();
    await openConversation("Vieja");
    expect(await screen.findByText("foto.png ya no está", undefined, SLOW)).toBeTruthy();
  });
});

describe("cargarlo para que vea", () => {
  /** Una conversación de antes, con una imagen en su primera pregunta. */
  async function openOld(): Promise<void> {
    app.seed("vieja", "Vieja", 1);
    const old = image("una", "foto.png");
    app.files.keep(old);
    app.ipc.conversations.get("vieja")!.attachments = new Map([["vieja-m0", [old]]]);
    await app.open();
    await openConversation("Vieja");
    await waitFor(() => expect(thumbs()).toHaveLength(1), SLOW);
  }

  it("empieza al pegar la imagen, y el mensaje sale solo, una vez, cuando ya ve", async () => {
    await app.open();
    await waitFor(() => expect(sendButton()).toBeTruthy(), SLOW);
    paste([png()]);
    type("¿Qué pone?");
    await waitFor(() => expect(starts()).toEqual([`start ${QWEN} para ver`]), SLOW);
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
    fireEvent.click(sendButton());
    await answered(1);
    await wait(50);
    expect(app.sent()).toHaveLength(1);
    expect(app.sent()[0]).toMatchObject({ attachments: ["imagen-1"] });
    // Una vez, y ya no se vuelve a cargar.
    expect(starts()).toHaveLength(1);
  });

  it("si se pega mientras contesta, la respuesta no se corta: se carga al acabar", async () => {
    app.useBase({ manualWorker: true });
    await app.open();
    await send("Hola");
    await screen.findByRole("button", { name: "Detener" }, SLOW);
    paste([png()]);
    await waitFor(() => expect(thumbs()).toHaveLength(1), SLOW);
    await wait(200);
    expect(app.orders).toEqual([]);
    app.ipc.emitTerminalForActiveTurn("completed");
    await waitFor(() => expect(app.orders).toEqual(["stop", `start ${QWEN} para ver`]), SLOW);
  });

  it("si se reinicia desde otro sitio sin lo que le hace ver, se vuelve a cargar", async () => {
    await app.open();
    paste([png()]);
    await send("¿Qué pone?");
    await answered(1);
    expect(starts()).toHaveLength(1);
    app.restartElsewhere();
    fireEvent(window, new Event("focus"));
    await wait(100);
    paste([png("otra.png")]);
    await waitFor(() => expect(starts()).toHaveLength(2), { timeout: 12_000 });
    expect(starts()[1]).toBe(`start ${QWEN} para ver`);
    expect(screen.queryByText(/no puede ver/)).toBeNull();
  }, 20_000);

  it("sin imágenes no se toca nada", async () => {
    await app.open();
    await app.ask("Hola");
    expect(app.orders).toEqual([]);
    expect(invokeMock.mock.calls.some(([name]) => name === "llama_vision_profiles")).toBe(false);
  });

  it("si la conversación tenía imágenes, al preguntar de nuevo y no al abrirla", async () => {
    await openOld();
    await wait(50);
    expect(app.orders).toEqual([]);
    await send("¿Y la fecha?");
    await answered(1);
    expect(starts()).toEqual([`start ${QWEN} para ver`]);
  });

  it("si se carga y aun así no ve, lo dice, no insiste y queda leer su texto", async () => {
    app.intercept = (command, args) => {
      // Un motor que arranca, pero no con lo que hace falta.
      if (command === "llama_service_start") {
        return app.backend && Promise.resolve(app.loaded(String(args.profileId)));
      }
      return undefined;
    };
    await app.open();
    paste([png()]);
    expect(
      await screen.findByText("Qwen3.8 no puede ver la imagen ahora mismo.", undefined, SLOW),
    ).toBeTruthy();
    const loads = () => invokeMock.mock.calls.filter(([name]) => name === "llama_service_start").length;
    await wait(200);
    expect(loads()).toBe(1);
    type("¿Qué pone?");
    expect(sendButton().disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Leer solo el texto" }));
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
  });

  it("sin ningún modelo cargado, se carga al enviar, una sola vez y ya viendo", async () => {
    localStorage.setItem(
      LAST_LAUNCH_STORAGE_KEY,
      JSON.stringify({ engine: "llama-cpp", profileId: QWEN }),
    );
    await app.open();
    fireEvent.click(document.querySelector(".law-chip-menu__toggle") as HTMLElement);
    fireEvent.click(await screen.findByRole("button", { name: "Parar el motor" }, SLOW));
    await waitFor(() => expect(app.orders).toEqual(["stop"]), SLOW);
    app.orders = [];
    paste([png()]);
    await waitFor(() => expect(thumbs()).toHaveLength(1), SLOW);
    await wait(100);
    // Puede que no se envíe nunca.
    expect(app.orders).toEqual([]);
    type("¿Qué pone?");
    fireEvent.click(await screen.findByRole("button", { name: /^Cargar Qwen3\.8.* y enviar$/ }, SLOW));
    await answered(1);
    expect(app.orders).toEqual([`start ${QWEN} para ver`]);
    expect(app.sent()[0]).toMatchObject({ attachments: ["imagen-1"] });
  });

  it("si no puede cargarse para ver, se dice, no se repite y queda leer su texto", async () => {
    let loads = 0;
    app.intercept = (command) => {
      if (command !== "llama_service_start") return undefined;
      loads += 1;
      return { error: { code: "x", message: { code: "nuevo.sin.texto", params: {} } } };
    };
    await app.open();
    paste([png()]);
    type("¿Qué pone?");
    expect(
      await screen.findByText("Qwen3.8 no puede ver la imagen ahora mismo.", undefined, SLOW),
    ).toBeTruthy();
    await wait(200);
    expect(loads).toBe(1);
    expect(app.sent()).toHaveLength(0);
    expect(box().value).toBe("¿Qué pone?");
    expect(screen.getByRole("button", { name: "Leer solo el texto" })).toBeTruthy();
  });

  it("contestar otra vez una pregunta con imágenes: antes, que las vea", async () => {
    await openOld();
    const again = await screen.findByRole("button", { name: "Contestar otra vez" }, SLOW);
    await waitFor(() => expect((again as HTMLButtonElement).disabled).toBe(false), SLOW);
    // Hasta saber qué modelos ven.
    await wait(50);
    fireEvent.click(again);
    await answered(1);
    expect(app.sent()[0]).toMatchObject({ attachments: ["una"] });
    expect(starts()).toEqual([`start ${QWEN} para ver`]);
  });
});

describe("si le falta el archivo para ver", () => {
  beforeEach(() => {
    app.files.visions = [{ ...app.files.visions[0]!, ready: false }];
  });

  it("se baja con un botón, dice cuánto lleva, y la pregunta sale sola al acabar", async () => {
    await app.open();
    paste([png()]);
    type("¿Qué pone?");
    expect(
      await screen.findByText("Para ver imágenes, a Qwen3.8 le falta un archivo de 879 MB.", undefined, SLOW),
    ).toBeTruthy();
    // Nada sale sin que la vea.
    expect(sendButton().disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Descargar" }));
    await waitFor(() => expect(app.files.asked).toEqual([PACK]), SLOW);
    app.files.getting!.done = 327_155_712;
    expect(
      await screen.findByText(
        "Descargando: 312 MB de 879 MB. Tu pregunta sale sola al acabar.",
        undefined,
        SLOW,
      ),
    ).toBeTruthy();
    expect(app.sent()).toHaveLength(0);
    app.files.finishDownload();
    await answered(1);
    expect(starts()).toEqual([`start ${QWEN} para ver`]);
    expect(app.sent()).toHaveLength(1);
    expect(app.sent()[0]).toMatchObject({ attachments: ["imagen-1"] });
  }, 20_000);

  it("cancelar la descarga lo deja como estaba, con la pregunta en su sitio", async () => {
    await app.open();
    paste([png()]);
    type("¿Qué pone?");
    fireEvent.click(await screen.findByRole("button", { name: "Descargar" }, SLOW));
    const notice = await screen.findByText(/Tu pregunta sale sola/, undefined, SLOW);
    fireEvent.click(within(notice.parentElement!).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByText(/Tu pregunta sale sola/)).toBeNull(), SLOW);
    // No es un fallo: se ofrece lo mismo que antes.
    expect(screen.getByText(/^Para ver imágenes, a Qwen3\.8 le falta/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Descargar" })).toBeTruthy();
    await wait(2_300);
    expect(app.sent()).toHaveLength(0);
    expect(box().value).toBe("¿Qué pone?");
    expect(thumbs()).toHaveLength(1);
  }, 20_000);

  it("con solo la imagen no sale nada: la pregunta se escribe mientras se baja", async () => {
    await app.open();
    paste([png()]);
    fireEvent.click(await screen.findByRole("button", { name: "Descargar" }, SLOW));
    expect(
      await screen.findByText(/Mientras, puedes escribir la pregunta\.$/, undefined, SLOW),
    ).toBeTruthy();
    // Aún sin acabar de bajar, ya se puede enviar: queda esperando.
    await send("¿Qué pone?");
    expect(await screen.findByText(/Tu pregunta sale sola al acabar/, undefined, SLOW)).toBeTruthy();
    // Bajándose no se carga nada: habría que cargarlo dos veces.
    expect(app.orders).toEqual([]);
    app.files.finishDownload();
    await answered(1);
    expect(starts()).toEqual([`start ${QWEN} para ver`]);
    expect(app.sent()[0]!.messages).toEqual([
      expect.objectContaining({ role: "user", content: "¿Qué pone?" }),
    ]);
  }, 20_000);

  it("sin ningún modelo cargado, espera a tenerlo: no se carga dos veces", async () => {
    localStorage.setItem(
      LAST_LAUNCH_STORAGE_KEY,
      JSON.stringify({ engine: "llama-cpp", profileId: QWEN }),
    );
    await app.open();
    fireEvent.click(document.querySelector(".law-chip-menu__toggle") as HTMLElement);
    fireEvent.click(await screen.findByRole("button", { name: "Parar el motor" }, SLOW));
    await waitFor(() => expect(app.orders).toEqual(["stop"]), SLOW);
    app.orders = [];
    paste([png()]);
    type("¿Qué pone?");
    fireEvent.click(await screen.findByRole("button", { name: "Descargar" }, SLOW));
    await screen.findByText(/Tu pregunta sale sola al acabar/, undefined, SLOW);
    await wait(100);
    expect(app.orders).toEqual([]);
    app.files.finishDownload();
    await answered(1);
    expect(app.orders).toEqual([`start ${QWEN} para ver`]);
  }, 20_000);

  it("si no se puede descargar, se dice por qué y se puede volver a intentar", async () => {
    app.files.refuseDownload = "No hay conexión con internet.";
    await app.open();
    paste([png()]);
    fireEvent.click(await screen.findByRole("button", { name: "Descargar" }, SLOW));
    expect(await screen.findByText("No hay conexión con internet.", undefined, SLOW)).toBeTruthy();
    app.files.refuseDownload = null;
    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(app.files.asked).toEqual([PACK, PACK]), SLOW);
  });
});

describe("con un modelo que no ve", () => {
  beforeEach(() => {
    app.status = app.loaded(GPT);
  });

  it("un botón pasa la pregunta a uno que sí, y sale sola", async () => {
    await app.open();
    paste([png()]);
    type("¿Qué pone?");
    const notice = await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW);
    expect(notice.textContent).toBe("gpt-oss solo lee texto. Qwen3.8 sí puede ver la imagen.");
    expect(sendButton().disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Preguntar a Qwen3.8" }));
    await answered(1);
    expect(app.orders).toEqual(["stop", `start ${QWEN} para ver`]);
    expect(app.sent()).toHaveLength(1);
    expect(app.sent()[0]).toMatchObject({ profileId: QWEN, attachments: ["imagen-1"] });
  });

  it("si el motor tarda en decir qué sabe hacer, se espera: no se carga otra vez", async () => {
    // Está listo, pero lo último que se supo de él es de cuando aún cargaba: que no responde.
    let until = 0;
    app.intercept = (command) => {
      if (command !== "managed_service_status" || starts().length === 0) return undefined;
      if (app.status.state !== "ready") return undefined;
      if (until === 0) until = Date.now() + 1_500;
      if (Date.now() > until) return undefined;
      const busy = { code: "nuevo.sin.texto", params: {} };
      const status = managedStatusFor(app.status, "strata");
      return { ...status, engine: "llama-cpp", errorCode: "loading", error: busy };
    };
    await app.open();
    paste([png()]);
    type("¿Qué pone?");
    fireEvent.click(await screen.findByRole("button", { name: "Preguntar a Qwen3.8" }, SLOW));
    await waitFor(() => expect(until).toBeGreaterThan(0), SLOW);
    await waitFor(() => expect(app.sent()).toHaveLength(1), { timeout: 12_000 });
    expect(starts()).toEqual([`start ${QWEN} para ver`]);
  }, 25_000);

  it("si al que ve le falta su archivo, el botón lo baja y luego lo carga", async () => {
    app.files.visions = [{ ...app.files.visions[0]!, ready: false }];
    await app.open();
    paste([png(), png("otra.png")]);
    type("¿Qué pone?");
    const notice = await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW);
    expect(notice.textContent).toBe(
      "gpt-oss solo lee texto. Qwen3.8 sí puede, si le bajas un archivo de 879 MB.",
    );
    fireEvent.click(screen.getByRole("button", { name: "Preguntar a Qwen3.8" }));
    await screen.findByText(/^Descargando:.*al acabar\.$/, undefined, SLOW);
    // Mientras, el que hay sigue cargado.
    expect(app.orders).toEqual([]);
    app.files.finishDownload();
    await answered(1);
    expect(app.orders).toEqual(["stop", `start ${QWEN} para ver`]);
    expect(app.sent()[0]).toMatchObject({
      profileId: QWEN,
      attachments: ["imagen-1", "imagen-2"],
    });
  }, 20_000);

  it("y si se cancela, se vuelve al que había", async () => {
    app.files.visions = [{ ...app.files.visions[0]!, ready: false }];
    await app.open();
    paste([png(), png("otra.png")]);
    await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW);
    fireEvent.click(screen.getByRole("button", { name: "Preguntar a Qwen3.8" }));
    const notice = await screen.findByText(/^Descargando: .* Mientras/, undefined, SLOW);
    const cancel = within(notice.parentElement!).getByRole("button", { name: "Cancelar" });
    await waitFor(() => expect((cancel as HTMLButtonElement).disabled).toBe(false), SLOW);
    fireEvent.click(cancel);
    expect(await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW)).toBeTruthy();
    expect(app.orders).toEqual([]);
  }, 20_000);

  it("con varias imágenes lo dice en plural", async () => {
    await app.open();
    paste([png(), png("otra.png")]);
    expect(
      await screen.findByText(/Qwen3\.8 sí puede ver las imágenes\.$/, undefined, SLOW),
    ).toBeTruthy();
  });

  it("elegirlo en la lista lo carga ya viendo, una sola vez", async () => {
    await app.open();
    paste([png()]);
    await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW);
    fireEvent.click(document.querySelector(".law-chip-menu__toggle") as HTMLElement);
    const tag = await screen.findByText("Ve imágenes", undefined, SLOW);
    fireEvent.click(tag.closest("button")!);
    await waitFor(() => expect(screen.queryByText(/solo lee texto/)).toBeNull(), SLOW);
    await wait(100);
    expect(app.orders).toEqual(["stop", `start ${QWEN} para ver`]);
  });

  it("si después se escoge otro a mano, manda lo escogido", async () => {
    await app.open();
    paste([png()]);
    fireEvent.click(await screen.findByRole("button", { name: "Preguntar a Qwen3.8" }, SLOW));
    await waitFor(() => expect(starts()).toEqual([`start ${QWEN} para ver`]), SLOW);
    await waitFor(() => expect(screen.queryByText(/solo lee texto/)).toBeNull(), SLOW);
    await wait(100);
    fireEvent.click(document.querySelector(".law-chip-menu__toggle") as HTMLElement);
    const all = await screen.findAllByRole("button", { name: new RegExp(MODEL[GPT]!) }, SLOW);
    fireEvent.click(all.find((button) => button.matches(".law-picker__item"))!);
    // Ya cargado, no al empezar: entonces es cuando se volvería al de antes.
    const chip = () => document.querySelector(".law-chat__chip")?.textContent ?? "";
    await waitFor(() => expect(chip()).toMatch(/Modelo disponible.*gpt-oss/), SLOW);
    expect(await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW)).toBeTruthy();
    await wait(200);
    expect(starts()).toHaveLength(2);
    expect(starts()[1]).toContain(GPT);
  });

  it("otro le lee solo el texto, y contesta él", async () => {
    await app.open();
    paste([png()]);
    fireEvent.click(await screen.findByRole("button", { name: "Leer solo el texto" }, SLOW));
    await waitFor(() => expect(app.files.letters).toEqual(["captura.png 640x480"]), SLOW);
    expect(await screen.findByText("captura.png", undefined, SLOW)).toBeTruthy();
    expect(thumbs()).toEqual([]);
    await send("Resume");
    await answered(1);
    expect(app.sent()[0]).toMatchObject({ profileId: GPT, attachments: ["archivo-2"] });
    expect(app.orders).toEqual([]);
    // La imagen ya no es de nadie.
    expect(app.files.dropped).toEqual(["imagen-1"]);
  });

  it("si no hay nada escrito, lo dice y la imagen se queda", async () => {
    app.files.problems = { "captura.png": "empty" };
    await app.open();
    paste([png()]);
    fireEvent.click(await screen.findByRole("button", { name: "Leer solo el texto" }, SLOW));
    await waitFor(
      () => expect(alerts().join(" ")).toContain("En «captura.png» no hay nada escrito"),
      SLOW,
    );
    expect(thumbs()).toEqual(["Ver captura.png en grande"]);
  });

  it("si ninguno de los suyos ve, queda leer el texto", async () => {
    app.files.visions = [];
    await app.open();
    paste([png()]);
    expect(await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Preguntar a/ })).toBeNull();
    expect(screen.getByRole("button", { name: "Leer solo el texto" })).toBeTruthy();
  });

  it("al quitar la imagen, el aviso se va y se puede enviar", async () => {
    await app.open();
    paste([png()]);
    type("Hola");
    await screen.findByText(/^gpt-oss solo lee texto\./, undefined, SLOW);
    fireEvent.click(screen.getByRole("button", { name: "Quitar captura.png" }));
    await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
    expect(screen.queryByText(/solo lee texto/)).toBeNull();
    expect(app.orders).toEqual([]);
  });

  it("la lista de modelos dice cuáles ven", async () => {
    await app.open();
    fireEvent.click(document.querySelector(".law-chip-menu__toggle") as HTMLElement);
    const tag = await screen.findByText("Ve imágenes", undefined, SLOW);
    expect(tag.closest("button")!.textContent).toContain(MODEL[QWEN]);
    expect(screen.getAllByText(/Ve imágenes/)).toHaveLength(1);
  });

  it("y cuál falla con la letra pequeña", async () => {
    app.files.visions = [{ ...app.files.visions[0]!, smallPrint: false }];
    await app.open();
    fireEvent.click(document.querySelector(".law-chip-menu__toggle") as HTMLElement);
    expect(
      await screen.findByText("Ve imágenes; falla con la letra pequeña", undefined, SLOW),
    ).toBeTruthy();
  });
});

describe("la cuenta", () => {
  const choice = (profileId: string, model = profileId) => ({
    engine: "llama-cpp" as const,
    profileId,
    model,
  });
  const vision = (profileId: string, ready: boolean, smallPrint = false) => ({
    profileId,
    modelName: profileId,
    packId: `${profileId}+vision`,
    bytes: 100,
    ready,
    smallPrint,
  });
  const input = (more: Partial<SightInput>): SightInput => ({
    attached: true,
    before: false,
    answering: choice("a"),
    sees: false,
    tried: false,
    visions: [vision("b", false), vision("c", true)],
    choices: ["a", "b", "c"].map((id) => choice(id)),
    downloading: null,
    ...more,
  });

  it("de los que ven, mejor uno que ya pueda", () => {
    expect(sightOf(input({}))).toMatchObject({ kind: "blind", other: { choice: { profileId: "c" } } });
    const only = input({ visions: [vision("b", false)] });
    expect(sightOf(only)).toMatchObject({ kind: "blind", other: { choice: { profileId: "b" } } });
    // Y de los que pueden, el que mejor lee.
    const both = input({ visions: [vision("b", true), vision("c", true, true)] });
    expect(sightOf(both)).toMatchObject({ kind: "blind", other: { choice: { profileId: "c" } } });
  });

  it("las imágenes de antes no impiden contestar a quien no ve", () => {
    const past = { attached: false, before: true };
    expect(sightOf(input(past)).kind).toBe("fine");
    expect(sightOf(input({ ...past, answering: choice("b") })).kind).toBe("fine");
    expect(sightOf(input({ ...past, visions: null })).kind).toBe("fine");
    expect(sightOf(input({ ...past, answering: choice("c") })).kind).toBe("load");
    expect(sightOf(input({ ...past, answering: choice("c"), tried: true })).kind).toBe("fine");
  });

  it("sin saber aún quién ve, la imagen espera", () => {
    expect(sightOf(input({ visions: null })).kind).toBe("checking");
  });

  it("con otra descarga en marcha, la suya sigue pendiente", () => {
    const answering = choice("b");
    expect(sightOf(input({ answering })).kind).toBe("missing");
    const own = { packId: "b+vision", done: 1, total: 2 };
    expect(sightOf(input({ answering, downloading: own })).kind).toBe("downloading");
    const other = { ...own, packId: "x" };
    expect(sightOf(input({ answering, downloading: other })).kind).toBe("missing");
  });

  it("el nombre corto de un modelo", () => {
    for (const [name, short] of [
      ["Ornith-1.5-9B-Q4_K_M", "Ornith"],
      ["Ornith 1.5 9B", "Ornith"],
      ["Gemma 4 E4B", "Gemma"],
      ["gpt-oss-20b-MXFP4", "gpt-oss"],
      ["gemma-4-E4B-it-Q4_0", "gemma"],
      ["Qwen3.8-27B-UD-Q4_K_M", "Qwen3.8"],
      ["mi modelo", "mi modelo"],
      ["7b", "7b"],
    ]) {
      expect(shortModel(name!)).toBe(short);
    }
  });

  it("se reduce lo justo, y nunca se agranda", () => {
    const pixels = 2_100_000;
    expect(fitScale({ width: 1_920, height: 1_080 }, { pixels, side: 8_192 })).toBe(1);
    expect(fitScale({ width: 100, height: 100 }, { pixels, side: 8_192 })).toBe(1);
    const scale = fitScale({ width: 3_840, height: 2_160 }, { pixels, side: 8_192 });
    expect(3_840 * scale * 2_160 * scale).toBeCloseTo(pixels, 0);
    // Una tira larguísima se queda en lo que mide un lado.
    expect(fitScale({ width: 20_000, height: 50 }, { pixels, side: 8_192 }) * 20_000).toBeCloseTo(8_192);
  });

  it("qué es una imagen", () => {
    expect(isPicture({ name: "sin nombre", type: "image/webp" })).toBe(true);
    expect(isPicture({ name: "IMG_1.HEIC", type: "" })).toBe(true);
    // Un SVG es un texto: se lee como código.
    expect(isPicture({ name: "logo.svg", type: "image/svg+xml" })).toBe(false);
    expect(isPicture({ name: "a.pdf", type: "application/pdf" })).toBe(false);
  });
});
