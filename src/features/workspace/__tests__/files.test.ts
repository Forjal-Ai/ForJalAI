/** T13 — Lo que se cuenta de los archivos adjuntos y de lo que hace el modelo con ellos. */
import { describe, expect, it } from "vitest";
import { EN, ES } from "../../../i18n";
import type { StepDto } from "../../../lib/inference";
import { stepsSummary } from "../../coding/stepText";
import {
  fileSize,
  fileWarnings,
  fitWhole,
  isForRust,
  progressText,
  skippedReasons,
} from "../files";
import { fileStepLine } from "../fileSteps";
import { isSameRequest } from "../useQueuedSend";
import { EMPTY_DRAFT } from "../useDrafts";
import { attachment, documentFacts, sheetFacts } from "./fakeFiles";


describe("qué lee Rust", () => {
  it("los documentos, por su final; el texto y el código cortos van en el mensaje", () => {
    for (const name of ["a.pdf", "A.PDF", "x.docx", "x.doc", "v.xlsx", "v.xls", "v.csv", "p.pptx", "p.odp", "t.rtf", "z.zip"]) {
      expect(isForRust(name), name).toBe(true);
    }
    for (const name of ["main.rs", "notas.txt", "README", ".zip", "a.pdf.txt", "foto.png"]) {
      expect(isForRust(name), name).toBe(false);
    }
  });
});

describe("la ficha", () => {
  const size = (name: string, more: Parameters<typeof documentFacts>[1] = {}, i18n = ES) =>
    fileSize(attachment("a", name, { documents: [documentFacts(name, more)] }), i18n);

  it("dice cuánto tiene en palabras de quien lo adjunta", () => {
    expect(size("a.pdf")).toBe("3 páginas");
    expect(size("a.pdf", { parts: 1 })).toBe("1 página");
    expect(size("a.pdf", { parts: 1_200 }, EN)).toBe("1,200 pages");
    expect(size("p.pptx", { unit: "slide", parts: 12 })).toBe("12 diapositivas");
    // Los trozos en que lo divide ForJalAI no son nada para el usuario.
    expect(size("n.txt", { unit: "part", parts: 8 })).toBe("");
    const sheets = [
      { name: "Enero", rows: 40, columns: 3 },
      { name: "Febrero", rows: 1_200, columns: 3 },
    ];
    expect(size("v.xlsx", { unit: "part", parts: 0, tables: sheets.slice(1) })).toBe("1200 filas");
    expect(size("v.xlsx", { unit: "part", parts: 0, tables: sheets })).toBe("2 hojas, 1240 filas");
  });

  it("de un .zip, cuántos lleva; de uno cuya ficha se dañó, nada raro", () => {
    const inside = ["a.pdf", "b.xlsx"].map((name) => documentFacts(name));
    expect(fileSize(attachment("z", "z.zip", { documents: inside }, "zip"), ES)).toBe("2 archivos");
    expect(fileSize(attachment("z", "z.zip", { documents: inside.slice(1) }, "zip"), ES)).toBe(
      "1 archivo",
    );
    expect(fileSize(attachment("p", "p.pdf", { documents: [] }), ES)).toBe("0 archivos");
  });

  it("avisa de lo que hay que mirar antes de fiarse", () => {
    const fine = attachment("a", "a.pdf");
    expect(fileWarnings(fine, ES)).toEqual([]);
    const bad = attachment("a", "a.zip", {
      documents: [documentFacts("a.pdf", { scanned: 2, unread: 1 }), documentFacts("b.pdf", { cut: true, unread: 1 })],
      skipped: [{ name: "foto.png", why: "unknown" }],
    });
    expect(fileWarnings(bad, ES)).toEqual([
      "Leído de una imagen: puede haber alguna palabra o alguna cifra mal leída.",
      "En 2 páginas hay una imagen que no se ha podido leer.",
      "Es muy largo y falta el final.",
      "No se ha leído foto.png.",
    ]);
    // En la ventana, por qué no se ha leído cada uno.
    expect(fileWarnings(bad, ES, false)).toHaveLength(3);
    expect(skippedReasons(bad, ES)).toHaveLength(1);
    expect(skippedReasons(bad, ES)[0]).toContain("foto.png");
    const many = attachment("a", "a.zip", {
      skipped: Array.from({ length: 23 }, (_, at) => ({ name: `f${at}.png`, why: "unknown" })),
    });
    expect(fileWarnings(many, ES)).toEqual([
      "No se han leído 23 archivos: f0.png, f1.png, f2.png, f3.png, f4.png…",
    ]);
    expect(skippedReasons(many, ES)).toHaveLength(21);
    expect(skippedReasons(many, ES)[20]).toBe("Y otros 3 sin leer.");
  });

  it("mientras se lee dice por dónde va, si se sabe", () => {
    expect(progressText(null, ES)).toBe("Leyendo…");
    expect(progressText({ done: 0, total: 0 }, ES)).toBe("Leyendo…");
    expect(progressText({ done: 11, total: 112 }, ES)).toBe("Leyendo 12 de 112…");
    expect(progressText({ done: 112, total: 112 }, EN)).toBe("Reading 112 of 112…");
  });
});

