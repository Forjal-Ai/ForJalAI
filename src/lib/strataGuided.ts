/**
 * Strata en el asistente «Configurar y arrancar» (T1.7B-3): lógica PURA de
 * la interfaz (sin IPC): etiquetas de motor, raíz de instalación derivada
 * del lanzador detectado, formato de las cifras de descarga (GB decimales
 * TAL CUAL los documenta la fuente; el progreso viaja en bytes reales del
 * instalador), mensajes llanos por código estable del backend y
 * recuperación de familia/modelo de un modelo ya presente frente al
 * catálogo documentado.
 *
 * Reglas del módulo:
 * - Ninguna cifra se recalcula: los GB del catálogo son los QUE DOCUMENTA LA
 *   FUENTE (`docs/MODELS.md` de la release citada por la fila); el progreso
 *   de descarga son bytes REALES del instalador de Strata.
 * - La recuperación de familia/modelo de un modelo ya presente es
 *   coincidencia EXACTA DETERMINISTA (sin parecido): el nombre o la
 *   etiqueta del modelo se comparan TAL CUAL —ignorando mayúsculas y
 *   plegando separadores de espacio/guión— con los selectores y etiquetas
 *   del catálogo documentado. Empate (varias filas) o cero coincidencias →
 *   `null` (no se adivina; se DECLARA).
 * - Los mensajes llanos cubren los códigos estables del backend
 *   (`STRATA_ERROR_CODES`); un código desconocido se declara con su
 *   mensaje real (nunca se inventa un diagnóstico).
 * - El modo sencillo no usa jerga: nada de «serve», «run config», «jsonl»,
 *   «feed» ni «HIP» (misma disciplina que T1.6/T1.7A).
 */

import { formatDecimal } from "./format";
import { formatTokens } from "./engine";
import type { CertaintyDto } from "./guidedSetup";
import type {
  StrataCardPlanDto,
  StrataCatalogRowDto,
  StrataDownloadPhaseDto,
  StrataDownloadProgressDto,
  StrataDownloadStateDto,
  StrataFitVerdictDto,
  StrataRunConfigDto,
} from "./strataModels";
import { ES, type I18n, type Language } from "../i18n";
import { MANAGED_ENGINE_LABEL } from "./supervisor";
import { uiText, type UiTextDto } from "./uiText";

/* ─────────────── Motores del asistente ─────────────── */

/** Motores que el asistente ofrece (los funcionales del registro). */
export type GuidedEngineId = "basalt" | "strata" | "llama-cpp";

/** Etiqueta legible de un motor (el registro los nombra así). */
export const GUIDED_ENGINE_LABEL: Record<GuidedEngineId, string> = {
  basalt: "Basalt",
  strata: "Strata",
  "llama-cpp": "llama.cpp",
};

/** Etiqueta de un motor; un identificador desconocido se muestra tal cual
 *  (nunca se renombra nada inventado). */
export function guidedEngineLabel(engineId: string): string {
  return (MANAGED_ENGINE_LABEL as Readonly<Record<string, string>>)[engineId] ?? engineId;
}

/* ─────────────── Raíz de la instalación de Strata ─────────────── */

/**
 * Raíz de la instalación de Strata a partir del lanzador detectado. El
 * entrypoint DECLARADO por el manifiesto de Strata es `bin/strata.cmd`: la
 * raíz es la carpeta que contiene `bin` (las instalaciones de la app y del
 * Terminal comparten esa disposición; el runtime incluido vive en
 * `<raíz>\python\python.exe` + `<raíz>\strata.py` y el arranque lo
 * revalida contra el sistema real).
 *
 * `null` = no derivable (otras disposiciones, p. ej. la aplicación oficial
 * NSIS): se DECLARA, nunca se adivina una ruta.
 */
export function strataInstallRootFromExe(exePath: string): string | null {
  const segments = exePath.split(/[\\/]/).filter((segment) => segment.length > 0);
  if (segments.length < 3) return null;
  const launcher = segments[segments.length - 1]!.toLowerCase();
  const binDir = segments[segments.length - 2]!.toLowerCase();
  if (launcher !== "strata.cmd" || binDir !== "bin") return null;
  const root = segments.slice(0, -2).join("\\");
  // La raíz debe ser absoluta (la validación del backend lo exige); sin
  // unidad de disco no se deriva nada.
  return /^[A-Za-z]:\\/.test(root) ? root : null;
}

