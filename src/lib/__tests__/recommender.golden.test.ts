/**
 * Contratos de T2 con el JSON REAL de Rust (goldens que generan las pruebas
 * de `recommender/tests.rs` y `basalt_model_download/tests.rs`) + piezas
 * puras de «Empezar»: respuestas recordadas, pasos de «Instalar y
 * empezar», decisión sobre el motor y pantalla inicial.
 */
import { afterEach, describe, expect, it } from "vitest";
import reportGolden from "./fixtures/model_recommend_report.golden.json";
import casesGolden from "./fixtures/model_recommend_cases.golden.json";
import basaltErrors from "./fixtures/basalt_model_download_errors.golden.json";
import basaltProgress from "./fixtures/basalt_model_download_progress.golden.json";
import basaltReport from "./fixtures/basalt_model_download_report.golden.json";
import basaltStatus from "./fixtures/basalt_model_download_status.golden.json";
import { EN, ES, type I18n } from "../../i18n";
import { uiText } from "../uiText";
import {
  START_ANSWERS_STORAGE_KEY,
  differenceText,
  formatDownloadGb,
  isAnswers,
  isCandidate,
  isModelAction,
  isPublishedSpeed,
  publishedAdvancedLine,
  isRecommendation,
  measuredAdvancedLine,
  normalizeAnswers,
  readStoredAnswers,
  writeStoredAnswers,
  type CandidateDto,
  type RecommendationDto,
} from "../recommender";
import {
  isBasaltDownloadCommandError,
  isBasaltDownloadProgress,
  isBasaltDownloadReport,
  isBasaltDownloadStatus,
} from "../basaltModels";
import {
  appInstallationOf,
  basaltProgressLine,
  decideEngine,
  initialSteps,
  installProgressLine,
  resumeIndex,
  type StepView,
} from "../installAndStart";
import { chooseInitialPage } from "../initialPage";
import type { EngineInstallationDto } from "../engineInstallations";
import { T2_SIMPLE_JARGON } from "./t2Jargon";

const report = reportGolden as unknown as RecommendationDto;


describe("contrato del recomendador (golden de Rust)", () => {
  it("isRecommendation acepta la recomendación realmente serializada", () => {
    expect(isRecommendation(reportGolden)).toBe(true);
    expect(report.recommended).not.toBeNull();
    for (const candidate of [report.recommended, ...report.alternatives, ...report.ranking]) {
      expect(isCandidate(candidate)).toBe(true);
    }
  });

  it("memoria y contexto: o hay dato, o es null; nunca a medias (T6)", () => {
    const base = report.recommended as CandidateDto;
    expect(base.memoryPlain?.code).toBe("recommender.memory.cards");
    expect(base.contextPages).toBe(Math.floor(base.contextTokens! / 640));
    const none = { memoryPlain: null, contextTokens: null, contextPages: null };
    expect(isCandidate({ ...base, ...none })).toBe(true);
    for (const change of [
      { memoryPlain: "27 GB" },
      { memoryPlain: undefined },
      { contextTokens: 0 },
      { contextTokens: null },
      { contextPages: null },
      { contextPages: 1.5 },
    ]) {
      expect(isCandidate({ ...base, ...change }), JSON.stringify(change)).toBe(false);
    }
  });

  it("la acción viaja en camelCase (packId) y la recomendación es elegible", () => {
    const recommended = report.recommended as CandidateDto;
    // El caso del golden (2× Blackwell 16 GB, programar + documentos,
    // equilibrado) pasó de Gemma 4 12B a Qwen4 con la mejora para usuarios
    // nuevos (velocidad publicada por el autor en tarjetas de la misma
    // familia); lo que prueba sigue igual: la acción en camelCase.
    expect(recommended.action).toEqual({ kind: "basaltPack", packId: "Qwen4-35B-A3B-NVFP4" });
    expect(recommended.eligible).toBe(true);
    expect(recommended.exclusion).toBeNull();
    expect(recommended.difference).toBeNull();
    for (const alternative of report.alternatives) {
      expect(alternative.difference).not.toBeNull();
    }
  });

  it("las frases llanas del recomendador no llevan jerga", () => {
    // T3b 4b-1: las frases son códigos; se redactan con el diccionario (en
    // los dos idiomas) antes de buscar jerga.
    for (const i18n of [ES, EN]) {
      for (const candidate of [report.recommended as CandidateDto, ...report.alternatives]) {
        const plain = [
          candidate.modelName,
          candidate.engineName,
          ...candidate.reasons.map((text) => uiText(text, i18n)),
          ...candidate.cautions.map((text) => uiText(text, i18n)),
          candidate.difference === null ? "" : differenceText(candidate.difference, i18n),
          candidate.speedPlain === null ? "" : uiText(candidate.speedPlain, i18n),
        ].join(" ");
        expect(plain, i18n.language).not.toMatch(T2_SIMPLE_JARGON);
        expect(plain).not.toContain("recommender.");
      }
    }
  });

  it("la tabla de casos nunca recomienda imágenes ni deja una recomendación sin motivo de ausencia", () => {
    const cases = casesGolden as {
      recommended: string | null;
      noneReason: string | null;
    }[];
    expect(cases.length).toBeGreaterThan(0);
    for (const entry of cases) {
      expect(entry.recommended === null).toBe(entry.noneReason !== null);
    }
  });

  it("un uso que no existe no es una respuesta válida", () => {
    expect(isAnswers({ uses: ["video"], preference: "balanced" })).toBe(false);
    expect(isAnswers({ uses: ["coding"], preference: "fast" })).toBe(true);
    expect(isAnswers({ uses: ["images"], preference: "fast" })).toBe(true);
  });

  it("lo que le falta a un modelo para ver viaja siempre: su nombre, o nada (T16)", () => {
    const action = { kind: "ggufModel", packId: "Ornith" };
    expect(isModelAction({ ...action, visionPackId: null })).toBe(true);
    expect(isModelAction({ ...action, visionPackId: "Ornith+vision" })).toBe(true);
    expect(isModelAction({ ...action, visionPackId: "" })).toBe(false);
    expect(isModelAction(action)).toBe(false);
    expect(isModelAction({ kind: "basaltPack", packId: "Qwen4" })).toBe(true);
  });
});

