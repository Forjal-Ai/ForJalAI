/**
 * Las guardas TS de los contratos que cambiaron en la T3b (4b-1 y 4b-2:
 * textos con código y datos, también anidados) frente a la salida REAL de
 * Rust: los golden que escriben las pruebas de Rust, nunca un fixture
 * escrito a mano.
 *
 * Por qué existe (regresión de la app real, 2026-12): con Rust a medio
 * cambiar, el catálogo de Strata y la sugerencia de Basalt llegaron con una
 * forma que las guardas rechazaban. Las guardas ya se probaban con los
 * golden, pero dos piezas no salían en ninguno: las tarjetas excluidas de
 * la sugerencia y los avisos del escaneo de Strata. Aquí:
 * 1. cada guarda (y cada guarda de cada pieza) acepta TODOS los golden de
 *    su contrato;
 * 2. la cobertura: todo campo de esos contratos tiene un valor no vacío en
 *    algún golden. Un campo que solo viaja `null` o `[]` no valida la guarda
 *    de su contenido: la lista de excepciones dice por qué cada uno se
 *    permite.
 */
import { describe, expect, it } from "vitest";
import suggestGolden from "./fixtures/guided_setup_suggest.golden.json";
import suggestUnrecognizedGolden from "./fixtures/guided_setup_suggest_unrecognized.golden.json";
import suggestExcludedGolden from "./fixtures/guided_setup_suggest_excluded_gpus.golden.json";
import modelsScanGolden from "./fixtures/guided_models_scan.golden.json";
import setupErrorGolden from "./fixtures/guided_setup_error.golden.json";
import recommendGolden from "./fixtures/model_recommend_report.golden.json";
import recommendVariedGolden from "./fixtures/model_recommend_report_varied.golden.json";
import strataCatalogGolden from "./fixtures/strata_model_catalog.golden.json";
import strataSmallCardGolden from "./fixtures/strata_model_catalog_small_card.golden.json";
import strataScanGolden from "./fixtures/strata_models_scan.golden.json";
import strataScanRealGolden from "./fixtures/strata_models_scan_real.golden.json";
import {
  asGuidedSetupError,
  isGuidedEntry,
  isGuidedFit,
  isGuidedGpuExclusion,
  isGuidedInstallation,
  isGuidedMemoryPlan,
  isGuidedModel,
  isGuidedModelWarning,
  isGuidedModelsReport,
  isGuidedPlanLevel,
  isGuidedSuggestion,
} from "../guidedSetup";
import {
  isCandidate,
  isCriterion,
  isExcludedModel,
  isPublishedSpeed,
  isRecommendation,
} from "../recommender";
import {
  isStrataCardPlan,
  isStrataCatalogRow,
  isStrataModelCatalogReport,
  isStrataModelFit,
  isStrataModelsScanReport,
  isStrataRunConfig,
} from "../strataModels";
import { isUiText } from "../uiText";

type Json = Record<string, unknown>;
const list = (value: unknown): Json[] => (Array.isArray(value) ? (value as Json[]) : []);
const obj = (value: unknown): Json => value as Json;

const SUGGESTIONS: [string, unknown][] = [
  ["guided_setup_suggest", suggestGolden],
  ["guided_setup_suggest_unrecognized", suggestUnrecognizedGolden],
  ["guided_setup_suggest_excluded_gpus", suggestExcludedGolden],
];
const STRATA_CATALOGS: [string, unknown][] = [
  ["strata_model_catalog", strataCatalogGolden],
  ["strata_model_catalog_small_card", strataSmallCardGolden],
];

const STRATA_SCANS: [string, unknown][] = [
  ["strata_models_scan", strataScanGolden],
  ["strata_models_scan_real", strataScanRealGolden],
];

/** Informes completos del recomendador (el de casos es un resumen: no es
 *  la salida del contrato). */
const RECOMMENDATIONS: unknown[] = [recommendGolden, ...(recommendVariedGolden as unknown[])];

