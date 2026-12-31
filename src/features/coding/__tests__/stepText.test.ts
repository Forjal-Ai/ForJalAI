/** Lo que se dice de cada paso, y lo que se acepta como tal (T8, fase 2). */
import { describe, expect, it } from "vitest";
import { EN, ES } from "../../../i18n";
import { isInferenceEvent, type StepDto } from "../../../lib/inference";
import { isConversationWithMessagesDto } from "../../../lib/storage";
import type { ChangeDto } from "../../../lib/changes";
import { diffRows, languageOf } from "../diffRows";
import { fileKey, fileMarks, isUntested, readFiles, stepLine, stepsSummary } from "../stepText";

const step = (more: Partial<StepDto> = {}): StepDto => ({
  position: 1,
  source: "project",
  tool: "read_lines",
  target: "src/a.ts",
  query: null,
  status: "done",
  error: null,
  firstLine: 1,
  lastLine: 1_200,
  total: 1_200,
  cut: false,
  dropped: false,
  elapsedMs: 4,
  ...more,
});
const say = (more: Partial<StepDto>, i18n = ES) => stepLine(step(more), i18n);

describe("un paso, en palabras", () => {
  it("dice qué, dónde y cuánto, con las cifras del idioma", () => {
    expect(say({}).text).toBe("Ha leído src/a.ts, líneas 1 a 1200");
    expect(say({ lastLine: 1 }).text).toBe("Ha leído src/a.ts, línea 1");
    expect(say({ tool: "list_files", target: null, total: 1 }).text).toBe(
      "Ha mirado qué hay en el proyecto · 1 archivo",
    );
    expect(say({ tool: "list_files", target: ".", total: 716 }).text).toBe(
      "Ha mirado qué hay en el proyecto · 716 archivos",
    );
    expect(say({ tool: "search_text", target: "src", query: "x", total: 0 }).text).toBe(
      "Ha buscado «x» · nada en src",
    );
    expect(say({ tool: "search_text", target: null, query: "x", total: 4_151 }, EN).text).toBe(
      "Searched for “x” · 4,151 results",
    );
  });

  it("si no ha podido dice por qué, y no da cifras que no hay", () => {
    expect(say({ status: "failed", error: "outside" })).toEqual({
      text: "Leyendo src/a.ts",
      problem: "lleva fuera del proyecto: no se ha leído",
    });
    expect(say({ status: "failed", error: "algo-nuevo" }).problem).toBe("no se ha podido");
    expect(say({ status: "failed", error: "noReader" }).problem).toMatch(/^es una imagen, y a este Windows/);
    expect(say({ status: "cancelled" }).problem).toBe("detenido");
    expect(say({ tool: "borrar_todo", status: "failed", error: "unknownTool" })).toEqual({
      text: "Ha pedido «borrar_todo»",
      problem: "eso no existe",
    });
  });
});

describe("lo que propone y se queda sin probar (T10, fase 1)", () => {
  const change = (more: Partial<StepDto> = {}) => step({ tool: "propose_change", ...more });
  const run = (more: Partial<StepDto> = {}) =>
    step({ source: "run", tool: "run_command", target: null, query: "npm test", total: 0, ...more });
  const refused = { status: "failed", total: null } as const;

  it("si quiso probarlo y no pudo, o cambió algo después", () => {
    expect(isUntested([change(), run({ ...refused, error: "noPackage" })])).toBe(true);
    expect(isUntested([run(), change(), run({ ...refused, error: "denied" })])).toBe(true);
    expect(isUntested([change(), run(), step({ tool: "propose_file" })])).toBe(true);
    // Le faltaba un paquete: no ha probado nada.
    expect(isUntested([change(), run({ total: 2 ** 40 + 2 })])).toBe(true);
  });

  it("si lo probó, vaya bien o mal, o no iba a ejecutar nada, no", () => {
    expect(isUntested([change(), run()])).toBe(false);
    expect(isUntested([change(), run({ total: 1 }), step()])).toBe(false);
    // Un cambio que no llegó a proponerse no cambia nada.
    expect(isUntested([change(), run(), change({ ...refused, error: "nowhere" })])).toBe(false);
    expect(isUntested([change()])).toBe(false);
  });
});

describe("el resumen", () => {
  it("cuenta cada archivo una vez, y solo los que ha leído", () => {
    const steps = [
      step(),
      step({ position: 2, target: ".\\SRC\\A.ts" }),
      step({ position: 3, target: ".env", status: "failed", error: "hidden" }),
      step({ position: 4, tool: "search_text", query: "x", dropped: true }),
    ];
    expect([...readFiles(steps)]).toEqual(["src/a.ts"]);
    expect(stepsSummary(steps, "8 s", ES)).toBe(
      "Ha mirado 1 archivo en 4 pasos · 8 s · 1 ya no lo tiene delante",
    );
    expect(stepsSummary([step({ tool: "list_files" })], null, ES)).toBe("Ha dado 1 paso");
    expect(fileKey("./Src/A.ts")).toBe("src/a.ts");
  });
});

