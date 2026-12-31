/**
 * Adjuntos de texto y código (T3 · fase 4): clasificación, límite, formato
 * que viaja al modelo y lectura de vuelta para mostrar fichas.
 */
import { describe, expect, it } from "vitest";
import {
  ATTACHMENT_CONTEXT_SHARE,
  CHARS_PER_TOKEN_ESTIMATE,
  MAX_FILE_BYTES,
  MAX_MESSAGE_CHARS,
  TEXT_RESERVE_CHARS,
  attachmentBudgetChars,
  attachmentsChars,
  cleanName,
  decodeText,
  formatMessage,
  formatSize,
  installFileDropGuard,
  isRejection,
  readAttachment,
  rejectionMessage,
  splitMessage,
  type Attachment,
  type FileLike,
} from "../attachments";
import { CHAT_JARGON } from "../plainText";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const utf8 = (text: string) => new TextEncoder().encode(text);

function fileOf(name: string, bytes: Uint8Array, type = "", size = bytes.length): FileLike {
  return {
    name,
    size,
    type,
    arrayBuffer: async () => bytes.slice().buffer,
  };
}

let seq = 0;
const nextId = () => `a${(seq += 1)}`;

function att(name: string, content: string): Attachment {
  return { id: nextId(), name, sizeBytes: utf8(content).length, content };
}

describe("límite según el contexto del modelo", () => {
  it("la mitad del contexto, a 3 caracteres por token", () => {
    expect(ATTACHMENT_CONTEXT_SHARE).toBe(0.5);
    expect(CHARS_PER_TOKEN_ESTIMATE).toBe(3);
    expect(attachmentBudgetChars(4096)).toBe(6144);
    expect(attachmentBudgetChars(8192)).toBe(12_288);
  });

  it("nunca más de lo que acepta el backend en un mensaje, menos la reserva para el texto", () => {
    expect(MAX_MESSAGE_CHARS).toBe(32_000);
    expect(attachmentBudgetChars(131_072)).toBe(MAX_MESSAGE_CHARS - TEXT_RESERVE_CHARS);
    expect(attachmentBudgetChars(null)).toBe(MAX_MESSAGE_CHARS - TEXT_RESERVE_CHARS);
    expect(attachmentBudgetChars(0)).toBe(MAX_MESSAGE_CHARS - TEXT_RESERVE_CHARS);
  });
});

describe("tamaños legibles", () => {
  it("B, KB y MB con coma decimal", () => {
    expect(formatSize(512)).toBe("512 B");
    expect(formatSize(1536)).toBe("1,5 KB");
    expect(formatSize(2048)).toBe("2 KB");
    expect(formatSize(3 * 1024 * 1024)).toBe("3 MB");
  });
});

describe("solo texto", () => {
  it("UTF-8 válido sin bytes nulos: texto, sin BOM y con saltos normalizados", () => {
    expect(decodeText(utf8("﻿hola\r\nmundo\rñ"))).toBe("hola\nmundo\nñ");
  });

  it("bytes nulos o UTF-8 inválido: binario", () => {
    expect(decodeText(new Uint8Array([0x68, 0x00, 0x69]))).toBeNull();
    expect(decodeText(new Uint8Array([0xff, 0xfe, 0x41]))).toBeNull();
  });

  // Los mismos casos que `projects/text.rs`: Chat y Programar leen lo mismo.
  it("lo que guardan otros programas de Windows también es texto", () => {
    const bytes = (...list: number[]) => new Uint8Array(list);
    // Un CSV de Excel: «canción;5 €» en ANSI.
    expect(
      decodeText(bytes(0x63, 0x61, 0x6e, 0x63, 0x69, 0xf3, 0x6e, 0x3b, 0x35, 0x20, 0x80, 0x0d, 0x0a, 0x78)),
    ).toBe("canción;5 €\nx");
    // El «Unicode» del Bloc de notas, y al revés.
    expect(decodeText(bytes(0xff, 0xfe, 0x68, 0x00, 0xf1, 0x00))).toBe("hñ");
    expect(decodeText(bytes(0xfe, 0xff, 0x00, 0x68, 0x00, 0xf1))).toBe("hñ");
  });

  it("un binario sigue sin serlo, lleve ceros o no", () => {
    const bytes = (...list: number[]) => new Uint8Array(list);
    expect(decodeText(bytes(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d))).toBeNull();
    expect(decodeText(bytes(0xff, 0xd8, 0x01, 0x02, 0x03, 0x04, 0xe1, 0x05))).toBeNull();
    // Dice ser UTF-8 o UTF-16 y no lo es.
    expect(decodeText(bytes(0xef, 0xbb, 0xbf, 0xf3, 0x6e))).toBeNull();
    expect(decodeText(bytes(0xff, 0xfe, 0x00, 0xd8, 0x41, 0x00))).toBeNull();
    expect(decodeText(bytes(0xff, 0xfe, 0x41, 0x00, 0x00, 0x00))).toBeNull();
  });

  it("nombre en una sola línea y sin caracteres de control", () => {
    expect(cleanName("a\nb\u0007.ts")).toBe("a b .ts");
    expect(cleanName("  ")).toBe("archivo");
  });
});

