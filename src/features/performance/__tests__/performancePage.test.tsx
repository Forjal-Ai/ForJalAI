/**
 * Rendimiento (T6, fase 4): cada cifra sale del informe de Rust; sin
 * respuestas, un estado vacío que lleva al chat; lo que no llega al mínimo no
 * tiene barra; el CSV avisa de los títulos antes de abrir el diálogo.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "../../../lib/__tests__/fixtures/performance_report.golden.json";
import { EN, ES } from "../../../i18n";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import type { PerformanceReportDto } from "../../../lib/performance";
import { PreferencesProvider } from "../../../lib/preferences";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { CHAT_JARGON, CHAT_JARGON_EN } from "../../workspace/plainText";
import { FIRST_ROWS } from "../ConversationsCard";
import { PerformancePage } from "../PerformancePage";
import { SpeedTestProvider } from "../SpeedTestProvider";

const [FULL, EMPTY] = golden as unknown as [PerformanceReportDto, PerformanceReportDto];
const navigate = vi.fn();
const SPEED_TEST: Record<string, unknown> = {
  supervisor_status: supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null }),
  llama_profiles_list: [],
  speed_test_status: { running: null, last: null },
  speed_test_results: [],
};
let report: () => Promise<unknown>;
let exported: () => Promise<unknown>;

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

beforeEach(() => {
  localStorage.clear();
  navigate.mockReset();
  report = async () => FULL;
  exported = async () => null;
  invokeMock.mockReset();
  invokeMock.mockImplementation((command: string) => {
    if (command === "performance_report") return report();
    if (command === "performance_export_csv") return exported();
    // La prueba de velocidad va en la misma página (`speedTestCard.test.tsx`).
    if (command in SPEED_TEST) return Promise.resolve(SPEED_TEST[command]);
    throw new Error(`comando inesperado: ${command}`);
  });
});
afterEach(cleanup);

function mount(userMode: "simple" | "advanced", language: "es" | "en" = "es"): void {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language }),
  );
  render(
    <PreferencesProvider>
      <I18nProvider>
        <SupervisorStatusProvider>
          <SpeedTestProvider>
            <PerformancePage navigate={navigate} />
          </SpeedTestProvider>
        </SupervisorStatusProvider>
      </I18nProvider>
    </PreferencesProvider>,
  );
}
const model = (name: string) => screen.findByRole("listitem", { name });
const bars = () => [...document.querySelectorAll(".law-perf__bar rect")].map((bar) => bar.getAttribute("width"));
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command);

describe("sin respuestas", () => {
  it("lleva al chat, sin ninguna cifra ni barra", async () => {
    report = async () => EMPTY;
    mount("simple");
    await screen.findByText("Todavía no hay nada que medir");
    expect(bars()).toEqual([]);
    expect(screen.queryByRole("table")).toBeNull();
    expect(screen.queryByText("Resumen")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Ir al chat" }));
    expect(navigate).toHaveBeenCalledWith("playground");
  });

  it("si todas fallaron, se cuentan los fallos y se dice que no hay velocidad", async () => {
    report = async () => ({
      ...EMPTY,
      summary: { ...EMPTY.summary, failed: 5 },
      conversations: [{ ...FULL.conversations[0]!, answers: 0, failed: 5, completionTokens: null, tokensPerSecond: null, durationMs: null }],
    });
    mount("simple");
    await screen.findByText("Todavía no hay respuestas completas.");
    expect(screen.getByText("0 (5 con error)")).toBeTruthy();
    expect(screen.getAllByText("sin dato").length).toBeGreaterThanOrEqual(3);
    expect(bars()).toEqual([]);
  });
});

describe("con respuestas", () => {
  it("resumen", async () => {
    mount("simple");
    const figures = await waitFor(() => {
      const found = [...document.querySelectorAll(".law-perf__figure")];
      expect(found).toHaveLength(3);
      return found.map((figure) => figure.textContent);
    });
    expect(figures[0]).toContain("Respuestas medidas13de 13 completas");
    expect(figures[1]).toContain("Lectura de la pregunta0,4 s");
    // D5: se dice que no es la espera hasta la primera palabra.
    expect(figures[1]).toContain("No es la espera hasta la primera palabra");
    expect(figures[2]).toContain("Con error2");
    expect(figures[2]).toContain("detuviste 1.");
  });

  it("dice cuántas no cuentan por ser de otro equipo (T11)", async () => {
    mount("simple");
    const note = "No cuentan las 4 respuestas de cuando ForJalAI estaba en otro equipo";
    expect((await screen.findByText(new RegExp(note))).textContent).toContain("otra tarjeta");
  });

  it("la cifra del modelo es la de Rust, y debajo la de cada perfil", async () => {
    mount("advanced");
    const gpt = await model("gpt-oss 20B MXFP4");
    const text = gpt.textContent ?? "";
    expect(text).toContain("llama.cpp");
    expect(text).toContain("58 tokens por segundocalculada con 7 de 9 respuestas");
    expect(text).toContain("2 respuestas no sirven para calcularla");
    const rows = within(gpt).getAllByRole("listitem").map((row) => row.textContent);
    expect(rows).toEqual([
      "gpt-oss en la tarjeta60 tokens por segundocalculada con 3 de 5 respuestas",
      "gpt-oss con una capa31 tokens por segundocalculada con 3 de 3 respuestas",
      "Perfil borrado (llama_borrado)61 tokens por segundo, sin contar todavía: 1 de 3 respuestas",
    ]);
    expect(screen.getByText(/su cifra mezcla sus versiones/)).toBeTruthy();
  });

  it("dos perfiles con el mismo nombre se distinguen por su identificador", async () => {
    // Caso real: ForJalAI llama igual a dos perfiles del mismo modelo.
    const same = structuredClone(FULL);
    same.models[0]!.profiles[1]!.name = same.models[0]!.profiles[0]!.name;
    report = async () => same;
    mount("simple");
    const rows = within(await model("gpt-oss 20B")).getAllByRole("listitem");
    expect(rows[0]!.textContent).toContain("gpt-oss en la tarjeta (llama_gpt)");
    expect(rows[1]!.textContent).toContain("gpt-oss en la tarjeta (llama_gpt-2)");
    expect(rows[2]!.textContent).toContain("Una configuración que ya no existe");
  });

  it("barras en la misma escala, solo con respuestas suficientes", async () => {
    mount("advanced");
    await model("gpt-oss 20B MXFP4");
    // Modelo (58) y sus dos perfiles con mínimo (60, la mayor, y 31).
    expect(bars().map((width) => Math.round(parseFloat(width!)))).toEqual([97, 100, 52]);
  });

  it("sin llegar al mínimo: Sencillo dice cuántas faltan y no da la cifra", async () => {
    mount("simple");
    const inkling = await model("Inkling 2 Mini");
    expect(inkling.textContent).toContain("Faltan 2 respuestas más");
    expect(inkling.textContent).not.toContain("80");
  });

  it("los no reconocidos van aparte, con el nombre que da el motor", async () => {
    mount("simple");
    const others = await screen.findByRole("region", { name: "Otros modelos" });
    expect(within(others).getByRole("listitem", { name: "mi-modelo" })).toBeTruthy();
    expect(within(others).getByRole("listitem", { name: "Modelo sin identificar" })).toBeTruthy();
    expect(within(others).queryByText("gpt-oss 20B")).toBeNull();
    // Y solo ahí: no se repiten entre los del catálogo.
    expect(screen.getAllByRole("listitem", { name: "mi-modelo" })).toHaveLength(1);
  });

});

describe("conversaciones", () => {
  it("lo que no se guardó dice «sin dato», nunca un cero", async () => {
    mount("advanced");
    const table = await screen.findByRole("table");
    const cells = within(table)
      .getAllByRole("row")
      .slice(1)
      .map((row) => within(row).getAllByRole("cell").map((cell) => cell.textContent));
    // Sin la fecha, que va en la hora del equipo de la prueba.
    expect(cells.map(([title, models, , ...rest]) => [title, models, ...rest])).toEqual([
      ["Otros modelos", "mi-modelo, Inkling 2 Mini GSQ-RCO-IQ3_S", "4", "800", "46", "13,6 s"],
      ['=HYPERLINK("http://ejemplo")', "gpt-oss 20B MXFP4", "3 (2 con error)", "sin dato", "61", "10,2 s"],
      ["Resume este texto", "gpt-oss 20B MXFP4", "6", "1200", "45,5", "20,4 s"],
    ]);
    expect(cells[0]![2]).toMatch(/^\d\d\/\d\d\/2026, \d\d:\d\d$/);
    expect(screen.getByText(/no se suma a medias/)).toBeTruthy();
  });

  it("dice qué modelo contestó: en Sencillo sin la versión, y si no se guardó, «sin dato»", async () => {
    const [first] = FULL.conversations;
    const version = (label: string) => ({ name: "gpt-oss 20B", label });
    report = async () => ({
      ...FULL,
      conversations: [
        ...FULL.conversations,
        { ...first!, id: "dos", models: [version("gpt-oss 20B MXFP4"), version("gpt-oss 20B Q4_K_M")] },
        { ...first!, id: "antigua", models: [] },
      ],
    });
    mount("simple");
    const table = await screen.findByRole("table");
    expect(within(table).getAllByRole("columnheader").map((cell) => cell.textContent)).toEqual([
      "Título",
      "Modelo",
      "Fecha",
      "Respuestas",
      "Tokens por segundo",
      "Duración",
    ]);
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows.map((row) => within(row).getAllByRole("cell")[1]!.textContent)).toEqual([
      "mi-modelo, Inkling 2 Mini",
      "gpt-oss 20B",
      "gpt-oss 20B",
      "gpt-oss 20B",
      "sin dato",
    ]);
  });

  it("enseña las primeras y el resto al pedirlo", async () => {
    const many = Array.from({ length: FIRST_ROWS + 5 }, (_, i) => ({ ...FULL.conversations[0]!, id: `c${i}` }));
    report = async () => ({ ...FULL, conversations: many });
    mount("simple");
    const count = async () => within(await screen.findByRole("table")).getAllByRole("row").length - 1;
    expect(await count()).toBe(FIRST_ROWS);
    fireEvent.click(screen.getByRole("button", { name: `Ver las ${FIRST_ROWS + 5}` }));
    expect(await count()).toBe(FIRST_ROWS + 5);
  });
});

describe("exportar CSV", () => {
  const ask = async () => {
    mount("simple");
    fireEvent.click(await screen.findByRole("button", { name: "Exportar CSV…" }));
    return screen.getByRole("region", { name: "Antes de guardar" });
  };

  it("avisa de los títulos y no abre nada hasta que se confirma", async () => {
    const notice = await ask();
    expect(notice.textContent).toContain("cada título sale de tu primera pregunta");
    expect(calls("performance_export_csv")).toHaveLength(0);
    fireEvent.click(within(notice).getByRole("button", { name: "Cancelar" }));
    expect(screen.queryByRole("region", { name: "Antes de guardar" })).toBeNull();
    expect(calls("performance_export_csv")).toHaveLength(0);
  });

  it("guardado: dice cuántas y dónde", async () => {
    exported = async () => ({ path: "D:\\cifras.csv", conversations: 3 });
    fireEvent.click(within(await ask()).getByRole("button", { name: "Elegir dónde guardarlo…" }));
    expect((await screen.findByRole("status")).textContent).toBe("Guardadas 3 conversaciones en D:\\cifras.csv");
    expect(calls("performance_export_csv")).toHaveLength(1);
  });

  it("cancelar el diálogo no dice que se guardó", async () => {
    fireEvent.click(within(await ask()).getByRole("button", { name: "Elegir dónde guardarlo…" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Antes de guardar" })).toBeNull());
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("un fallo al escribir se dice, y las cifras siguen ahí", async () => {
    exported = () => Promise.reject({ code: "performance.error.write", params: { error: "Acceso denegado" } });
    fireEvent.click(within(await ask()).getByRole("button", { name: "Elegir dónde guardarlo…" }));
    expect((await screen.findByRole("alert")).textContent).toBe("No se ha podido guardar el archivo: Acceso denegado");
    expect(screen.getByRole("table")).toBeTruthy();
  });
});

describe("lectura", () => {
  it("un fallo no se confunde con «sin respuestas», y se puede reintentar", async () => {
    report = () => Promise.reject({ code: "performance.error.storage", params: { code: "storageUnavailable" } });
    mount("simple");
    expect((await screen.findByRole("alert")).textContent).toContain("No se han podido leer las conversaciones guardadas");
    expect(screen.queryByText("Todavía no hay nada que medir")).toBeNull();
    report = async () => FULL;
    fireEvent.click(screen.getByRole("button", { name: "Volver a intentarlo" }));
    expect(await screen.findByText("Resumen")).toBeTruthy();
  });

  it("solo pide el informe: ningún comando de conversaciones", async () => {
    mount("advanced");
    await screen.findByText("Resumen");
    fireEvent.click(screen.getByRole("button", { name: "Actualizar" }));
    await waitFor(() => expect(calls("performance_report")).toHaveLength(2));
    const others = invokeMock.mock.calls.map(([command]) => command as string).filter((command) => !(command in SPEED_TEST));
    expect(others.every((command) => command === "performance_report")).toBe(true);
  });
});

/* ─────────────── Textos ─────────────── */