/* ─────────────── Formato de cifras ─────────────── */

/**
 * Formatea una cifra de GB DECIMALES tal cual la documenta la fuente
 * (estilo es-ES con coma decimal; un decimal). `null` → «sin cifras
 * documentadas» (declarado, nunca «0 GB»).
 */
export function formatStrataGb(gb: number | null, i18n: I18n = ES): string {
  if (gb === null) return i18n.t.guided.noDocumentedFigures;
  return `${formatDecimal(gb, 1, i18n.language)} GB`;
}

/**
 * Formatea el progreso REAL de una descarga (bytes del instalador de
 * Strata): «X de Y GB» (GB decimales). Total desconocido (0) → solo lo
 * hecho; nunca se inventa un porcentaje.
 */
export function formatStrataProgress(doneBytes: number, totalBytes: number, i18n: I18n = ES): string {
  const gib = (bytes: number): string => formatDecimal(bytes / 1_000_000_000, 1, i18n.language);
  if (totalBytes > 0) {
    return i18n.t.start.gbOf(gib(doneBytes), gib(totalBytes));
  }
  return `${gib(doneBytes)} GB`;
}

/** Etiqueta LLANA de la fase de una descarga (CORRECCIÓN 2 T1.7B; espejo de
 *  las fases del backend `StrataDownloadPhase`): la interfaz muestra la fase
 *  en vez de quedarse con la última etiqueta cruda del instalador. */
export const STRATA_DOWNLOAD_PHASE_LABEL: Readonly<Record<StrataDownloadPhaseDto, string>> =
  ES.t.start.strataPhase;

/** Cabecera del bloque de descarga según el ESTADO del medidor (CORRECCIÓN
 *  3 T1.7B; espejo del backend `StrataDownloadState`, derivado de datos
 *  reales): el tramo final lento y la espera al servidor tienen su propia
 *  frase llana (evidencia real 2026-12-13: dos descargas se quedaron largo
 *  rato en el 97–98 % con una sola conexión —la distribución documentada de
 *  Strata deja una conexión por trozo pendiente—); el resto usa la etiqueta
 *  de fase. `state === null` (aún no hay instantánea) → la fase también. */
export function strataDownloadHeading(
  state: StrataDownloadStateDto | null,
  phaseLabel: string,
  i18n: I18n = ES,
): string {
  switch (state) {
    case "finishing":
      return i18n.t.guided.headingFinishing;
    case "waiting":
      return i18n.t.guided.headingWaiting;
    default:
      return phaseLabel;
  }
}

/** Detalle de la espera medida (CORRECCIÓN 3 T1.7B): cuánto lleva sin
 *  actividad MEDIDA (segundos enteros: los contadores los mide el
 *  backend; la interfaz no inventa la cifra). */
export function strataWaitingDetail(idleMs: number, i18n: I18n = ES): string {
  return i18n.t.guided.waitingDetail(Math.max(0, Math.floor(idleMs / 1000)));
}

/** Silencio tolerado del descargador antes de DECLARARLO (ms): si los
 *  contadores de E/S medidos por el sistema no avanzan durante este plazo,
 *  la interfaz lo dice («Sin noticias del descargador…») en vez de quedarse
 *  congelada. CORRECCIÓN 3 T1.7B: la referencia es la actividad MEDIDA
 *  (`lastActivityMs` del backend), no los eventos de Strata: si los
 *  contadores avanzan, NUNCA se declara «sin noticias» (la descarga puede
 *  estar avanzando a plena velocidad con el instalador callado —evidencia
 *  real 2026-12-12/13—). Sin medición disponible, la interfaz cae a la
 *  referencia de eventos (declarada). Alineado con el propio aviso del
 *  instalador de Strata (120 s sin bytes nuevos). */
export const STRATA_DOWNLOAD_SILENCE_MS = 120_000;

/** Aviso de silencio del descargador (es-ES; los minutos son enteros):
 *  «Sin noticias del descargador desde hace 2 min…». */
