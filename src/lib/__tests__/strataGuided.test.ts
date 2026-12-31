/**
 * Pruebas de las funciones puras del asistente de Strata (CORRECCIÓN 3
 * T1.7B): cabecera/estado del medidor de descarga (tramo final lento,
 * espera al servidor), tiempo restante y silencio (siempre estimaciones
 * etiquetadas, nunca cifras inventadas), procedencia del progreso y plan
 * de tarjetas (anulación avanzada + comparación con la run config).
 *
 * Sin IPC y sin motores: solo lógica pura (espejo del backend:
 * `StrataDownloadPhase`, `StrataDownloadState`, `plan_cards` y el flag
 * documentado `--gpu N`). La velocidad de descarga ya NO se calcula con
 * muestras de eventos en la interfaz: la mide el backend (media móvil de
 * ~5 s de los contadores de E/S del job de la descarga).
 */
import { describe, expect, it } from "vitest";
import type { StrataCardPlanDto, StrataDownloadProgressDto } from "../strataModels";
import {
  STRATA_DOWNLOAD_PHASE_LABEL,
  STRATA_DOWNLOAD_SILENCE_MS,
  buildStrataProposal,
  formatStrataBytesGb,
  formatStrataProgress,
  formatStrataRemaining,
  formatStrataSpeed,
  strataCardsMismatch,
  strataDownloadErrorSimpleMessage,
  strataDownloadHeading,
  strataDownloadProvenance,
  strataEffectiveGpuIndex,
  strataRemainingMs,
  strataSilenceNotice,
  strataWaitingDetail,
} from "../strataGuided";
import { EN } from "../../i18n";
import { ui } from "../../i18n/__tests__/englishKit";

/** Plan ficticio: una tarjeta (la principal que recomienda Strata). */
const PLAN_SINGLE: StrataCardPlanDto = {
  mode: "single",
  gpuIndex: 1,
  gpuName: "RTX 5060 Ti",
  gpuVramGb: 16,
  requirementGb: 12,
  reason: ui("strata.cards.primary", {
    requirementGb: 12,
    card: ui("strata.card.named", { name: "RTX 5060 Ti", number: 2 }),
    vramGb: 16,
  }),
  certainty: "machineFact",
};

/** Plan ficticio: varias tarjetas (el requisito no cabe en una). */
const PLAN_MULTIPLE: StrataCardPlanDto = {
  ...PLAN_SINGLE,
  mode: "multiple",
};

/** Plan ficticio: sin tarjetas legibles (no hay principal que exponer). */
const PLAN_NO_CARDS: StrataCardPlanDto = {
  ...PLAN_MULTIPLE,
  gpuIndex: null,
  gpuName: null,
  gpuVramGb: null,
};

describe("fases de la descarga (etiquetas llanas)", () => {
  it("todas las fases del backend tienen etiqueta llana (sin jerga)", () => {
    expect(Object.keys(STRATA_DOWNLOAD_PHASE_LABEL).sort()).toEqual([
      "configuring",
      "downloading",
      "draft",
      "installing",
      "preparing",
      "verifying",
    ]);
    expect(STRATA_DOWNLOAD_PHASE_LABEL.downloading).toBe("Descargando el modelo");
    expect(STRATA_DOWNLOAD_PHASE_LABEL.verifying).toBe("Comprobando el archivo");
    expect(STRATA_DOWNLOAD_PHASE_LABEL.draft).toBe("Bajando el acelerador");
    expect(STRATA_DOWNLOAD_PHASE_LABEL.preparing).toBe("Preparando");
    // Ninguna etiqueta lleva jerga del instalador (la etiqueta cruda la
    // muestra la interfaz aparte, como dato del instalador).
    for (const label of Object.values(STRATA_DOWNLOAD_PHASE_LABEL)) {
      expect(label).not.toMatch(/jsonl|serve|run config|HIP|safetensors/i);
    }
  });

  it("el plazo de silencio es de 2 min y el aviso declara los minutos enteros", () => {
    expect(STRATA_DOWNLOAD_SILENCE_MS).toBe(120_000);
    expect(strataSilenceNotice(120_000)).toBe(
      "Sin noticias del descargador desde hace 2 min…",
    );
    expect(strataSilenceNotice(125_000)).toBe(
      "Sin noticias del descargador desde hace 2 min…",
    );
    expect(strataSilenceNotice(3_600_000)).toBe(
      "Sin noticias del descargador desde hace 60 min…",
    );
  });
});

