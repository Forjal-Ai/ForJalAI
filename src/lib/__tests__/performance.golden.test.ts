/**
 * T6, fase 4: contrato 4.4 con la salida REAL de Rust (golden de
 * `performance/tests.rs`: un informe con de todo y uno sin respuestas), y las
 * cifras tal como se escriben.
 */
import { describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "./fixtures/performance_report.golden.json";
import { EN, ES } from "../../i18n";
import {
  discarded,
  formatElapsed,
  isPerformanceReport,
  performanceExportCsv,
  performanceReport,
  speedFigure,
  type PerformanceReportDto,
} from "../performance";

const report = () => structuredClone(golden[0]) as unknown as PerformanceReportDto;

describe("contrato 4.4", () => {
  it("los dos informes reales lo cumplen", async () => {
    expect(golden).toHaveLength(2);
    for (const sample of golden) expect(isPerformanceReport(sample)).toBe(true);
    invokeMock.mockResolvedValueOnce(golden[1]);
    expect((await performanceReport()).models).toEqual([]);
  });

  it.each<[string, (report: PerformanceReportDto) => void]>([
    ["cifra sin respuestas que la den", (r) => void (r.models[0]!.counted = 0)],
    ["respuestas usadas sin cifra", (r) => void (r.models[0]!.tokensPerSecond = null)],
    ["más usadas que respuestas", (r) => void (r.models[0]!.counted = 99)],
    ["suficientes sin llegar al mínimo", (r) => void (r.models[1]!.enough = true)],
    ["un perfil que no cuadra", (r) => void (r.models[0]!.profiles[2]!.enough = true)],
    ["un motor desconocido", (r) => void ((r.models[0] as { engine: string }).engine = "ollama")],
    ["una velocidad infinita", (r) => void (r.conversations[0]!.tokensPerSecond = Infinity)],
    ["una conversación que no dice sus modelos", (r) => void delete (r.conversations[0] as { models?: unknown }).models],
    ["una duración negativa", (r) => void (r.conversations[0]!.durationMs = -1)],
    ["más medidas que completas", (r) => void (r.summary.measured = 99)],
    ["sin regla", (r) => void ((r as { rule: unknown }).rule = null)],
  ])("se rechaza: %s", async (_, spoil) => {
    const spoiled = report();
    spoil(spoiled);
    expect(isPerformanceReport(spoiled)).toBe(false);
    invokeMock.mockResolvedValueOnce(spoiled);
    await expect(performanceReport()).rejects.toThrow(ES.t.contract.shape.performanceReport);
  });
});

describe("exportar", () => {
  // Los mismos campos que lee Rust (`request` en `performance/tests.rs`).
  const COLUMNS = ["answers", "date", "failed", "model", "seconds", "speed", "title", "tokens"];

  it.each([
    [ES, "forjalai-rendimiento-2026-01-05.csv"],
    [EN, "forjalai-performance-2026-01-05.csv"],
  ])("manda idioma, rótulos y nombre propuesto", async (i18n, fileName) => {
    invokeMock.mockResolvedValueOnce({ path: "D:\\x.csv", conversations: 3 });
    const saved = await performanceExportCsv(i18n, new Date(2026, 0, 5, 9));
    expect(saved).toEqual({ path: "D:\\x.csv", conversations: 3 });
    const [command, { request }] = invokeMock.mock.lastCall as [string, { request: Record<string, object> }];
    expect(command).toBe("performance_export_csv");
    expect(Object.keys(request).sort()).toEqual(["columns", "dialogTitle", "fileName", "fileType", "language"]);
    expect(request.language).toBe(i18n.language);
    expect(request.fileName).toBe(fileName);
    expect(Object.keys(request.columns!).sort()).toEqual(COLUMNS);
  });

  it("cancelar no es un error; una forma rara, sí", async () => {
    invokeMock.mockResolvedValueOnce(null);
    expect(await performanceExportCsv(ES)).toBeNull();
    invokeMock.mockResolvedValueOnce({ path: 3 });
    await expect(performanceExportCsv(ES)).rejects.toThrow(ES.t.contract.shape.performanceCsv);
  });
});

describe("cifras", () => {
  it("velocidad: entera en Sencillo y con su decimal en Avanzado", () => {
    expect(speedFigure(66.6, true)).toBe("67");
    expect(speedFigure(66.6, false)).toBe("66,6");
    expect(speedFigure(66.6, false, "en")).toBe("66.6");
  });

  it("tiempos cortos, largos y en el cambio de minuto", () => {
    expect([40, 400, 13_600, 59_900, 59_960, 340_000].map((ms) => formatElapsed(ms))).toEqual([
      "0,04 s", "0,4 s", "13,6 s", "59,9 s", "1 min 0 s", "5 min 40 s",
    ]);
    expect(formatElapsed(13_600, EN)).toBe("13.6 s");
  });

  it("con la ventana llena, lo que sobra es antiguo y no descartado", () => {
    const group = { tokensPerSecond: 10, enough: true };
    expect(discarded({ ...group, answers: 9, counted: 7 }, 20)).toBe(2);
    expect(discarded({ ...group, answers: 31, counted: 20 }, 20)).toBe(0);
  });
});
