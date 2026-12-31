/**
 * Regresión golden de los contratos de configuración guiada (T1.6).
 *
 * Los goldens son el JSON REALMENTE serializado por Rust (los generan las
 * pruebas `los_contratos_de_configuración_guiada_dejan_goldens_para_la_interfaz`
 * de `src-tauri/src/engines/guided.rs` y `el_contrato_de_diagnóstico_deja_un_golden_para_la_interfaz`
 * de `src-tauri/src/processes/ipc.rs`): aquí se verifica que las guardas TS
 * los aceptan —no un fixture escrito a mano—. Si un contrato cambia, la
 * prueba Rust COMPARA y falla (modo comparación); la regeneración es un
 * acto deliberado (`LAWA_UPDATE_GOLDEN=1`).
 */
import { describe, expect, it } from "vitest";
import modelsScanGolden from "./fixtures/guided_models_scan.golden.json";
import setupErrorGolden from "./fixtures/guided_setup_error.golden.json";
import suggestionGolden from "./fixtures/guided_setup_suggest.golden.json";
import suggestionUnrecognizedGolden from "./fixtures/guided_setup_suggest_unrecognized.golden.json";
import { ES } from "../../i18n";
import { ui } from "../../i18n/__tests__/englishKit";
import { uiText, type UiTextDto } from "../uiText";
import diagnosticsGolden from "./fixtures/managed_run_diagnostics.golden.json";
import {
  asGuidedSetupError,
  formatModelSize,
  guidedSetupErrorSimpleMessage,
  isCertainty,
  isFitVerdict,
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
import { diagnosticsDetailLines, diagnosticsSimpleLines, isManagedRunDiagnostics } from "../supervisor";

describe("regresión de los contratos de configuración guiada con el JSON real de Rust (golden files)", () => {
  it("isGuidedModelsReport acepta el INFORME de descubrimiento realmente serializado por Rust", () => {
    // Claves camelCase y tipos que la interfaz consume; el tamaño no
    // legible viaja `null` (declarado, nunca estimado).
    expect(isGuidedModelsReport(modelsScanGolden)).toBe(true);
    const report = modelsScanGolden as {
      models: Array<{ name: string; sizeBytes: number | null }>;
      warnings: Array<{ code: string }>;
      scannedAtMs: number;
      truncated: boolean;
    };
    expect(report.models).toHaveLength(2);
    expect(report.models[0].sizeBytes).toBe(21474836480);
    expect(report.models[1].sizeBytes).toBeNull();
    expect(report.warnings.map((warning) => warning.code)).toContain("scopeBlocked");
    expect(report.truncated).toBe(false);
    // Las guardas unitarias reconocen cada pieza del golden.
    for (const model of report.models) {
      expect(isGuidedModel(model)).toBe(true);
    }
    for (const warning of report.warnings) {
      expect(isGuidedModelWarning(warning)).toBe(true);
    }
  });

  it("isGuidedSuggestion acepta la SUGERENCIA realmente serializada por Rust", () => {
    expect(isGuidedSuggestion(suggestionGolden)).toBe(true);
    const suggestion = suggestionGolden as unknown as {
      engineId: string;
      engineName: string;
      installation: unknown;
      model: unknown;
      profile: {
        id: string;
        name: string;
        port: number;
        maxContext: number;
        kv: string;
        gpuMode: string | null;
        gpu: { kind: string; cards: number[] };
      };
      entries: unknown[];
      fit: unknown;
      memoryPlan: unknown;
      excludedGpus: unknown[];
      simpleSummary: UiTextDto[];
      warnings: UiTextDto[];
      suggestedAtMs: number;
    };
    // Identidad de la propuesta.
    expect(suggestion.engineId).toBe("basalt");
    expect(suggestion.engineName).toBe("Basalt");
    // Las piezas anidadas son reconocidas por sus guardas.
    expect(isGuidedInstallation(suggestion.installation)).toBe(true);
    expect(isGuidedModel(suggestion.model)).toBe(true);
    expect(isGuidedFit(suggestion.fit)).toBe(true);
    expect(suggestion.excludedGpus).toEqual([]);
    // El perfil propuesto: valores documentados de la máquina ficticia de
    // referencia (2× 16 GB + 64 GB RAM) con la familia RECONOCIDA
    // (Qwen4-35B-A3B) y un pack FICTICIO de 32 GB con tamaños de sección
    // leídos (CORRECCIÓN 2): KV recomendado por su guía e int8 con cifra por
    // celda documentada, contexto por escalones hasta el máximo de la familia
    // (1.048.576, todo el núcleo + expertos en tarjetas). El `id` viaja
    // vacío: lo asigna el store al confirmar (nombre único garantizado).
    expect(suggestion.profile.id).toBe("");
    expect(suggestion.profile.name).toBe("Basalt 0.7.2 · Qwen4-35B-A3B-NVFP4");
    expect(suggestion.profile.port).toBe(8080);
    expect(suggestion.profile.maxContext).toBe(1048576);
    expect(suggestion.profile.kv).toBe("int8");
    expect(suggestion.profile.gpuMode).toBe("peer");
    expect(suggestion.profile.gpu).toEqual({ kind: "cards", cards: [0, 1] });
    // Cada entrada propuesta: forma completa (campo, etiqueta, valor,
    // explicación, certeza del catálogo cerrado y evidencia). Con familia
    // reconocida se añaden las entradas «family» y «pleIo».
    expect(suggestion.entries.length).toBeGreaterThan(0);
    for (const entry of suggestion.entries) {
      expect(isGuidedEntry(entry)).toBe(true);
      expect(isCertainty((entry as { certainty: unknown }).certainty)).toBe(true);
    }
    const fields = suggestion.entries.map((entry) => (entry as { field: string }).field);
    expect(fields).toContain("family");
    expect(fields).toContain("pleIo");
    // CORRECCIÓN 2 de T1.6B: las rutas elegidas por el usuario (ejecutable,
    // intérprete, modelo) son HECHOS DEL EQUIPO (existencia leída de los
    // archivos), no valores documentados.
    const certaintyByField = new Map(
      suggestion.entries.map((entry) => {
        const e = entry as { field: string; certainty: string };
        return [e.field, e.certainty];
      }),
    );
    for (const field of ["exePath", "pythonPath", "modelPath"]) {
      expect(certaintyByField.get(field)).toBe("machineFact");
    }
    // El encaje es una estimación declarada (jamás una medida) y la cifra por
    // celda del KV propuesto está documentada.
    const fit = suggestionGolden as { fit: { fits: boolean; kvPerTokenKnown: boolean } };
    expect(fit.fit.fits).toBe(true);
    expect(fit.fit.kvPerTokenKnown).toBe(true);
    // El reparto de memoria en 3 niveles existe (familia reconocida) y su
    // veredicto es un valor del catálogo cerrado; ETIQUETADO como estimación.
    expect(isGuidedMemoryPlan(suggestion.memoryPlan)).toBe(true);
    const plan = suggestion.memoryPlan as {
      levels: Array<{ level: string; bytes: number | null; certainty: string }>;
      verdict: string;
      verdictSimple: UiTextDto;
      estimate: UiTextDto;
    };
    expect(plan.levels.map((level) => level.level)).toEqual(["vram", "ram", "ssd"]);
    expect(plan.verdict).toBe("cardsRamDisk");
    // T3b 4b-2 (D6 A): código + datos en lugar de frases.
    expect(plan.verdictSimple.code).toBe("guided.verdict.cardsDisk");
    expect(plan.estimate.code).toBe("guided.estimate.plan");
    // CORRECCIÓN 2: la cifra del nivel SSD es el espacio libre del volumen —
    // HECHO DEL EQUIPO (sysinfo)—, no una estimación.
    expect(plan.levels[2].certainty).toBe("machineFact");
    // El resumen sencillo existe y no lleva jerga prohibida.
    expect(suggestion.simpleSummary.length).toBeGreaterThan(0);
    const joined = suggestion.simpleSummary.map((line) => uiText(line, ES)).join(" ");
    for (const jargon of ["KV", "compute capability", "venv"]) {
      expect(joined.toLowerCase()).not.toContain(jargon.toLowerCase());
    }
  });

  it("isGuidedSuggestion acepta la SUGERENCIA SIN familia reconocida (camino T1.6 intacto)", () => {
    // Nombre no documentado: la salida es la forma T1.6 (valores prudentes,
    // sin plan de memoria, sin entradas de familia/ple-io). El golden fija la
    // identidad del contrato; la única diferencia con el golden reconocido son
    // los nombres del modelo ficticio.
    expect(isGuidedSuggestion(suggestionUnrecognizedGolden)).toBe(true);
    const suggestion = suggestionUnrecognizedGolden as unknown as {
      profile: { maxContext: number; kv: string; pleIo?: string | null };
      entries: unknown[];
      fit: { kvPerTokenKnown: boolean };
      memoryPlan?: unknown;
      simpleSummary: UiTextDto[];
    };
    expect(suggestion.profile.maxContext).toBe(8192);
    expect(suggestion.profile.kv).toBe("fp16");
    expect(suggestion.profile.pleIo ?? null).toBeNull();
    expect(suggestion.fit.kvPerTokenKnown).toBe(false);
    // Sin plan de memoria: la clave NO viaja (comportamiento T1.6).
    expect(suggestion.memoryPlan).toBeUndefined();
    const fields = suggestion.entries.map((entry) => (entry as { field: string }).field);
    expect(fields).not.toContain("family");
    expect(fields).not.toContain("pleIo");
    // El resumen llano es la secuencia T1.6.
    expect(uiText(suggestion.simpleSummary[0]!, ES)).toContain("tarjetas gráficas NVIDIA");
  });

  it("asGuidedSetupError reconoce el ESPACIO COMPLETO de errores realmente serializados por Rust", () => {
    const errors = setupErrorGolden as unknown[];
    expect(Array.isArray(errors)).toBe(true);
    expect(errors).toHaveLength(8);
    for (const raw of errors) {
      const error = asGuidedSetupError(raw);
      expect(error, `forma inesperada: ${JSON.stringify(raw)}`).not.toBeNull();
      expect(error!.message).not.toBe("");
      // Cada código tiene frase llana (modo sencillo): nunca se pinta el
      // mensaje técnico crudo en el modo sencillo.
      expect(guidedSetupErrorSimpleMessage(error!).length).toBeGreaterThan(0);
    }
    // El espacio completo de códigos estables está cubierto (nada de
    // códigos muertos).
    const codes = new Set(errors.map((raw) => (raw as { code?: string }).code ?? ""));
    for (const esperado of [
      "factsUnavailable",
      "exeMissing",
      "exeNotFile",
      "exeNotRecognized",
      "modelMissing",
      "modelNotFile",
      "noFreePort",
      "internalError",
    ]) {
      expect(codes.has(esperado), `el golden incluye el código ${esperado}`).toBe(true);
    }
  });

  it("isManagedRunDiagnostics acepta el INFORME de diagnóstico realmente serializado por Rust", () => {
    expect(isManagedRunDiagnostics(diagnosticsGolden)).toBe(true);
    const report = diagnosticsGolden as {
      generation: number;
      findings: Array<{ code: string; severity: string; title: UiTextDto }>;
      snapshotCapped: boolean;
      bufferDiscontinuity: boolean;
    };
    expect(report.generation).toBe(4);
    expect(report.findings).toHaveLength(1);
    expect(report.findings[0].code).toBe("PORT_IN_USE");
    expect(report.findings[0].severity).toBe("error");
    expect(report.snapshotCapped).toBe(false);
    expect(report.bufferDiscontinuity).toBe(false);
    // Las frases llanas del modo sencillo salen del golden REAL.
    const simple = diagnosticsSimpleLines(diagnosticsGolden as never);
    expect(simple.length).toBeGreaterThan(0);
    // T3b 4b-3 (D6 A): el título es un texto con código.
    expect(simple[0]).toContain(uiText(report.findings[0].title, ES));
    // Y el detalle del modo avanzado también (código, evidencia, hecho).
    const detail = diagnosticsDetailLines(diagnosticsGolden as never);
    expect(detail.join(" ")).toContain("PORT_IN_USE");
    expect(detail.join(" ")).toContain("secuencias 12, 13");
  });

  it("formatModelSize formatea tamaños del golden sin inventar cifras", () => {
    expect(formatModelSize(21474836480)).toBe("20 GB");
    expect(formatModelSize(null)).toBe("no legible");
  });
});

describe("guardas de configuración guiada con formas sintéticas (aceptación y rechazo)", () => {
  it("isGuidedGpuExclusion acepta exclusiones bien formadas y rechaza las deformes", () => {
    expect(
      isGuidedGpuExclusion({
        index: 0,
        name: "NVIDIA GeForce RTX 4090",
        reason: ui("a.b.c"),
        simpleReason: ui("a.b.c"),
      }),
    ).toBe(true);
    expect(isGuidedGpuExclusion({ index: 0, name: null, reason: ui("a.b.c"), simpleReason: ui("a.b.c") })).toBe(
      true,
    );
    // Sin motivo técnico o sin motivo llano: no se pinta a medias.
    // T3b 4b-2: una frase suelta (o vacía) ya no es válida: código + datos.
    expect(isGuidedGpuExclusion({ index: 0, name: null, reason: "frase", simpleReason: ui("a.b.c") })).toBe(false);
    expect(isGuidedGpuExclusion({ index: 0, name: null, reason: ui("a.b.c"), simpleReason: "" })).toBe(false);
    expect(isGuidedGpuExclusion({ index: "0", name: null, reason: ui("a.b.c"), simpleReason: ui("a.b.c") })).toBe(
      false,
    );
    expect(isGuidedGpuExclusion({ index: 0, name: 5, reason: ui("a.b.c"), simpleReason: ui("a.b.c") })).toBe(
      false,
    );
    expect(isGuidedGpuExclusion({ index: 0, name: null, reason: ui("a.b.c") })).toBe(false);
    expect(isGuidedGpuExclusion(null)).toBe(false);
  });

  it("isCertainty reconoce SOLO el catálogo cerrado serializado por Rust", () => {
    expect(isCertainty("documented")).toBe(true);
    expect(isCertainty("estimated")).toBe(true);
    expect(isCertainty("prudentDefault")).toBe(true);
    // CORRECCIÓN 2 de T1.6B: `machineFact` (HECHO DEL EQUIPO: tamaños de
    // sección leídos de la cabecera, espacio libre del volumen, existencia
    // de los archivos elegidos) es un valor del contrato.
    expect(isCertainty("machineFact")).toBe(true);
    // Regresión del golden: «default» NO es un valor del contrato (Rust
    // serializa `PrudentDefault` como `prudentDefault`).
    expect(isCertainty("default")).toBe(false);
    expect(isCertainty("DOCUMENTED")).toBe(false);
    expect(isCertainty(5)).toBe(false);
  });

  it("isGuidedPlanLevel e isFitVerdict reconocen solo las formas de T1.6B", () => {
    expect(
      isGuidedPlanLevel({
        level: "vram",
        description: ui("a.b.c"),
        bytes: 22582132736,
        evidence: ui("common.data.literal", { text: "docs/configuration/index.md." }),
        certainty: "estimated",
      }),
    ).toBe(true);
    // Byte no estimable: `null` es forma válida (declarado, nunca inventado).
    expect(
      isGuidedPlanLevel({
        level: "ssd",
        description: ui("a.b.c"),
        bytes: null,
        evidence: ui("common.data.literal", { text: "sysinfo." }),
        certainty: "estimated",
      }),
    ).toBe(true);
    // Niveles y certezas fuera del catálogo: rechazo.
    expect(isGuidedPlanLevel({ level: "hdmi", description: ui("a.b.c"), bytes: null, evidence: ui("common.data.literal", { text: "e" }), certainty: "estimated" })).toBe(false);
    expect(isGuidedPlanLevel({ level: "ram", description: ui("a.b.c"), bytes: null, evidence: ui("common.data.literal", { text: "e" }), certainty: "medido" })).toBe(false);
    expect(isGuidedPlanLevel(null)).toBe(false);
    expect(isFitVerdict("cardsRamDisk")).toBe(true);
    expect(isFitVerdict("doesNotFit")).toBe(true);
    expect(isFitVerdict("unknown")).toBe(true);
    expect(isFitVerdict("cards")).toBe(true);
    expect(isFitVerdict("cardsRam")).toBe(true);
    expect(isFitVerdict("noFit")).toBe(false);
    expect(isFitVerdict(5)).toBe(false);
  });

  it("isGuidedMemoryPlan exige los tres niveles y sus piezas", () => {
    const level = {
      level: "vram",
      description: ui("a.b.c"),
      bytes: 1,
      evidence: ui("common.data.literal", { text: "e" }),
      certainty: "estimated",
    };
    expect(
      isGuidedMemoryPlan({
        levels: [level, { ...level, level: "ram" }, { ...level, level: "ssd" }],
        verdict: "cardsRamDisk",
        verdictSimple: ui("a.b.c"),
        estimate: ui("a.b.c"),
      }),
    ).toBe(true);
    // Menos de tres niveles o veredicto inventado: rechazo.
    expect(isGuidedMemoryPlan({ levels: [level], verdict: "cards", verdictSimple: ui("a.b.c"), estimate: ui("a.b.c") })).toBe(false);
    expect(
      isGuidedMemoryPlan({
        levels: [level, { ...level, level: "ram" }, { ...level, level: "ssd" }],
        verdict: "quizas",
        verdictSimple: ui("a.b.c"),
        estimate: ui("a.b.c"),
      }),
    ).toBe(false);
    expect(isGuidedMemoryPlan(null)).toBe(false);
  });

  it("isGuidedSuggestion rechaza formas incompletas o deformes", () => {
    expect(isGuidedSuggestion(null)).toBe(false);
    expect(isGuidedSuggestion({})).toBe(false);
    expect(
      isGuidedSuggestion({
        engineId: "basalt",
        engineName: "Basalt",
        installation: {
          exePath: "C:\\x\\basalt.exe",
          version: null,
          appManaged: true,
          ready: true,
          pending: [],
        },
        model: { name: "m.basalt", path: "C:\\m.basalt", folder: "C:\\", sizeBytes: null },
        profile: { id: "", name: "n" },
        entries: [
          {
            field: "name",
            label: ui("a.b.c"),
            value: ui("a.b.c"),
            explanation: ui("a.b.c"),
            certainty: "prudentDefault",
            evidence: ui("common.data.literal", { text: "fuente" }),
          },
        ],
        fit: {
          fits: true,
          weightsBytes: null,
          vramTotalBytes: null,
          ramAvailableBytes: null,
          usableBytes: null,
          kvPerTokenKnown: false,
          summary: ui("a.b.c"),
          estimate: ui("a.b.c"),
        },
        excludedGpus: [],
        simpleSummary: [ui("a.b.c")],
        warnings: [],
        suggestedAtMs: 1_700_000_000_000,
      }),
    ).toBe(true);
    // Una certeza fuera del catálogo invalida la sugerencia completa.
    expect(
      isGuidedSuggestion({
        engineId: "basalt",
        engineName: "Basalt",
        installation: {
          exePath: "C:\\x\\basalt.exe",
          version: null,
          appManaged: true,
          ready: true,
          pending: [],
        },
        model: { name: "m.basalt", path: "C:\\m.basalt", folder: "C:\\", sizeBytes: null },
        profile: { id: "", name: "n" },
        entries: [
          {
            field: "name",
            label: ui("a.b.c"),
            value: ui("a.b.c"),
            explanation: ui("a.b.c"),
            certainty: "default",
            evidence: ui("common.data.literal", { text: "fuente" }),
          },
        ],
        fit: {
          fits: true,
          weightsBytes: null,
          vramTotalBytes: null,
          ramAvailableBytes: null,
          usableBytes: null,
          kvPerTokenKnown: false,
          summary: ui("a.b.c"),
          estimate: ui("a.b.c"),
        },
        excludedGpus: [],
        simpleSummary: [ui("a.b.c")],
        warnings: [],
        suggestedAtMs: 1_700_000_000_000,
      }),
    ).toBe(false);
  });

  it("asGuidedSetupError rechaza formas que no son el error estructurado", () => {
    expect(asGuidedSetupError(null)).toBeNull();
    expect(asGuidedSetupError("texto")).toBeNull();
    expect(asGuidedSetupError({ code: 5, message: "m" })).toBeNull();
    expect(asGuidedSetupError({ message: "m" })).toBeNull();
    // T3b 4b-3 (D6 A): el mensaje es un texto con código; una frase suelta
    // ya no es la forma del error.
    expect(asGuidedSetupError({ code: "exeMissing", message: "" })).toBeNull();
    const message = ui("guided.error.exeMissing", { path: "basalt.exe" });
    expect(asGuidedSetupError({ code: "exeMissing", message })).toEqual({ code: "exeMissing", message });
  });

  it("guidedSetupErrorSimpleMessage da frase llana a cada código y genérica al resto", () => {
    expect(guidedSetupErrorSimpleMessage({ code: "exeMissing", message: "técnico" })).toBe(
      "No encontramos el motor que elegiste. Revisa que la instalación siga en su carpeta.",
    );
    expect(guidedSetupErrorSimpleMessage({ code: "noFreePort", message: "técnico" })).toBe(
      "No hay un puerto libre ahora mismo. Cierra otros programas que escuchen en la red o vuelve a intentarlo.",
    );
    // Código desconocido: se declara el mensaje real (nunca se inventa uno).
    expect(guidedSetupErrorSimpleMessage({ code: "futuro", message: "mensaje real" })).toBe(
      "mensaje real",
    );
  });
});