/** Candidatos de un informe o de un caso del recomendador. */
function candidates(report: unknown): Json[] {
  const r = obj(report);
  return [
    ...(r.recommended === null || r.recommended === undefined ? [] : [obj(r.recommended)]),
    ...list(r.alternatives),
    ...list(r.ranking),
    ...list(r.eligible),
  ];
}

describe("cada guarda acepta la salida real de Rust de su contrato, pieza a pieza", () => {
  it.each(SUGGESTIONS)("sugerencia guiada: %s", (_, golden) => {
    expect(isGuidedSuggestion(golden)).toBe(true);
    const s = obj(golden);
    expect(isGuidedInstallation(s.installation)).toBe(true);
    expect(isGuidedModel(s.model)).toBe(true);
    for (const entry of list(s.entries)) expect(isGuidedEntry(entry), JSON.stringify(entry)).toBe(true);
    expect(isGuidedFit(s.fit)).toBe(true);
    if (s.memoryPlan !== undefined && s.memoryPlan !== null) {
      expect(isGuidedMemoryPlan(s.memoryPlan)).toBe(true);
      for (const level of list(obj(s.memoryPlan).levels)) expect(isGuidedPlanLevel(level)).toBe(true);
    }
    for (const gpu of list(s.excludedGpus)) expect(isGuidedGpuExclusion(gpu), JSON.stringify(gpu)).toBe(true);
    for (const text of [...list(s.simpleSummary), ...list(s.warnings)]) expect(isUiText(text)).toBe(true);
  });

  it("sugerencia con tarjetas excluidas: las tres exclusiones con sus textos con código", () => {
    const excluded = list(obj(suggestExcludedGolden).excludedGpus);
    expect(excluded.map((gpu) => obj(gpu.reason).code)).toEqual([
      "guided.excluded.vendor",
      "guided.excluded.capabilityLow",
      "guided.excluded.driverUnknown",
    ]);
  });

  it("descubrimiento de modelos de Basalt", () => {
    expect(isGuidedModelsReport(modelsScanGolden)).toBe(true);
    for (const model of list(obj(modelsScanGolden).models)) expect(isGuidedModel(model)).toBe(true);
    for (const warning of list(obj(modelsScanGolden).warnings)) {
      expect(isGuidedModelWarning(warning)).toBe(true);
    }
  });

  it("errores de la sugerencia guiada", () => {
    for (const error of list(setupErrorGolden)) {
      expect(asGuidedSetupError(error), JSON.stringify(error)).not.toBeNull();
    }
  });

  it("recomendación: los informes completos y cada candidato", () => {
    for (const report of RECOMMENDATIONS) expect(isRecommendation(report)).toBe(true);
    const all = RECOMMENDATIONS.flatMap(candidates);
    expect(all.length).toBeGreaterThan(5);
    for (const candidate of all) {
      expect(isCandidate(candidate), String(candidate.variantId)).toBe(true);
      for (const criterion of list(candidate.evidence)) expect(isCriterion(criterion)).toBe(true);
      if (candidate.published !== null) expect(isPublishedSpeed(candidate.published)).toBe(true);
    }
    for (const report of RECOMMENDATIONS) {
      for (const excluded of list(obj(report).excludedModels)) expect(isExcludedModel(excluded)).toBe(true);
    }
  });

  it.each(STRATA_CATALOGS)("catálogo de Strata: informe y cada fila con su encaje y su plan de tarjetas (%s)", (_, golden) => {
    expect(isStrataModelCatalogReport(golden)).toBe(true);
    for (const row of list(obj(golden).rows)) {
      expect(isStrataCatalogRow(row)).toBe(true);
      expect(isStrataModelFit(row.fit)).toBe(true);
      expect(isStrataCardPlan(row.cardPlan)).toBe(true);
    }
  });

  it.each(STRATA_SCANS)("escaneo de Strata: %s", (_, golden) => {
    expect(isStrataModelsScanReport(golden)).toBe(true);
    for (const config of list(obj(golden).runConfigs)) expect(isStrataRunConfig(config)).toBe(true);
    for (const warning of list(obj(golden).warnings)) expect(isUiText(warning)).toBe(true);
  });

  it("el escaneo real trae los modelos de Inkling y Ornith y un aviso con su ruta", () => {
    const report = obj(strataScanRealGolden);
    expect(list(report.runConfigs).map((config) => config.modelName)).toEqual([
      "Inkling-2-Mini GSQ-RCO-IQ3_S",
      "Inkling-2-Mini SQ-10",
      "Inkling-2-Mini SQ-15",
      "Inkling-2-Mini SQ-20",
      "Inkling-2-Mini UD-Q4_K_XL",
      "Ornith-1.5-35B-A3B Q4_K_M",
    ]);
    expect(report.warnings).toEqual([
      {
        code: "strata.scan.unreadable",
        params: { path: "C:\\ficticio\\install\\strata-mala.json" },
      },
    ]);
  });
});