describe("leer un archivo", () => {
  const budget = 1000;

  it("código con cualquier extensión (o ninguna) se acepta como texto", async () => {
    for (const name of ["main.rs", "datos.csv", "Dockerfile", "config.json", "notas.md"]) {
      const result = await readAttachment(fileOf(name, utf8("x = 1\n")), [], budget, nextId);
      expect(isRejection(result)).toBe(false);
      if (!isRejection(result)) {
        expect(result.name).toBe(name);
        expect(result.content).toBe("x = 1\n");
        expect(result.sizeBytes).toBe(6);
      }
    }
  });

  it("imágenes, PDF y Word: rechazados con su propia frase, sin leerlos", async () => {
    let read = false;
    const spy: FileLike = {
      name: "foto.png",
      size: 10,
      type: "image/png",
      arrayBuffer: async () => {
        read = true;
        return new ArrayBuffer(0);
      },
    };
    const results = [
      await readAttachment(spy, [], budget, nextId),
      await readAttachment(fileOf("informe.pdf", utf8("%PDF")), [], budget, nextId),
      await readAttachment(fileOf("carta.docx", utf8("PK")), [], budget, nextId),
    ];
    expect(read).toBe(false);
    for (const result of results) {
      expect(isRejection(result) && result.kind).toBe("unsupportedKind");
    }
    const message = rejectionMessage({ kind: "unsupportedKind", name: "foto.png" }, budget);
    expect(message).toBe("«foto.png» no se puede adjuntar aquí: solo textos y código.");
  });

  it("binario con extensión de texto: rechazado con frase llana", async () => {
    const result = await readAttachment(
      fileOf("raro.txt", new Uint8Array([0x00, 0x01, 0x02])),
      [],
      budget,
      nextId,
    );
    expect(isRejection(result) && result.kind).toBe("binary");
    expect(rejectionMessage({ kind: "binary", name: "raro.txt" }, budget)).toBe(
      "«raro.txt» no es un archivo de texto: solo se pueden adjuntar textos y código.",
    );
  });

  it("vacío o solo espacios: rechazado", async () => {
    const result = await readAttachment(fileOf("vacio.txt", utf8("  \n")), [], budget, nextId);
    expect(isRejection(result) && result.kind).toBe("empty");
  });

  it("archivo enorme: rechazado sin leerlo", async () => {
    const result = await readAttachment(
      fileOf("enorme.log", utf8("x"), "", MAX_FILE_BYTES + 1),
      [],
      budget,
      nextId,
    );
    expect(isRejection(result) && result.kind).toBe("tooLargeFile");
  });

  it("si no cabe en el límite junto a lo ya adjunto: rechazado, con el límite en la frase", async () => {
    const first = await readAttachment(fileOf("a.txt", utf8("a".repeat(600))), [], budget, nextId);
    expect(isRejection(first)).toBe(false);
    const second = await readAttachment(
      fileOf("b.txt", utf8("b".repeat(600))),
      [first as Attachment],
      budget,
      nextId,
    );
    expect(isRejection(second) && second.kind).toBe("overBudget");
    expect(rejectionMessage({ kind: "overBudget", name: "b.txt" }, budget)).toContain(
      formatSize(budget),
    );
  });

  it("error de lectura: rechazado, nunca lanza", async () => {
    const broken: FileLike = {
      name: "roto.txt",
      size: 3,
      type: "text/plain",
      arrayBuffer: async () => {
        throw new Error("E/S");
      },
    };
    const result = await readAttachment(broken, [], budget, nextId);
    expect(isRejection(result) && result.kind).toBe("unreadable");
  });

  it("las frases de rechazo no usan jerga", () => {
    for (const kind of ["unsupportedKind", "binary", "empty", "tooLargeFile", "overBudget", "unreadable"] as const) {
      expect(rejectionMessage({ kind, name: "x.txt" }, budget)).not.toMatch(CHAT_JARGON);
    }
  });
});