describe("velocidad medida y archivo presente (contrato)", () => {
  const golden = reportGolden as unknown as RecommendationDto;
  const measured = {
    variantId: "basalt:Qwen4-35B-A3B-NVFP4",
    tokensPerSecond: 147,
    answers: 5,
    minAnswers: 3,
    counts: true,
    firstAtMs: Date.UTC(2026, 11, 12, 12),
    lastAtMs: Date.UTC(2026, 11, 12, 18),
  };

  it("el golden lleva los campos nuevos en null y la guarda los exige", () => {
    const candidate = golden.recommended!;
    expect(candidate.measured).toBeNull();
    expect(candidate.presentNote).toBeNull();
    const { measured: _m, ...withoutMeasured } = candidate;
    expect(isCandidate(withoutMeasured)).toBe(false);
    const { presentNote: _p, ...withoutNote } = candidate;
    expect(isCandidate(withoutNote)).toBe(false);
  });

  it("acepta una medida válida y rechaza las imposibles", () => {
    const candidate = golden.recommended!;
    // T3b 4b-1: la nota es un código con datos.
    const presentNote = {
      code: "recommender.presentNote.pinned",
      params: { path: "D:\\x", commit: "0000000" },
    };
    expect(isCandidate({ ...candidate, measured, presentNote })).toBe(true);
    expect(isCandidate({ ...candidate, measured, presentNote: "Archivo en D:\\x" })).toBe(false);
    for (const bad of [
      { ...measured, tokensPerSecond: 0 },
      { ...measured, tokensPerSecond: Number.NaN },
      { ...measured, answers: 0 },
      { ...measured, answers: 2.5 },
      { ...measured, firstAtMs: measured.lastAtMs + 1 },
    ]) {
      expect(isCandidate({ ...candidate, measured: bad })).toBe(false);
    }
  });

  it("Avanzado: cifra, número de respuestas y fecha (un solo día = una fecha)", () => {
    const line = measuredAdvancedLine(measured);
    expect(line).toMatch(/^147 tok\/s medidos \(mediana de 5 respuestas, el .*2026\)$/);
    const twoDays = measuredAdvancedLine({ ...measured, firstAtMs: Date.UTC(2026, 11, 10, 12) });
    expect(twoDays).toMatch(/del .* al .*/);
    expect(measuredAdvancedLine({ ...measured, tokensPerSecond: 82.8 })).toMatch(/^82,8 tok\/s/);
  });

  it("por debajo del mínimo: se informa con «no cuenta» y la guarda exige coherencia", () => {
    const below = { ...measured, tokensPerSecond: 82.8, answers: 1, counts: false };
    expect(isCandidate({ ...golden.recommended!, measured: below })).toBe(true);
    expect(measuredAdvancedLine(below)).toMatch(
      /^82,8 tok\/s medidos \(1 respuesta, el .*2026; no cuenta: hacen falta 3\)$/,
    );
    // `counts` debe coincidir con respuestas ≥ mínimo.
    expect(isCandidate({ ...golden.recommended!, measured: { ...below, counts: true } })).toBe(
      false,
    );
    expect(isCandidate({ ...golden.recommended!, measured: { ...measured, counts: false } })).toBe(
      false,
    );
  });
});

