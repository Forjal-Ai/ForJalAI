/**
 * T6, fase 3: contratos de Sistema con la salida REAL de Rust (golden de
 * `system/live/tests.rs` y `system/report/tests.rs`).
 *
 * - 4.2 datos en vivo: cada cifra trae su valor o el motivo, nunca los dos ni
 *   ninguno; sin tarjetas, el motivo.
 * - 4.3 informe para soporte: secciones con título y líneas, todas con su
 *   texto en los dos idiomas (ningún código a la vista).
 */
import { describe, expect, it } from "vitest";
import liveGolden from "./fixtures/system_live_get.golden.json";
import reportGolden from "./fixtures/support_report_get.golden.json";
import { EN, ES } from "../../i18n";
import { spanishBits } from "../../i18n/__tests__/englishKit";
import { isReading, isSystemLive, type SystemLiveDto } from "../systemLive";
import { isSupportReport, supportReportText, type SupportReportDto } from "../supportReport";
import { uiText, type UiTextDto } from "../uiText";

const clone = <T>(value: T): T => structuredClone(value);
const REASON = { code: "live.reason.firstReading", params: {} };

/** Los códigos de todos los textos con código de un DTO. */
function codes(value: unknown): string[] {
  if (Array.isArray(value)) return value.flatMap(codes);
  if (value === null || typeof value !== "object") return [];
  const record = value as Record<string, unknown>;
  const own = typeof record.code === "string" && "params" in record ? [record.code] : [];
  return [...own, ...Object.values(record).flatMap(codes)];
}

describe("datos en vivo (contrato 4.2)", () => {
  it("las dos lecturas reales cumplen el contrato", () => {
    for (const live of liveGolden) expect(isSystemLive(live)).toBe(true);
  });

  it("una cifra es valor o motivo: ni los dos, ni ninguno, ni negativa, ni infinita", () => {
    expect(isReading({ value: 3, reason: null })).toBe(true);
    expect(isReading({ value: 0, reason: null })).toBe(true);
    expect(isReading({ value: null, reason: REASON })).toBe(true);
    expect(isReading({ value: null, reason: null })).toBe(false);
    expect(isReading({ value: 3, reason: REASON })).toBe(false);
    expect(isReading({ value: -1, reason: null })).toBe(false);
    expect(isReading({ value: Number.POSITIVE_INFINITY, reason: null })).toBe(false);
    expect(isReading({ value: "3", reason: null })).toBe(false);
    expect(isReading({ value: null, reason: "sin código" })).toBe(false);
  });

  it.each<[string, (live: SystemLiveDto) => void]>([
    ["sin tarjetas y sin motivo", (live) => {
      live.gpus = [];
      live.gpusReason = null;
    }],
    ["una tarjeta sin cifra de memoria", (live) => {
      (live.gpus[0] as unknown as Record<string, unknown>).memoryUsedBytes = undefined;
    }],
    ["un uso de disco desconocido", (live) => {
      (live.disks[0]!.uses as string[]).push("fotos");
    }],
    ["un motor que no es de la lista", (live) => {
      (live.engine as unknown as Record<string, unknown>).engine = "ollama";
    }],
    ["la memoria del motor sin valor ni motivo", (live) => {
      live.engine!.ramBytes = { value: null, reason: null };
    }],
    ["el procesador sin lectura", (live) => {
      (live.cpu as unknown as Record<string, unknown>).loadPercent = null;
    }],
  ])("se rechaza: %s", (_, spoil) => {
    const live = clone(liveGolden[0]) as unknown as SystemLiveDto;
    spoil(live);
    expect(isSystemLive(live)).toBe(false);
  });

  it("cada motivo tiene su texto en español y en inglés", () => {
    const found = new Set(codes(liveGolden));
    expect(found.size).toBeGreaterThan(4);
    for (const code of found) {
      expect(Object.keys(ES.t.backend), code).toContain(code);
      expect(Object.keys(EN.t.backend), code).toContain(code);
    }
  });
});

describe("informe para soporte (contrato 4.3)", () => {
  const report = reportGolden as unknown as SupportReportDto;

  it("el informe real cumple el contrato", () => {
    expect(isSupportReport(report)).toBe(true);
  });

  it.each<[string, (copy: SupportReportDto) => void]>([
    ["sin secciones", (copy) => {
      copy.sections = [];
    }],
    ["un título que no es texto con código", (copy) => {
      (copy.sections[0] as unknown as Record<string, unknown>).title = "Aplicación";
    }],
    ["una línea suelta", (copy) => {
      (copy.sections[0]!.lines as unknown[]).push("ForJalAI 0.6.0");
    }],
    ["sin fecha", (copy) => {
      (copy as unknown as Record<string, unknown>).takenAtMs = "hoy";
    }],
  ])("se rechaza: %s", (_, spoil) => {
    const copy = clone(report);
    spoil(copy);
    expect(isSupportReport(copy)).toBe(false);
  });

  it.each([
    ["español", ES],
    ["inglés", EN],
  ] as const)("en %s, cada título y cada línea salen redactados, sin códigos", (_, i18n) => {
    const text = supportReportText(report, i18n);
    for (const section of report.sections) {
      expect(text).toContain(`== ${uiText(section.title, i18n)} ==`);
      for (const line of section.lines) expect(text).toContain(uiText(line as UiTextDto, i18n));
    }
    expect(text).not.toMatch(/\breport\.\w+\.\w+/);
    if (i18n === EN) {
      // Sin español salvo los datos literales que trae el propio informe.
      const literals = JSON.stringify(report).match(/"text":"[^"]*"/g)?.join(" ") ?? "";
      expect(spanishBits(text).filter((bit) => !literals.includes(bit))).toEqual([]);
    }
  });
});