export function strataSilenceNotice(silenceMs: number, i18n: I18n = ES): string {
  return i18n.t.guided.silenceNotice(Math.floor(silenceMs / 60_000));
}

/** Ventana de muestreo de la velocidad… ELIMINADA (CORRECCIÓN 3 T1.7B):
 *  la velocidad la mide el BACKEND (media móvil de ~5 s de los contadores
 *  de E/S del job de la descarga, medidos por el kernel); la interfaz solo
 *  la muestra. Las muestras de eventos del instalador eran la fuente de la
 *  velocidad congelada (eventos cada 1–2 min con la descarga avanzada). */

/** Formatea una cifra de bytes como GB decimales («12,3 GB»; mismo
 *  criterio que los GB del catálogo y del progreso). */
export function formatStrataBytesGb(bytes: number, language: Language = "es"): string {
  return `${formatDecimal(bytes / 1_000_000_000, 1, language)} GB`;
}

/** Velocidad de descarga en bytes/segundo… LA MID EL BACKEND
 *  (`writeSpeedBytesPerSec`/`readSpeedBytesPerSec` de la instantánea:
 *  media móvil de ~5 s de los contadores de E/S del job). La interfaz solo
 *  la formatea (`formatStrataSpeed`) y la etiqueta como estimación. */

/** Procedencia del progreso mostrado (modo avanzado, CORRECCIÓN 3
 *  T1.7B + 3b): los TRES valores con la regla aplicada —bytes del último
 *  evento REAL de Strata, bytes medidos por el sistema (contadores de E/S
 *  del job de la descarga) y el progreso MOSTRADO (máximo entre el mayor
 *  evento y la medida, acotado al total, monotónico)—. Una línea por
 *  aspecto; `null` = sin instantánea (la interfaz no muestra el bloque). */
export function strataDownloadProvenance(
  progress: StrataDownloadProgressDto | null,
  i18n: I18n = ES,
): string[] {
  if (progress === null) return [];
  const t = i18n.t.guided;
  const lines: string[] = [];
  // Bytes CRUDOS del último evento real de Strata (lo que dijo la última
  // vez; la regla usa el MAYOR done_bytes de la fase).
  if (progress.lastEventAtMs > 0) {
    lines.push(
      t.provLastEvent(
        formatStrataProgress(progress.lastEventDoneBytes, progress.totalBytes, i18n),
      ),
    );
  } else {
    lines.push(t.provNoEvents);
  }
  // Bytes medidos por el sistema (job del proceso: todo el árbol).
  if (progress.measuredAtMs > 0) {
    lines.push(
      t.provMeasured(
        formatStrataBytesGb(progress.measuredWriteBytes, i18n.language),
        formatStrataBytesGb(progress.measuredReadBytes, i18n.language),
      ),
    );
  } else {
    lines.push(t.provNotMeasured);
  }
  // Progreso MOSTRADO (CORRECCIÓN 3b): máximo entre el mayor evento y la
  // medida, acotado al total; MONOTÓNICO (nunca retrocede: un evento
  // repetido o menor no baja la barra).
  const shown = formatStrataProgress(progress.doneBytes, progress.totalBytes, i18n);
  lines.push(
    progress.doneSource === "estimated" ? t.provShownMeasured(shown) : t.provShownEvent(shown),
  );
  return lines;
}

/** Formatea una velocidad en bytes/segundo como «12,3 MB/s» (MB decimales;
 *  mismo criterio que los GB del catálogo). 0 → «0 MB/s»… no: el llamante
 *  NO pregunta por velocidades no calculables (nunca se inventa una cifra). */
export function formatStrataSpeed(bytesPerSecond: number, language: Language = "es"): string {
  const mb = bytesPerSecond / 1_000_000;
  return `${formatDecimal(mb, mb >= 100 ? 0 : 1, language)} MB/s`;
}

/** Tiempo restante ESTIMADO (ms) a una velocidad dada; `null` si no es
 *  calculable (velocidad 0 o nada por descargar). */