describe("si no sabe buscar en ellos", () => {
  it("caben enteros los que caben en menos de la mitad de lo que lee", () => {
    const file = (letters: number) =>
      attachment("a", "a.pdf", { documents: [documentFacts("a.pdf", { letters })] });
    // 8.192 × 3 × 0,45 = 11.059 letras.
    expect(fitWhole([file(11_000)], 8_192)).toBe(true);
    expect(fitWhole([file(11_100)], 8_192)).toBe(false);
    expect(fitWhole([file(6_000), file(6_000)], 8_192)).toBe(false);
    expect(fitWhole([file(12_000)], 32_768)).toBe(true);
    // Un motor que no lo dice: se supone lo mismo que en Rust.
    expect(fitWhole([file(11_000)], null)).toBe(true);
    expect(fitWhole([file(12_000)], null)).toBe(false);
  });
});

describe("esperar para enviar", () => {
  it("vale que un archivo acabe de leerse; cualquier otro cambio, no", () => {
    const reading = { state: "reading", ticket: "l-1", name: "a.pdf" } as const;
    const ready = { state: "ready", ticket: "l-1", attachment: attachment("a", "a.pdf") } as const;
    const asked = { ...EMPTY_DRAFT, text: "¿qué dice?", files: [reading] };
    expect(isSameRequest(asked, { ...asked, files: [ready] })).toBe(true);
    // No se ha podido leer: se ha quitado.
    expect(isSameRequest(asked, { ...asked, files: [] })).toBe(false);
    expect(isSameRequest(asked, { ...asked, text: "¿qué dice" })).toBe(false);
    expect(isSameRequest(asked, { ...asked, files: [ready], notices: ["no"] })).toBe(false);
    expect(isSameRequest(asked, { ...asked, files: [ready, { ...reading, ticket: "l-2" }] })).toBe(false);
  });
});

const step = (more: Partial<StepDto>): StepDto =>
  ({
    position: 1,
    source: "document",
    tool: "buscar",
    target: "contrato.pdf",
    query: "fianza",
    firstLine: null,
    lastLine: null,
    total: 3,
    status: "done",
    error: null,
    cut: false,
    dropped: false,
    elapsedMs: 12,
    ...more,
  }) as StepDto;