/* ─────────────── Cobertura: ningún campo solo vacío ─────────────── */

/** Rutas (`$.a.b[].c`) de un JSON con lo que se vio en cada una. Un texto
 *  con código es una hoja: su interior lo comprueba `isUiText`. */
function shapes(value: unknown, path: string, seen: Map<string, boolean>): void {
  const filled = value !== null && !(Array.isArray(value) && value.length === 0);
  seen.set(path, (seen.get(path) ?? false) || filled);
  if (isUiText(value)) return;
  if (Array.isArray(value)) {
    for (const item of value) shapes(item, `${path}[]`, seen);
  } else if (typeof value === "object" && value !== null) {
    for (const [key, item] of Object.entries(value)) shapes(item, `${path}.${key}`, seen);
  }
}

function neverFilled(goldens: unknown[]): string[] {
  const seen = new Map<string, boolean>();
  for (const golden of goldens) shapes(golden, "$", seen);
  return [...seen].filter(([, filled]) => !filled).map(([path]) => path).sort();
}

describe("cobertura: todo campo de estos contratos lleva valor en algún golden real", () => {
  it("sugerencia guiada", () => {
    // `profile.gpuShare`: reparto de VRAM entre tarjetas, lista de números
    // (sin textos); la propuesta solo lo rellena con un modo que los golden
    // no eligen. Su guarda es la del perfil, no de esta fase.
    expect(neverFilled(SUGGESTIONS.map(([, golden]) => golden))).toEqual(["$.profile.gpuShare"]);
  });

  it("descubrimiento de modelos de Basalt y sus errores", () => {
    expect(neverFilled([modelsScanGolden])).toEqual([]);
    expect(neverFilled([setupErrorGolden])).toEqual([]);
  });

  it("recomendación (informes completos, candidato a candidato)", () => {
    // Los candidatos se juntan sea cual sea su sitio: el recomendado y las
    // alternativas nunca llevan exclusión (son elegibles por definición) y
    // su guarda es la misma que la de la clasificación.
    expect(neverFilled(RECOMMENDATIONS.flatMap(candidates))).toEqual([]);
    const withoutCandidates = RECOMMENDATIONS.map((report) => ({
      ...obj(report),
      recommended: null,
      alternatives: [],
      ranking: [],
    }));
    expect(
      neverFilled(withoutCandidates).filter(
        (path) => !["$.recommended", "$.alternatives", "$.ranking"].includes(path),
      ),
    ).toEqual([]);
  });

  it("catálogo de Strata", () => {
    // `facts.unifiedTotalBytes`: memoria unificada (Mac); el equipo de
    // referencia no la tiene. Es un número, sin textos.
    expect(neverFilled(STRATA_CATALOGS.map(([, golden]) => golden))).toEqual(["$.facts.unifiedTotalBytes"]);
  });

  it("escaneo de Strata", () => {
    expect(neverFilled(STRATA_SCANS.map(([, golden]) => golden))).toEqual([]);
  });
});