describe("estado del medidor de descarga (cabecera llana, CORRECCIÓN 3 T1.7B)", () => {
  it("el tramo final y la espera al servidor tienen frase propia; el resto usa la fase", () => {
    expect(
      strataDownloadHeading("finishing", STRATA_DOWNLOAD_PHASE_LABEL.downloading),
    ).toBe("Terminando la descarga (últimos trozos, va más lento)");
    expect(strataDownloadHeading("waiting", STRATA_DOWNLOAD_PHASE_LABEL.downloading)).toBe(
      "Esperando al servidor",
    );
    // Actividad normal y comprobación: la etiqueta de fase (la velocidad
    // de lectura diferencia «Comprobando el archivo» en el texto).
    expect(
      strataDownloadHeading("active", STRATA_DOWNLOAD_PHASE_LABEL.downloading),
    ).toBe("Descargando el modelo");
    expect(strataDownloadHeading("verifying", STRATA_DOWNLOAD_PHASE_LABEL.verifying)).toBe(
      "Comprobando el archivo",
    );
    // Sin instantánea (aún no hay estado): la fase también.
    expect(strataDownloadHeading(null, "Preparando")).toBe("Preparando");
  });

  it("el detalle de espera declara los segundos enteros sin actividad medida", () => {
    expect(strataWaitingDetail(10_400)).toBe("sin actividad medida desde hace 10 s");
    expect(strataWaitingDetail(0)).toBe("sin actividad medida desde hace 0 s");
    // Nunca negativo (la referencia puede quedar por delante del reloj).
    expect(strataWaitingDetail(-5_000)).toBe("sin actividad medida desde hace 0 s");
  });
});

describe("velocidad, tiempo restante y cifras (estimaciones etiquetadas)", () => {
  it("la velocidad se formatea en MB decimales con coma es-ES", () => {
    expect(formatStrataSpeed(100_000_000)).toBe("100 MB/s");
    expect(formatStrataSpeed(12_300_000)).toBe("12,3 MB/s");
    expect(formatStrataSpeed(500_000)).toBe("0,5 MB/s");
  });

  it("una cifra de bytes se formatea como GB decimales con coma es-ES", () => {
    expect(formatStrataBytesGb(12_400_000_000)).toBe("12,4 GB");
    expect(formatStrataBytesGb(0)).toBe("0,0 GB");
    expect(formatStrataBytesGb(1_700_000)).toBe("0,0 GB");
  });

  it("el tiempo restante se calcula a una velocidad dada (null si no es calculable)", () => {
    expect(strataRemainingMs(100_000_000, 500_000_000, 10_500_000_000)).toBe(100_000);
    // Velocidad no calculable o nada por descargar: null (nunca «0 s»).
    expect(strataRemainingMs(0, 500_000_000, 10_500_000_000)).toBeNull();
    expect(strataRemainingMs(100_000_000, 10_500_000_000, 10_500_000_000)).toBeNull();
  });

  it("el tiempo restante se formatea en es-ES (s / min / h)", () => {
    expect(formatStrataRemaining(45_000)).toBe("45 s");
    expect(formatStrataRemaining(100_000)).toBe("1 min 40 s");
    expect(formatStrataRemaining(60_000)).toBe("1 min");
    expect(formatStrataRemaining(3_600_000)).toBe("1 h");
    expect(formatStrataRemaining(3_720_000)).toBe("1 h 2 min");
  });

  it("el progreso real se formatea en GB decimales (total 0 → solo lo hecho)", () => {
    expect(formatStrataProgress(5_250_000_000, 10_500_000_000)).toBe("5,3 de 10,5 GB");
    expect(formatStrataProgress(500_000_000, 0)).toBe("0,5 GB");
  });
});