describe("lo que hace el modelo con ellos", () => {
  const say = (more: Partial<StepDto>, i18n = ES) => fileStepLine(step(more), i18n);

  it("busca, y dice en cuántos sitios sale", () => {
    expect(say({}).text).toBe("Ha buscado «fianza» en contrato.pdf · sale en 3 sitios");
    expect(say({ total: 1 }).text).toBe("Ha buscado «fianza» en contrato.pdf · sale en 1 sitio");
    expect(say({ total: 0, target: null }).text).toBe("Ha buscado «fianza» en los archivos · no sale");
    expect(say({ status: "running", total: null }).text).toBe("Buscando «fianza» en contrato.pdf");
    expect(say({}, EN).text).toBe("Searched for “fianza” in contrato.pdf · found in 3 places");
  });

  it("lee, y dice qué: páginas, diapositivas o partes", () => {
    const read = { tool: "leer_paginas", firstLine: 4, lastLine: 6, total: 98 };
    expect(say({ ...read, query: "page" }).text).toBe("Ha leído contrato.pdf, páginas 4 a 6");
    expect(say({ ...read, query: "page", lastLine: 4 }).text).toBe(
      "Ha leído la página 4 de contrato.pdf",
    );
    expect(say({ ...read, query: "slide", target: "p.pptx" }).text).toBe(
      "Ha leído p.pptx, diapositivas 4 a 6",
    );
    expect(say({ ...read, query: null, lastLine: 4 }).text).toBe("Ha leído la parte 4 de contrato.pdf");
    expect(say({ ...read, query: "page", status: "running", firstLine: null, lastLine: null }).text).toBe(
      "Leyendo contrato.pdf",
    );
  });

  it("hace cuentas; y si algo sale mal, por qué", () => {
    const sum = { tool: "consultar_tabla", target: null, query: "SELECT sum(importe) FROM ventas" };
    expect(say(sum)).toEqual({ text: "Ha hecho una cuenta en la tabla", problem: null });
    for (const [error, problem] of [
      ["badQuery", "no estaba bien escrita"],
      ["tooSlow", "era demasiado pesada"],
      ["notFound", "no hay ningún archivo con ese nombre"],
      ["badArguments", "lo ha pedido mal"],
      ["stopped", "detenido"],
      ["otro", "no se ha podido"],
    ] as const) {
      expect(say({ ...sum, status: "failed", error }).problem, error).toBe(problem);
    }
    expect(say({ ...sum, status: "cancelled" }).problem).toBe("detenido");
  });

  it("al acabar, una línea", () => {
    const read = step({ tool: "leer_paginas", query: "page", firstLine: 1, lastLine: 1 });
    const sum = step({ tool: "consultar_tabla", target: null, query: "SELECT 1" });
    const say = (steps: StepDto[], i18n = ES) => stepsSummary(steps, null, i18n);
    expect(say([step({}), read])).toBe("Ha mirado contrato.pdf en 2 pasos");
    expect(say([step({ target: null }), step({ target: null })])).toBe("Ha mirado los archivos en 2 pasos");
    expect(say([step({}), step({ target: "otro.pdf" })])).toBe("Ha mirado los archivos en 2 pasos");
    expect(say([sum])).toBe("Ha hecho 1 cuenta");
    expect(say([step({}), sum, sum])).toBe("Ha mirado contrato.pdf en 1 paso · Ha hecho 2 cuentas");
    expect(say([step({}), sum], EN)).toBe("Looked at contrato.pdf in 1 step · Did 1 sum");
    // Si la cuenta falló, al menos que se vea que hubo un paso.
    expect(say([step({ ...sum, status: "failed", error: "badQuery" })])).toBe("Ha dado 1 paso");
    // En un proyecto, sus archivos se cuentan aparte.
    const file = step({ source: "project", tool: "read_lines", target: "src/a.ts", firstLine: 1, lastLine: 9 });
    expect(say([read, file])).toBe("Ha mirado contrato.pdf en 1 paso · Ha mirado 1 archivo en 1 paso");
  });
});

it("las hojas del doble se cuentan como las de verdad", () => {
  expect(fileSize(attachment("v", "v.xlsx", { documents: [sheetFacts("v.xlsx", 1_200)] }), ES)).toBe(
    "1200 filas",
  );
});