export function strataRemainingMs(
  bytesPerSecond: number,
  doneBytes: number,
  totalBytes: number,
): number | null {
  if (bytesPerSecond <= 0 || totalBytes <= doneBytes) return null;
  return ((totalBytes - doneBytes) / bytesPerSecond) * 1000;
}

/** Formatea un tiempo restante en ms como «45 s», «8 min 12 s» o «1 h 5
 *  min» (es-ES). */
export function formatStrataRemaining(ms: number): string {
  const totalSeconds = Math.max(0, Math.round(ms / 1000));
  if (totalSeconds < 60) return `${totalSeconds} s`;
  const totalMinutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (totalMinutes < 60) {
    return seconds === 0 ? `${totalMinutes} min` : `${totalMinutes} min ${seconds} s`;
  }
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  return minutes === 0 ? `${hours} h` : `${hours} h ${minutes} min`;
}

/* ─────────────── Tarjetas (CORRECCIÓN 2 T1.7B) ─────────────── */

/** Elección de tarjetas del modo avanzado: `null` = seguir la recomendación
 *  del plan (modo guiado). */
export type StrataCardsOverride = "single" | "all" | null;

/** El índice de tarjeta efectivo (índice nvidia-smi) según el plan y la
 *  elección avanzada: `null` = «todas» (el instalador aplica su política
 *  documentada). */
export function strataEffectiveGpuIndex(
  plan: StrataCardPlanDto,
  override: StrataCardsOverride,
): number | null {
  const mode = override ?? (plan.mode === "single" ? "single" : "all");
  return mode === "single" ? plan.gpuIndex : null;
}

/** ¿Hace falta reescribir la run config? (CORRECCIÓN 2 T1.7B): comparación
 *  PURE contra las tarjetas QUE ESCRIBE LA CONFIG (numeración nvidia-smi).
 *  - Tarjetas actuales desconocidas (`null`): NO se reescribe (la config se
 *    usa tal cual; no se afirma nada que no se pueda comprobar).
 *  - Efectivo «una tarjeta (N)»: desajuste si la config no es exactamente
 *    `[N]`.
 *  - Efectivo «todas»: desajuste solo si la config es de UNA tarjeta (la
 *    política documentada de Strata con varias tarjetas reparte; si la
 *    config ya las lleva varias, se asume idéntica —la recomendación de
 *    roles es determinista para las mismas tarjetas—). */
export function strataCardsMismatch(
  effectiveGpuIndex: number | null,
  currentGpu: number[] | null,
): boolean {
  if (currentGpu === null) return false;
  if (effectiveGpuIndex === null) {
    return currentGpu.length === 1;
  }
  return !(currentGpu.length === 1 && currentGpu[0] === effectiveGpuIndex);
}

/* ─────────────── Veredictos de encaje del catálogo ─────────────── */

/** Etiqueta llana del veredicto de encaje (espejo del código cerrado). */
export const STRATA_FIT_LABEL: Readonly<Record<StrataFitVerdictDto, string>> = ES.t.guided.fit;

/** Cómo va un modelo que YA está en el equipo: el que no cabe entero en la
 *  tarjeta se puede usar con el resto en la RAM, como dice «Modelos». Para
 *  descargar uno manda `fit`: así no se propone. */
export function presentFit({ fit }: StrataCatalogRowDto): {
  verdict: StrataFitVerdictDto;
  detail: UiTextDto;
} {
  return fit.shared === null
    ? { verdict: fit.fit, detail: fit.fitDetail }
    : { verdict: "fits", detail: fit.shared };
}

/**
 * Agrupa y ordena el catálogo documentado para el modo sencillo: primero
 * los que CABEN (ordenados por tamaño de descarga, sin cifras al final),
 * después los SIN VERIFICAR (mismo criterio) y al final los que NO CABEN
 * (la interfaz los pliega). Ninguna fila se descarta: todas se muestran.
 */