describe("contrato de la descarga de Basalt (golden de Rust)", () => {
  it("las guardas aceptan el informe, el progreso, los estados y los errores reales", () => {
    expect(isBasaltDownloadReport(basaltReport)).toBe(true);
    expect(isBasaltDownloadProgress(basaltProgress)).toBe(true);
    for (const status of basaltStatus as unknown[]) {
      expect(isBasaltDownloadStatus(status)).toBe(true);
    }
    for (const error of basaltErrors as unknown[]) {
      expect(isBasaltDownloadCommandError(error)).toBe(true);
    }
  });

  it("la frase de progreso es llana y marca la estimación", () => {
    const line = basaltProgressLine(
      basaltProgress as Parameters<typeof basaltProgressLine>[0],
    );
    expect(line).toMatch(/^Descargando: 12,0 GB de 34,4 GB · 95,0 MB\/s · quedan unos 3 min 56 s \(estimación\)$/);
  });
});

describe("respuestas recordadas (law.start.answers.v1)", () => {
  afterEach(() => localStorage.clear());

  it("se guardan normalizadas y se leen igual", () => {
    writeStoredAnswers({ uses: ["coding", "chat", "coding"], preference: "quality" });
    expect(readStoredAnswers()).toEqual({ uses: ["chat", "coding"], preference: "quality" });
  });

  it("la lectura es tolerante: lo ilegible o desconocido se ignora", () => {
    localStorage.setItem(START_ANSWERS_STORAGE_KEY, "{no es json");
    expect(readStoredAnswers()).toBeNull();
    localStorage.setItem(
      START_ANSWERS_STORAGE_KEY,
      JSON.stringify({ uses: ["video", "documents", 7], preference: "lo-que-sea" }),
    );
    expect(readStoredAnswers()).toEqual({ uses: ["documents"], preference: "balanced" });
    localStorage.setItem(START_ANSWERS_STORAGE_KEY, JSON.stringify([1, 2]));
    expect(readStoredAnswers()).toBeNull();
  });

  it("normaliza el orden de los usos", () => {
    expect(normalizeAnswers({ uses: ["reasoning", "chat"], preference: "fast" }).uses).toEqual([
      "chat",
      "reasoning",
    ]);
  });
});

function installation(overrides: Partial<EngineInstallationDto> = {}): EngineInstallationDto {
  return {
    id: "inst",
    engineId: "basalt",
    exePath: "C:\\ficticio\\basalt.exe",
    version: "0.7.2",
    versionBasis: "known",
    platform: "windows",
    verification: "exeExists",
    compatibility: "unknown",
    source: "appInstallation",
    ...overrides,
  } as EngineInstallationDto;
}