describe("formato que viaja al modelo y vuelta", () => {
  it("lo escrito primero y, detrás, cada archivo como bloque de código con su nombre", () => {
    const content = formatMessage("Revisa esto", [
      att("main.rs", "fn main() {}\n"),
      att("datos.csv", "a,b\n1,2"),
    ]);
    expect(content).toBe(
      "Revisa esto\n\n" +
        "Archivo adjunto: main.rs\n```rust\nfn main() {}\n```\n\n" +
        "Archivo adjunto: datos.csv\n```csv\na,b\n1,2\n```",
    );
  });

  it("T3b 4b-2: la cabecera va en el idioma de la interfaz y se reconocen siempre las dos", () => {
    const files = [att("main.rs", "fn main() {}"), att("b.txt", "hola")];
    const english = formatMessage("Review this", files, "en");
    expect(english).toBe(
      "Review this\n\nAttached file: main.rs\n```rust\nfn main() {}\n```\n\nAttached file: b.txt\n```text\nhola\n```",
    );
    const back = [
      { name: "main.rs", content: "fn main() {}" },
      { name: "b.txt", content: "hola" },
    ];
    expect(splitMessage(english)).toEqual({ text: "Review this", attachments: back });
    // Los guardados con la cabecera de siempre se siguen separando igual.
    expect(splitMessage(formatMessage("Revisa", files))).toEqual({ text: "Revisa", attachments: back });
    expect(formatMessage("", files).startsWith("Archivo adjunto: main.rs\n")).toBe(true);
    // Lo que solo lo parece sigue siendo texto.
    for (const content of ["Attached file: nothing", "Attached file: \n```\nx\n```"]) {
      expect(splitMessage(content)).toEqual({ text: content, attachments: [] });
    }
    // El límite no depende del idioma.
    expect(attachmentsChars(files)).toBeGreaterThanOrEqual(formatMessage("", files, "en").length);
  });

  it("el contenido con comillas invertidas no rompe el bloque", () => {
    const tricky = "texto\n```\nfalso cierre\n````\nfin";
    const content = formatMessage("", [att("doc.md", tricky)]);
    expect(content.startsWith("Archivo adjunto: doc.md\n`````markdown\n")).toBe(true);
    expect(splitMessage(content)).toEqual({
      text: "",
      attachments: [{ name: "doc.md", content: tricky }],
    });
  });

  it("separar devuelve exactamente lo escrito y los archivos", () => {
    const files = [att("a.ts", "const a = 1;"), att("b.txt", "línea 1\n\nlínea 3")];
    const split = splitMessage(formatMessage("Hola\n\ncon dos párrafos", files));
    expect(split.text).toBe("Hola\n\ncon dos párrafos");
    expect(split.attachments).toEqual([
      { name: "a.ts", content: "const a = 1;" },
      { name: "b.txt", content: "línea 1\n\nlínea 3" },
    ]);
  });

  it("un mensaje normal, o uno que solo lo parece, se queda entero como texto", () => {
    for (const content of [
      "Hola",
      "Archivo adjunto: nada",
      "Archivo adjunto: x\n```\nsin cerrar",
      "Archivo adjunto: x\n```\nhola\n```\ny sigue texto",
      // Entre dos bloques solo cabe una línea en blanco: ni falta ni texto suelto.
      "Archivo adjunto: x\n```\nhola\n```\nArchivo adjunto: y\n```\nadiós\n```",
      "Archivo adjunto: x\n```\nhola\n```\ntexto suelto\nArchivo adjunto: y\n```\nadiós\n```",
    ]) {
      expect(splitMessage(content)).toEqual({ text: content, attachments: [] });
    }
  });

  it("el tamaño contado incluye el formato y los separadores", () => {
    const files = [att("a.txt", "abc"), att("b.txt", "de")];
    expect(attachmentsChars(files)).toBeGreaterThanOrEqual(formatMessage("", files).length);
    expect(formatMessage("", files).length).toBeGreaterThan(5);
  });
});

describe("soltar archivos fuera del chat", () => {
  function dragEvent(type: string): DragEvent {
    const event = new Event(type, { cancelable: true, bubbles: true }) as DragEvent;
    Object.defineProperty(event, "dataTransfer", { value: { dropEffect: "copy" } });
    return event;
  }

  it("impide que la ventana navegue al archivo si nadie lo gestionó", () => {
    const target = new EventTarget();
    const remove = installFileDropGuard(target as unknown as Window);
    const over = dragEvent("dragover");
    const drop = dragEvent("drop");
    target.dispatchEvent(over);
    target.dispatchEvent(drop);
    expect(over.defaultPrevented).toBe(true);
    expect(over.dataTransfer!.dropEffect).toBe("none");
    expect(drop.defaultPrevented).toBe(true);

    remove();
    const after = dragEvent("drop");
    target.dispatchEvent(after);
    expect(after.defaultPrevented).toBe(false);
  });

  it("no toca lo que ya gestionó el chat", () => {
    const target = new EventTarget();
    target.addEventListener("dragover", (event) => event.preventDefault());
    installFileDropGuard(target as unknown as Window);
    const over = dragEvent("dragover");
    target.dispatchEvent(over);
    expect(over.dataTransfer!.dropEffect).toBe("copy");
  });
});

describe("ventanas de la app: los archivos soltados llegan al WebView (decisión 94)", () => {
  const read = (relative: string) =>
    readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");

  it("la ventana principal no usa el gestor nativo de arrastre de Tauri", () => {
    const config = JSON.parse(read("../../../../src-tauri/tauri.conf.json")) as {
      app: { windows: { dragDropEnabled?: boolean }[] };
    };
    expect(config.app.windows).toHaveLength(1);
    expect(config.app.windows[0]!.dragDropEnabled).toBe(false);
  });

  it("la ventana experimental tampoco", () => {
    expect(read("../../../../src-tauri/src/experimental/mod.rs")).toContain(
      ".disable_drag_drop_handler()",
    );
  });
});