export function groupStrataCatalogRows(rows: readonly StrataCatalogRowDto[]): {
  fitting: StrataCatalogRowDto[];
  unverified: StrataCatalogRowDto[];
  notFitting: StrataCatalogRowDto[];
} {
  const bySize = (a: StrataCatalogRowDto, b: StrataCatalogRowDto): number => {
    const sizeA = a.fit.downloadTotalGb ?? Number.POSITIVE_INFINITY;
    const sizeB = b.fit.downloadTotalGb ?? Number.POSITIVE_INFINITY;
    return sizeA - sizeB;
  };
  return {
    fitting: rows.filter((row) => row.fit.fit === "fits").sort(bySize),
    unverified: rows.filter((row) => row.fit.fit === "unverified").sort(bySize),
    notFitting: rows.filter((row) => row.fit.fit === "doesNotFit").sort(bySize),
  };
}

/* ─────────────── Recuperación de familia/modelo ─────────────── */

/**
 * Normalización DETERMINISTA para comparar nombres: minúsculas + plegado
 * de secuencias de espacio/guión en un guión. Los subrayados se
 * conservan (son parte de los selectores documentados, p. ej. `Q2_0`).
 */
function normalizeModelName(value: string): string {
  return value.trim().toLowerCase().replace(/[\s-]+/g, "-");
}

/**
 * Recupera la fila del catálogo documentado correspondiente a un modelo ya
 * presente (run config del escaneo): coincidencia EXACTA del nombre del
 * modelo o de la etiqueta del archivo con el selector o la etiqueta de una
 * fila (normalización determinista de arriba; SIN parecido).
 *
 * `null` = cero coincidencias o empate (varias filas): no se adivina; la
 * interfaz lo DECLARA y no ofrece configurar ese modelo.
 */
export function resolveStrataRunConfigRow(
  runConfig: StrataRunConfigDto,
  rows: readonly StrataCatalogRowDto[],
): StrataCatalogRowDto | null {
  const candidates: string[] = [];
  if (runConfig.modelName !== null) candidates.push(normalizeModelName(runConfig.modelName));
  candidates.push(normalizeModelName(runConfig.tag));
  if (candidates.length === 0) return null;
  const matches = rows.filter((row) => {
    const targets = [normalizeModelName(row.model), normalizeModelName(row.label)];
    return candidates.some((candidate) => targets.includes(candidate));
  });
  return matches.length === 1 ? matches[0]! : null;
}

/* ─────────────── Mensajes llanos de la descarga ─────────────── */

/**
 * Frase llana para el rechazo de una descarga según su código estable
 * (modo sencillo). Códigos desconocidos → el mensaje real del backend
 * (nunca se inventa un diagnóstico).
 */
export function strataDownloadErrorSimpleMessage(
  code: string,
  message: string,
  i18n: I18n = ES,
): string {
  return i18n.t.guided.downloadErrors[code] ?? message;
}

/* ─────────────── Propuesta del paso 3 (solo lo documentado) ─────────────── */

/** Contexto por defecto prudente de la app (decisión 73: 32k dentro del
 *  rango documentado 8K–512K de `TERMINAL_LAUNCH.md`). */
export const STRATA_DEFAULT_CONTEXT_TOKENS = 32_768;
/** Rango de contexto documentado (pantalla Context de Strata). */
export const STRATA_CONTEXT_MIN_TOKENS = 8_192;
export const STRATA_CONTEXT_MAX_TOKENS = 524_288;
/** Puerto propuesto: primero del rango 8080–8180 de la app (misma política
 *  que Basalt). La comprobación REAL de puerto libre la hace el backend al
 *  arrancar (preflight con la tabla de conexiones del sistema): la interfaz
 *  NO puede verificarla por IPC, así que la certeza del valor es
 *  «Valor por defecto prudente», NUNCA «Hecho del equipo» (desvío declarado
 *  respecto del texto de la decisión 73). */
export const STRATA_DEFAULT_PORT = 8_080;

/** Una entrada de la propuesta del paso 3 (mismo estilo que Basalt). */
export interface StrataGuidedEntry {
  field: string;
  label: string;
  value: string;
  explanation: string;
  certainty: CertaintyDto;
  evidence: string;
}