describe("«Instalar y empezar»: piezas puras", () => {
  it("los pasos llevan títulos llanos y el tamaño de la descarga", () => {
    const steps = initialSteps(report.recommended as CandidateDto);
    expect(steps.map((step) => step.title)).toEqual([
      "Instalar Basalt",
      // Mismo cambio de caso del golden (Gemma 4 12B → Qwen4, ver arriba).
      `Descargar Qwen4 35B A3B (${formatDownloadGb(34_384_266_513)})`,
      "Preparar la configuración para tu equipo",
      "Ponerlo en marcha",
    ]);
    expect(steps.map((step) => step.title).join(" ")).not.toMatch(T2_SIMPLE_JARGON);
    const present = initialSteps({
      ...(report.recommended as CandidateDto),
      present: true,
      engineInstalled: true,
    });
    expect(present[0]!.title).toBe("Comprobar Basalt");
    // Mismo cambio de caso del golden (Gemma 4 12B → Qwen4).
    expect(present[1]!.title).toBe("Usar Qwen4 35B A3B (ya está descargado)");
  });

  it("reanudar empieza en el paso fallido sin repetir lo hecho", () => {
    const steps: StepView[] = [
      { id: "engine", title: "", status: "skipped", detail: null },
      { id: "model", title: "", status: "failed", detail: null },
      { id: "configure", title: "", status: "pending", detail: null },
      { id: "start", title: "", status: "pending", detail: null },
    ];
    expect(resumeIndex(steps)).toBe(1);
    expect(resumeIndex(steps.map((step) => ({ ...step, status: "done" })))).toBeNull();
    expect(resumeIndex(steps.map((step) => ({ ...step, status: "pending" })))).toBe(0);
  });

  it("decide qué hacer con el motor sin afirmar lo que no sabe", () => {
    const inst = installation();
    const base = { engineName: "Basalt", recommendedVersion: "0.7.2" };
    expect(decideEngine({ ...base, installation: inst, dependenciesReady: true })).toEqual({
      kind: "use",
      installation: inst,
    });
    // Sin comprobación de componentes no se afirma que falte preparar.
    expect(decideEngine({ ...base, installation: inst, dependenciesReady: null }).kind).toBe("use");
    expect(decideEngine({ ...base, installation: inst, dependenciesReady: false }).kind).toBe(
      "prepare",
    );
    expect(decideEngine({ ...base, installation: null, dependenciesReady: null })).toEqual({
      kind: "install",
      version: "0.7.2",
    });
    const blocked = decideEngine({
      engineName: "Basalt",
      installation: null,
      dependenciesReady: null,
      recommendedVersion: null,
    });
    expect(blocked.kind).toBe("blocked");
  });

  it("solo cuentan las instalaciones de la app con su programa presente", () => {
    const list = [
      installation({ id: "externa", source: "profile" }),
      installation({ id: "muerta", verification: "exeMissing" }),
      installation({ id: "vieja", version: "0.7.1" }),
      installation({ id: "nueva", version: "0.7.10" }),
      installation({ id: "otra", engineId: "strata" }),
    ];
    expect(appInstallationOf(list, "basalt")?.id).toBe("nueva");
    expect(appInstallationOf(list.slice(0, 2), "basalt")).toBeNull();
  });

  it("la frase de instalación del motor es llana, y se ve avanzar aunque ocupe poco", () => {
    expect(installProgressLine(null)).toBe("Empezando…");
    const line = (receivedBytes: number, totalBytes: number, i18n?: I18n) =>
      installProgressLine(
        { phase: "downloading", receivedBytes, totalBytes, packagesCollected: null, packagesTotal: null },
        i18n,
      );
    expect(line(50_000_000, 113_947_537)).toBe("Descargando el motor: 50 MB de 114 MB");
    // El de los equipos sin tarjeta.
    expect(line(0, 16_400_000)).toBe("Descargando el motor: 0 MB de 16 MB");
    expect(line(9_600_000, 16_400_000, EN)).toBe("Downloading the engine: 10 MB of 16 MB");
    expect(line(300_000_000, 1_250_000_000)).toBe("Descargando el motor: 0,3 GB de 1,3 GB");
  });
});

describe("pantalla inicial (ajuste 1)", () => {
  it("«Empezar» solo sin perfiles y sin nada en marcha; si no, el Chat", () => {
    expect(chooseInitialPage({ basaltProfiles: 0, strataProfiles: 0, llamaProfiles: 0, runActive: false })).toBe(
      "start",
    );
    expect(chooseInitialPage({ basaltProfiles: 1, strataProfiles: 0, llamaProfiles: 0, runActive: false })).toBe(
      "playground",
    );
    expect(chooseInitialPage({ basaltProfiles: 0, strataProfiles: 2, llamaProfiles: 0, runActive: false })).toBe(
      "playground",
    );
    expect(chooseInitialPage({ basaltProfiles: 0, strataProfiles: 0, llamaProfiles: 1, runActive: false })).toBe(
      "playground",
    );
    expect(chooseInitialPage({ basaltProfiles: 0, strataProfiles: 0, llamaProfiles: 0, runActive: true })).toBe(
      "playground",
    );
  });
});