describe("lo que se acepta de Rust", () => {
  const event = (value: unknown) => ({ type: "step", requestId: "r", index: 1, step: value });
  it("un paso entero, y nada a medias", () => {
    expect(isInferenceEvent(event(step()))).toBe(true);
    for (const wrong of [
      null,
      {},
      { ...step(), status: "otra" },
      { ...step(), position: "1" },
      { ...step(), cut: undefined },
      { ...step(), firstLine: 1.5 },
    ]) {
      expect(isInferenceEvent(event(wrong)), JSON.stringify(wrong)).toBe(false);
    }
    expect(isInferenceEvent({ type: "reading", requestId: "r", index: 2, processed: 1, total: 9 })).toBe(true);
    expect(isInferenceEvent({ type: "reading", requestId: "r", index: 2, processed: "1", total: 9 })).toBe(false);
  });

  it("una conversación con pasos mal guardados no se admite", () => {
    const base = {
      id: "c", title: "t", systemPrompt: null, profileId: null, modelId: null,
      createdAtMs: 1, updatedAtMs: 1, messages: [],
    };
    expect(isConversationWithMessagesDto({ ...base, steps: { m: [step()] } })).toBe(true);
    expect(isConversationWithMessagesDto({ ...base, steps: { m: [{ tool: "x" }] } })).toBe(false);
  });
});

const change = (more: Partial<ChangeDto> = {}): ChangeDto => ({
  position: 1,
  path: "src/a.ts",
  state: "proposed",
  creates: false,
  added: 1,
  removed: 1,
  hunks: [],
  result: "r",
  moved: false,
  ...more,
});

describe("lo que propone", () => {
  it("se dice sin repetir lo que ya enseña su tarjeta", () => {
    expect(say({ tool: "propose_change", status: "running" }).text).toBe(
      "Proponiendo un cambio en src/a.ts",
    );
    expect(say({ tool: "propose_change" }).text).toBe("Ha propuesto cambiar src/a.ts");
    expect(say({ tool: "propose_file" }).text).toBe("Ha propuesto crear src/a.ts");
    expect(say({ tool: "propose_file" }, EN).text).toBe("Suggested creating src/a.ts");
    const failed = say({ tool: "propose_change", status: "failed", error: "nowhere" });
    expect(failed).toEqual({
      text: "Proponiendo un cambio en src/a.ts",
      problem: "el texto que quería cambiar no está así en el archivo",
    });
  });

  it("marca cada archivo una vez, y de lo propuesto vale lo último", () => {
    const marks = fileMarks([
      { steps: [step()], changes: [change({ state: "applied" }), change({ path: "b.ts" })] },
      { steps: undefined, changes: [change({ path: "SRC/A.ts" })] },
      { steps: [step({ target: "b.ts" })], changes: undefined },
      { steps: undefined, changes: [change({ path: "c.ts", state: "rejected" })] },
    ]);
    expect([...marks]).toEqual([
      ["src/a.ts", { read: true, change: "proposed" }],
      ["b.ts", { read: true, change: "proposed" }],
      ["c.ts", { read: false, change: null }],
    ]);
  });

  it("un evento con un cambio mal hecho no se acepta", () => {
    const event = (one: unknown) =>
      isInferenceEvent({ type: "change", requestId: "r", index: 1, change: one });
    expect(event(change())).toBe(true);
    const wrong: unknown[] = [
      null,
      { ...change(), state: "otro" },
      { ...change(), added: "1" },
      { ...change(), hunks: [{ oldStart: 1, newStart: 1, lines: ["sin marca"] }] },
    ];
    for (const one of wrong) expect(event(one)).toBe(false);
  });
});

describe("las filas de un cambio", () => {
  it("llevan sus dos números, y entre dos trozos hay un hueco", () => {
    const rows = diffRows({
      hunks: [
        { oldStart: 3, newStart: 3, lines: [" a", "-b", "+c", "+d"] },
        { oldStart: 20, newStart: 21, lines: ["-z"] },
      ],
    });
    expect(rows.map(({ kind, before, after }) => [kind, before, after])).toEqual([
      ["same", 3, 3],
      ["out", 4, null],
      ["in", null, 4],
      ["in", null, 5],
      ["gap", null, null],
      ["out", 20, null],
    ]);
  });

  it("solo marca los espacios si es lo único que cambia", () => {
    const spaces = (lines: string[]) =>
      diffRows({ hunks: [{ oldStart: 1, newStart: 1, lines }] }).map((row) => row.spaces);
    expect(spaces(["-a ", "+a"])).toEqual([true, true]);
    expect(spaces(["-a", "+b"])).toEqual([false, false]);
    expect(spaces(["-a", "- b", "+a", "+b"])).toEqual([false, true, false, true]);
    expect(spaces(["-a", " x", "+a "])).toEqual([false, false, false]);
  });

  it("el lenguaje sale de la extensión", () => {
    expect(["a.ts", "x/b.mjs", "c.HTML", "Makefile", ".gitignore"].map(languageOf)).toEqual([
      "ts",
      "js",
      "html",
      null,
      "gitignore",
    ]);
  });
});