describe("procedencia del progreso (modo avanzado, CORRECCIÓN 3 T1.7B)", () => {
  const progress = (
    overrides: Partial<StrataDownloadProgressDto> = {},
  ): StrataDownloadProgressDto => ({
    phase: "downloading",
    state: "active",
    label: "modelo",
    doneBytes: 12_300_000_000,
    totalBytes: 17_600_000_000,
    doneSource: "estimated",
    observedAtMs: 10_000,
    lastEventDoneBytes: 300_000_000,
    lastEventAtMs: 5_000,
    measuredWriteBytes: 12_400_000_000,
    measuredReadBytes: 100_000_000,
    measuredAtMs: 10_000,
    writeSpeedBytesPerSec: 45_000_000,
    readSpeedBytesPerSec: 0,
    lastActivityMs: 10_000,
    ...overrides,
  });

  it("sin instantánea no hay procedencia que mostrar", () => {
    expect(strataDownloadProvenance(null)).toEqual([]);
  });

  it("los tres valores con la regla aplicada declaran su procedencia", () => {
    const lines = strataDownloadProvenance(progress());
    // Bytes CRUDOS del último evento real de Strata.
    expect(lines.some((line) => line.includes("Último evento de Strata") && line.includes("0,3 de 17,6 GB"))).toBe(true);
    // Bytes medidos por el sistema (job del proceso: todo el árbol).
    expect(
      lines.some((line) => line.includes("Medido por el sistema") && line.includes("12,4 GB") && line.includes("0,1 GB")),
    ).toBe(true);
    // Progreso MOSTRADO (CORRECCIÓN 3b): máximo entre evento y medida,
    // acotado al total, monotónico (manda la medida cuando es mayor).
    expect(
      lines.some(
        (line) =>
          line.includes("Progreso mostrado: 12,3 de 17,6 GB") &&
          line.includes("manda la medida del sistema") &&
          line.includes("la barra nunca retrocede"),
      ),
    ).toBe(true);
    // Con el evento como término mayor, la línea dice que manda el evento
    // (la barra nunca retrocede igualmente).
    const real = strataDownloadProvenance(progress({ doneSource: "strataEvent" }));
    expect(
      real.some(
        (line) =>
          line.includes("Progreso mostrado: 12,3 de 17,6 GB") &&
          line.includes("manda el evento de Strata") &&
          line.includes("la barra nunca retrocede"),
      ),
    ).toBe(true);
  });

  it("sin evento real o sin medición se DECLARA (nunca se inventa)", () => {
    const noEvent = strataDownloadProvenance(progress({ lastEventAtMs: 0, lastEventDoneBytes: 0 }));
    expect(
      noEvent.some((line) => line.includes("Todavía no hay eventos reales")),
    ).toBe(true);
    const noMeasurement = strataDownloadProvenance(progress({ measuredAtMs: 0, measuredWriteBytes: 0, measuredReadBytes: 0 }));
    expect(
      noMeasurement.some((line) => line.includes("El sistema no está midiendo")),
    ).toBe(true);
  });
});

describe("mensajes llanos de la descarga por código estable", () => {
  it("cada código documentado tiene frase llana; lo desconocido viaja tal cual", () => {
    expect(strataDownloadErrorSimpleMessage("cancelled", "x")).toContain("cancelado");
    expect(strataDownloadErrorSimpleMessage("insufficientSpace", "x")).toContain("espacio");
    expect(strataDownloadErrorSimpleMessage("operationInProgress", "x")).toContain("otra operación");
    // Un código desconocido: el mensaje real del backend (no se inventa).
    expect(strataDownloadErrorSimpleMessage("algoRaro", "mensaje real")).toBe("mensaje real");
  });
});

describe("elección de tarjetas (plan + anulación avanzada)", () => {
  it("sin anulación se sigue la recomendación del plan", () => {
    expect(strataEffectiveGpuIndex(PLAN_SINGLE, null)).toBe(1);
    expect(strataEffectiveGpuIndex(PLAN_MULTIPLE, null)).toBeNull();
  });

  it("la anulación «una tarjeta» usa la principal del plan; «todas» → null", () => {
    expect(strataEffectiveGpuIndex(PLAN_MULTIPLE, "single")).toBe(1);
    expect(strataEffectiveGpuIndex(PLAN_SINGLE, "all")).toBeNull();
  });

  it("sin tarjetas legibles no hay principal que exigir (effective → null)", () => {
    expect(strataEffectiveGpuIndex(PLAN_NO_CARDS, "single")).toBeNull();
  });

  it("la comparación con la run config: null = se declara, nunca se reescribe a ciegas", () => {
    // Tarjetas actuales desconocidas: NO se reescribe (la config se usa
    // tal cual; no se afirma nada que no se pueda comprobar).
    expect(strataCardsMismatch(1, null)).toBe(false);
    expect(strataCardsMismatch(null, null)).toBe(false);
  });

  it("efectivo «una tarjeta (N)»: desajuste si la config no es exactamente [N]", () => {
    expect(strataCardsMismatch(1, [1])).toBe(false);
    expect(strataCardsMismatch(1, [0])).toBe(true);
    expect(strataCardsMismatch(1, [0, 1])).toBe(true);
  });

  it("efectivo «todas»: solo desajusta si la config es de UNA tarjeta", () => {
    // La política documentada de Strata con varias tarjetas reparte; si la
    // config ya las lleva varias, se asume idéntica.
    expect(strataCardsMismatch(null, [0, 1])).toBe(false);
    expect(strataCardsMismatch(null, [0, 1, 2])).toBe(false);
    expect(strataCardsMismatch(null, [1])).toBe(true);
  });
});