describe("contrato: velocidad publicada, motor para la tarjeta y uso aquí", () => {
  it("la recomendación del golden trae la cifra publicada que ordena, con su fuente", () => {
    const recommended = report.recommended as CandidateDto;
    expect(recommended.engineForCard).toBe(true);
    expect(recommended.declaredBillions).toBe(35);
    expect(recommended.answersHere).toBe(0);
    const published = recommended.published;
    expect(published).not.toBeNull();
    expect(published?.applies).toBe(true);
    expect(published?.notAppliedReason).toBeNull();
    expect(published?.tokensPerSecond).toBe(445);
    // T3b 4b-4 (D6 A): la fuente es una cita con código.
    expect(uiText(published!.source, ES)).toMatch(/qwen4-35b-a3b\.md §Speed/);
    expect(publishedAdvancedLine(published!)).toMatch(/^445 tok\/s publicados por su autor .*RTX 5090.*No es una cifra para este equipo/);
  });

  it("isPublishedSpeed exige el motivo cuando no ordena", () => {
    const base = (report.recommended as CandidateDto).published!;
    expect(isPublishedSpeed(base)).toBe(true);
    expect(isPublishedSpeed({ ...base, applies: false })).toBe(false);
    // T3b 4b-1: el motivo es un código con datos.
    const reason = { code: "recommender.notApplied.otherFamily", params: {} };
    expect(isPublishedSpeed({ ...base, applies: false, notAppliedReason: reason })).toBe(true);
    expect(isPublishedSpeed({ ...base, applies: false, notAppliedReason: "otra tarjeta" })).toBe(false);
    expect(isPublishedSpeed({ ...base, notAppliedReason: reason })).toBe(false);
    expect(isPublishedSpeed({ ...base, tokensPerSecond: 0 })).toBe(false);
    const candidate = report.recommended as CandidateDto;
    expect(isCandidate({ ...candidate, answersHere: -1 })).toBe(false);
    expect(isCandidate({ ...candidate, engineForCard: "sí" })).toBe(false);
  });
});

describe("contrato: encaje comprobado y puesto coherente con la recomendación", () => {
  it("el golden trae el puesto: 1 = recomendada, 2 y 3 = alternativas", () => {
    const recommended = report.recommended as CandidateDto;
    expect(recommended.rank).toBe(1);
    expect(recommended.fitComplete).toBe(true);
    expect(report.ranking[0]!.variantId).toBe(recommended.variantId);
    report.alternatives.forEach((alternative, i) => {
      expect(alternative.rank).toBe(i + 2);
      expect(report.ranking[i + 1]!.variantId).toBe(alternative.variantId);
    });
  });

  it("«equilibrado»: la suma usos + rapidez pone Qwen4 con Basalt en 2×16 GB al programar, y se declara", () => {
    const cases = casesGolden as {
      machine: string;
      answers: string;
      recommended: string | null;
    }[];
    const entry = cases.find(
      (c) => c.machine === "2x Blackwell 16 GB, 64 GB RAM" && c.answers === "programar, equilibrado",
    );
    expect(entry?.recommended).toBe("basalt:Qwen4-35B-A3B-NVFP4");
    // T3b 4b-1: el texto de las reglas vive en el diccionario; esta
    // aserción y la de «3 = todo en las tarjetas» vienen, palabra por
    // palabra, de la prueba de Rust `las_reglas_declaran_la_suma_de_equilibrado`.
    const order = report.rules.find((rule) => rule.code === "recommender.rule.order");
    expect(order).toBeDefined();
    const text = uiText(order!, ES);
    expect(text).toContain("equilibrado = la suma de la puntuación de usos y el nivel de rapidez");
    expect(text).toContain("3 = todo en las tarjetas");
    expect(uiText(order!, EN)).toContain("balanced = the sum of the uses score and the speed level");
  });

  it("isCandidate exige un puesto entero ≥ 1 y solo en opciones elegibles", () => {
    const candidate = report.recommended as CandidateDto;
    expect(isCandidate({ ...candidate, rank: null })).toBe(true);
    expect(isCandidate({ ...candidate, rank: 0 })).toBe(false);
    expect(isCandidate({ ...candidate, rank: 1.5 })).toBe(false);
    // T3b 4b-1: el motivo de exclusión es un código (con un texto, la
    // guarda fallaría por la forma y no por el puesto).
    const exclusion = { code: "recommender.exclusion.doesNotFit", params: {} };
    expect(isCandidate({ ...candidate, eligible: false, exclusion, rank: null })).toBe(true);
    expect(isCandidate({ ...candidate, eligible: false, exclusion, rank: 2 })).toBe(false);
    expect(isCandidate({ ...candidate, fitComplete: "sí" })).toBe(false);
  });
});