/** Entrada del constructor de la propuesta. */
export interface StrataProposalInput {
  /** Nombre de perfil propuesto (editable en avanzado). */
  profileName: string;
  /** Etiqueta legible del modelo (catálogo documentado). */
  modelLabel: string;
  /** Evidencia del modelo (fuente de la fila del catálogo). */
  /** Fuente de la fila del catálogo (T3b 4b-4: cita con código). */
  modelEvidence: UiTextDto;
  /** Veredicto de encaje de la fila (solo si la fila es del catálogo). */
  fitVerdict: StrataFitVerdictDto;
  /** Por qué legible del encaje (frase llana del backend). */
  fitDetail: UiTextDto;
  /** Contexto propuesto (tokens). */
  contextTokens: number;
  /** Puerto propuesto. */
  port: number;
  /** Plan de tarjetas del modelo en este equipo (CORRECCIÓN 2 T1.7B). */
  cardPlan: StrataCardPlanDto;
  /** Elección avanzada de tarjetas (`null` = seguir el plan). */
  cardsOverride: StrataCardsOverride;
}

/* Evidencia de la política de tarjetas (CORRECCIÓN 2 T1.7B): verificada de
 * solo lectura en el Control instalado. Texto en `t.guided.strata.cardsEvidence`. */

/**
 * Construye la propuesta del paso 3 con Strata: SOLO lo documentado (decisión
 * 73), cada valor con explicación y certeza. El contexto es el defecto
 * prudente dentro del rango documentado; el puerto, el primero del rango de
 * la app (la comprobación real de puerto libre la hace el preflight del
 * arranque —declarado—); el acceso, solo local (documentado). Los valores no
 * documentados por Strata NO se emiten (`--parallel`/`--kv`/`--mtp`/
 * `--drafting`/`--tune` quedan en sus defectos documentados). CORRECCIÓN 2
 * T1.7B: además, la elección de tarjetas (plan del backend + elección
 * avanzada si la hay).
 */
export function buildStrataProposal(
  input: StrataProposalInput,
  i18n: I18n = ES,
): {
  simpleLines: string[];
  entries: StrataGuidedEntry[];
} {
  const g = i18n.t.guided;
  const t = g.strata;
  const tokens = (value: number) => formatTokens(value, i18n);
  const contextRange = `${tokens(STRATA_CONTEXT_MIN_TOKENS)}–${tokens(STRATA_CONTEXT_MAX_TOKENS)}`;
  const simpleLines = [
    t.present(input.modelLabel),
    uiText(input.fitDetail, i18n),
    t.conversations(tokens(input.contextTokens), contextRange),
    t.localOnly,
    uiText(input.cardPlan.reason, i18n),
  ];
  const effectiveGpu = strataEffectiveGpuIndex(input.cardPlan, input.cardsOverride);
  const { mode, gpuIndex, gpuName } = input.cardPlan;
  const cardsValue =
    effectiveGpu !== null
      ? t.oneCardValue(gpuName, effectiveGpu + 1)
      : // La única de AMD: se sabe cuál es, pero no su número para Strata (T11).
        mode === "single" && gpuIndex === null && gpuName !== null
        ? gpuName
        : t.allCardsValue;
  const entries: StrataGuidedEntry[] = [
    {
      field: "name",
      label: g.profileName,
      value: input.profileName,
      explanation: t.nameExplanation,
      certainty: "prudentDefault",
      evidence: t.nameEvidence,
    },
    {
      field: "model",
      label: t.model,
      value: input.modelLabel,
      explanation: t.modelExplanation,
      certainty: "documented",
      evidence: uiText(input.modelEvidence, i18n),
    },
    {
      field: "cards",
      label: t.cards,
      value: cardsValue,
      explanation: uiText(input.cardPlan.reason, i18n),
      certainty: input.cardPlan.certainty,
      evidence: t.cardsEvidence,
    },
    {
      field: "context",
      label: g.contextTokens,
      value: tokens(input.contextTokens),
      explanation: t.contextExplanation,
      certainty: "prudentDefault",
      evidence: t.contextEvidence,
    },
    {
      field: "port",
      label: g.port,
      value: String(input.port),
      explanation: t.portExplanation,
      certainty: "prudentDefault",
      evidence: t.portEvidence,
    },
    {
      field: "access",
      label: t.access,
      value: t.accessValue,
      explanation: t.accessExplanation,
      certainty: "documented",
      evidence: t.accessEvidence,
    },
  ];
  return { simpleLines, entries };
}