describe("propuesta del paso 3 con tarjetas", () => {
  const baseInput = {
    profileName: "Strata · prueba",
    modelLabel: "Tencent Hy4-Flash SQ-10",
    modelEvidence: ui("common.data.literal", { text: "docs/MODELS.md de la release v0.2.29" }),
    fitVerdict: "fits" as const,
    fitDetail: ui("strata.fit.gpuFits", {
      requirement: ui("strata.requirement.gpu", { gpuGb: 12 }),
      vramGb: 16,
    }),
    contextTokens: 32768,
    port: 8080,
  };

  it("el plan de tarjetas entra en las frases llanas y en las entradas (con certeza y fuente)", () => {
    const proposal = buildStrataProposal({
      ...baseInput,
      cardPlan: PLAN_SINGLE,
      cardsOverride: null,
    });
    const reason =
      "Usaremos una tarjeta: así el modelo responde más rápido. El requisito documentado es ~12 GB de GPU y la tarjeta principal que recomienda Strata (RTX 5060 Ti, tarjeta 2) tiene 16 GB. Las demás tarjetas se quedan sin usar para este modelo.";
    expect(proposal.simpleLines).toContain(reason);
    expect(proposal.simpleLines).toContain(
      "Requiere 12 GB de GPU (cifras documentadas); este equipo tiene 16 GB de VRAM dedicada.",
    );
    expect(proposal.entries.find((entry) => entry.field === "cards")?.explanation).toBe(reason);
    const cards = proposal.entries.find((entry) => entry.field === "cards");
    expect(cards).toBeDefined();
    expect(cards?.value).toContain("Una tarjeta");
    expect(cards?.certainty).toBe("machineFact");
    // La fuente declara de dónde sale la política (verificada de solo
    // lectura en el Control instalado).
    expect(cards?.evidence).toContain("gpu_roles.py");
  });

  it("T3b 4b-2: en inglés, el encaje y el motivo de las tarjetas también", () => {
    const proposal = buildStrataProposal({ ...baseInput, cardPlan: PLAN_SINGLE, cardsOverride: null }, EN);
    expect(proposal.simpleLines).toContain(
      "Needs 12 GB of GPU (documented figures); this computer has 16 GB of dedicated VRAM.",
    );
    expect(proposal.simpleLines.join(" ")).toContain("We will use one card: that way the model answers faster.");
    expect(proposal.simpleLines.join(" ")).not.toMatch(/[áéíóúñ¿¡«»]/i);
  });

  it("la anulación «todas» se refleja en el valor de la entrada", () => {
    const proposal = buildStrataProposal({
      ...baseInput,
      cardPlan: PLAN_SINGLE,
      cardsOverride: "all",
    });
    const cards = proposal.entries.find((entry) => entry.field === "cards");
    expect(cards?.value).toContain("Todas las tarjetas");
  });

  it("con una Radeon dice cuál es, sin número: a Strata no se le pasa (T11)", () => {
    const radeon = { ...PLAN_SINGLE, gpuIndex: null, gpuName: "AMD Radeon RX 6650 XT" };
    const proposal = buildStrataProposal({ ...baseInput, cardPlan: radeon, cardsOverride: null });
    const cards = proposal.entries.find((entry) => entry.field === "cards");
    expect(cards?.value).toBe("AMD Radeon RX 6650 XT");
  });
});