/** «Token» se explica en la propia página, como en «Empezar»: es la única
 *  palabra de la lista del chat que se admite aquí. */
const withoutToken = (text: string) => text.replace(/tokens?/gi, "");
/** Solo se ven en Avanzado. */
const ADVANCED_ONLY = new Set(["byProfile", "profileGone", "profileUnknown", "mixedProfile"]);

function zoneTexts(zone: object): [string, string][] {
  return Object.entries(zone)
    .filter(([key]) => !ADVANCED_ONLY.has(key))
    .flatMap(([key, value]): [string, string][] => {
      if (typeof value === "string") return [[key, value]];
      if (typeof value === "function") {
        return [[key, String((value as (...xs: unknown[]) => unknown)("X", "7", "7"))]];
      }
      return zoneTexts(value as object);
    });
}

describe("textos", () => {
  it("la zona no usa jerga en Sencillo, en español ni en inglés", () => {
    const es = zoneTexts(ES.t.performance);
    expect(es.length).toBeGreaterThan(50);
    for (const [key, text] of es) {
      expect(T2_SIMPLE_JARGON.exec(text), key).toBeNull();
      expect(CHAT_JARGON.exec(withoutToken(text)), key).toBeNull();
    }
    for (const [key, text] of zoneTexts(EN.t.performance)) {
      expect(CHAT_JARGON_EN.exec(withoutToken(text)), key).toBeNull();
    }
  });

  it.each(["es", "en"] as const)("lo que se ve en Sencillo (%s)", async (language) => {
    mount("simple", language);
    await model("gpt-oss 20B");
    const text = document.body.textContent ?? "";
    expect(text).toContain(language === "es" ? "un token es un trozo de palabra" : "a token is a piece of a word");
    for (const jargon of language === "es" ? [T2_SIMPLE_JARGON, CHAT_JARGON] : [CHAT_JARGON_EN]) {
      expect(jargon.exec(withoutToken(text))).toBeNull();
    }
  });

  it.each(["simple", "advanced"] as const)("en inglés no queda español (%s)", async (mode) => {
    mount(mode, "en");
    await screen.findByText("Summary");
    fireEvent.click(screen.getByRole("button", { name: "Export CSV…" }));
    expect(spanishBits(frontText(FULL))).toEqual([]);
  });
});
