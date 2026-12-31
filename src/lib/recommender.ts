/**
 * Recomendador de UN motor + UN modelo (T2, fase 3): espejo del contrato de
 * `src-tauri/src/engines/recommender.rs` + wrapper del comando
 * `model_recommend` + respuestas recordadas del cuestionario.
 *
 * Reglas del módulo:
 * - La interfaz NO decide nada: envía las respuestas y muestra lo que el
 *   backend devuelve (recomendación, alternativas, motivos y fuentes).
 * - Las respuestas se recuerdan en `localStorage` con lectura tolerante: un
 *   contenido ilegible se ignora, nunca rompe la pantalla.
 */

import { invoke } from "@tauri-apps/api/core";
import { ES, type I18n, type Language } from "../i18n";
import { dateFormat, numberFormat } from "../i18n/format";
import { formatDecimal } from "./format";
import { isNullableUiText, isUiText, isUiTextArray, uiText, type UiTextDto } from "./uiText";
import { contractShapeMessage } from "./contractError";
import { BackendError, type BackendMessage } from "./contractError";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Usos que admite el recomendador. `images` se exige: solo propone modelos que las vean (T16). */
export type UseDto = "chat" | "coding" | "documents" | "agents" | "reasoning" | "images";

/** Los que se ofrecen. Sin marcar ninguno, «para todo»: qué cuenta entonces lo dice Rust. */
export const ALL_USES: readonly UseDto[] = [
  "chat",
  "coding",
  "documents",
  "agents",
  "reasoning",
  "images",
];

/** Preferencia entre rapidez y calidad. */
export type PreferenceDto = "fast" | "balanced" | "quality";

export const ALL_PREFERENCES: readonly PreferenceDto[] = ["fast", "balanced", "quality"];

/** Respuestas del cuestionario (sin usos = «para todo»). */
export interface AnswersDto {
  uses: UseDto[];
  preference: PreferenceDto;
}

/** Rapidez relativa declarada (regla 3), de más lenta a más rápida. */
export type SpeedTierDto = "withDiskReads" | "mostlyRam" | "cardsAndRam" | "allInCards";

/** ¿El motor sirve en este equipo? `unverified` = no se pudo comprobar. */
export type EngineStatusDto = "compatible" | "incompatible" | "unverified";

/** Qué hacer para obtener el modelo. */
export type ModelActionDto =
  | { kind: "basaltPack"; packId: string }
  | { kind: "strataModel"; family: string; model: string }
  /** GGUF para llama.cpp: se descarga con el mismo comando que los de Basalt.
   *  `visionPackId`: lo que le falta para ver, si se le van a enseñar imágenes. */
  | { kind: "ggufModel"; packId: string; visionPackId: string | null };

/** Un criterio con su valor y su fuente (Avanzado). Nombre y valor son
 *  códigos del backend (T3b 4b-1); la fuente es una cita. */
export interface CriterionDto {
  criterion: UiTextDto;
  value: UiTextDto;
  source: UiTextDto;
}

/** Velocidad medida en este equipo (mediana de las últimas respuestas de
 *  AI Workspace con esta variante). */
export interface MeasuredSpeedDto {
  variantId: string;
  /** Mediana en tokens/s (un decimal). */
  tokensPerSecond: number;
  /** Respuestas usadas. */
  answers: number;
  /** Mínimo de respuestas para que cuente. */
  minAnswers: number;
  /** ¿Llega al mínimo? Si no, solo se informa (Avanzado) y no cambia nada. */
  counts: boolean;
  /** Primera y última respuesta usadas (ms desde el epoch UNIX). */
  firstAtMs: number;
  lastAtMs: number;
}

/** Velocidad publicada por el autor de la ficha (nunca una cifra para este
 *  equipo: solo ordena entre modelos cuando `applies`). */
export interface PublishedSpeedDto {
  tokensPerSecond: number;
  /** Prueba de la ficha (código; se redacta en el idioma de la interfaz). */
  test: UiTextDto;
  /** Equipo y condición de la medición (código). */
  hardware: UiTextDto;
  source: UiTextDto;
  /** ¿Ordena en este equipo? (tarjeta de la misma familia y modelo entero
   *  en las tarjetas). */
  applies: boolean;
  /** Motivo cuando no ordena (fragmento tras «No se usa:»). */
  notAppliedReason: UiTextDto | null;
}

/** Una variante candidata (motor + modelo + versión del archivo). */
export interface CandidateDto {
  variantId: string;
  engineId: string;
  engineName: string;
  baseId: string;
  modelName: string;
  label: string;
  action: ModelActionDto;
  /** Bytes a descargar según la fuente; `null` = sin cifra. */
  downloadBytes: number | null;
  /** Parte de `downloadBytes` que no es el modelo; `null` = no separada. */
  extraDownloadBytes: number | null;
  present: boolean;
  presentPath: string | null;
  /** Avanzado: dónde está y con qué versión publicada coincide. */
  presentNote: UiTextDto | null;
  engineInstalled: boolean;
  engineStatus: EngineStatusDto;
  licenseName: string;
  licenseUrl: string;
  licenseStandardOpen: boolean;
  modelCard: string;
  eligible: boolean;
  /** Motivo llano por el que no se recomienda; `null` si es elegible. */
  exclusion: UiTextDto | null;
  speedTier: SpeedTierDto | null;
  speedPlain: UiTextDto | null;
  /** Velocidad medida en este equipo (manda sobre la regla relativa). */
  measured: MeasuredSpeedDto | null;
  /** Velocidad publicada por el autor (medido aquí > publicado > regla). */
  published: PublishedSpeedDto | null;
  /** ¿El motor está hecho solo para la arquitectura de la tarjeta? */
  engineForCard: boolean;
  /** Tamaño declarado (miles de millones de parámetros); `null` = sin dato. */
  declaredBillions: number | null;
  /** Respuestas completas guardadas con esta variante en este equipo. */
  answersHere: number;
  /** ¿Encaje comprobado del todo? (Basalt y llama.cpp: modelo + memoria de la
   *  conversación; Strata: requisito documentado por su autor). */
  fitComplete: boolean;
  /** Puesto entre las opciones (1 = la recomendada) si es la versión elegida
   *  de su modelo; `null` = otra versión que no compite, o excluida. */
  rank: number | null;
  usesScore: number;
  reasons: UiTextDto[];
  cautions: UiTextDto[];
  /** Memoria que pide (estimación en Basalt y llama.cpp; cifra de su autor en Strata);
   *  `null` = sin cifra. */
  memoryPlain: UiTextDto | null;
  /** Contexto con el que se pondrá en marcha, en tokens y en páginas
   *  aproximadas; los dos `null` = no se sabe. */
  contextTokens: number | null;
  contextPages: number | null;
  /** Solo en las alternativas: en qué se diferencia de la recomendación
   *  (partes en orden; se redacta con `differenceText`). */
  difference: UiTextDto[] | null;
  evidence: CriterionDto[];
}

/** Modelo que la app no ofrece, con su motivo y su fuente. */
export interface ExcludedModelDto {
  what: string;
  reason: UiTextDto;
  source: UiTextDto;
}

/** Resultado del recomendador. */
export interface RecommendationDto {
  knowledgeVersion: string;
  knowledgeGatheredOn: string;
  answers: AnswersDto;
  effectiveUses: UseDto[];
  recommended: CandidateDto | null;
  alternatives: CandidateDto[];
  noneReason: UiTextDto | null;
  ranking: CandidateDto[];
  rules: UiTextDto[];
  excludedModels: ExcludedModelDto[];
}

/** Rechazo del comando (`{code, message}`). */
export interface RecommendCommandErrorDto {
  code: string;
  message: UiTextDto;
}

/* ─────────────── Guardas ─────────────── */

const SPEED_TIERS: readonly string[] = ["withDiskReads", "mostlyRam", "cardsAndRam", "allInCards"];
const ENGINE_STATUSES: readonly string[] = ["compatible", "incompatible", "unverified"];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNullablePositive(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isInteger(value) && value > 0);
}

function isNullableString(value: unknown): boolean {
  return value === null || typeof value === "string";
}

export function isUse(value: unknown): value is UseDto {
  return typeof value === "string" && (ALL_USES as readonly string[]).includes(value);
}

export function isPreference(value: unknown): value is PreferenceDto {
  return typeof value === "string" && (ALL_PREFERENCES as readonly string[]).includes(value);
}

export function isAnswers(value: unknown): value is AnswersDto {
  return (
    isRecord(value) &&
    Array.isArray(value.uses) &&
    value.uses.every(isUse) &&
    isPreference(value.preference)
  );
}

export function isModelAction(value: unknown): value is ModelActionDto {
  if (!isRecord(value)) return false;
  const isId = (id: unknown) => typeof id === "string" && id !== "";
  if (value.kind === "basaltPack") return isId(value.packId);
  if (value.kind === "ggufModel") {
    return isId(value.packId) && (value.visionPackId === null || isId(value.visionPackId));
  }
  if (value.kind === "strataModel") {
    return (
      typeof value.family === "string" &&
      value.family !== "" &&
      typeof value.model === "string" &&
      value.model !== ""
    );
  }
  return false;
}

export function isCriterion(value: unknown): value is CriterionDto {
  return (
    isRecord(value) &&
    isUiText(value.criterion) &&
    isUiText(value.value) &&
    isUiText(value.source)
  );
}

export function isMeasuredSpeed(value: unknown): value is MeasuredSpeedDto {
  return (
    isRecord(value) &&
    typeof value.variantId === "string" &&
    typeof value.tokensPerSecond === "number" &&
    Number.isFinite(value.tokensPerSecond) &&
    value.tokensPerSecond > 0 &&
    typeof value.answers === "number" &&
    Number.isInteger(value.answers) &&
    value.answers > 0 &&
    typeof value.minAnswers === "number" &&
    Number.isInteger(value.minAnswers) &&
    value.minAnswers > 0 &&
    typeof value.counts === "boolean" &&
    value.counts === value.answers >= value.minAnswers &&
    typeof value.firstAtMs === "number" &&
    typeof value.lastAtMs === "number" &&
    value.firstAtMs <= value.lastAtMs
  );
}

export function isPublishedSpeed(value: unknown): value is PublishedSpeedDto {
  return (
    isRecord(value) &&
    typeof value.tokensPerSecond === "number" &&
    Number.isFinite(value.tokensPerSecond) &&
    value.tokensPerSecond > 0 &&
    isUiText(value.test) &&
    isUiText(value.hardware) &&
    isUiText(value.source) &&
    typeof value.applies === "boolean" &&
    isNullableUiText(value.notAppliedReason) &&
    // Si no ordena, siempre se dice por qué.
    value.applies === (value.notAppliedReason === null)
  );
}

/** Avanzado: «445 tok/s publicados por su autor (conversación…; una RTX
 *  5090…). No es una cifra para este equipo.» */
export function publishedAdvancedLine(published: PublishedSpeedDto, i18n: I18n = ES): string {
  const t = i18n.t.start;
  const figure = t.publishedFigure(
    numberFormat(i18n.language).format(published.tokensPerSecond),
    uiText(published.test, i18n),
    uiText(published.hardware, i18n),
  );
  return published.applies
    ? t.publishedApplies(figure)
    : t.publishedNotApplied(
        figure,
        published.notAppliedReason === null ? "" : uiText(published.notAppliedReason, i18n),
      );
}

/** Diferencia de una alternativa en una frase. Si la primera parte es «Ya
 *  lo tienes descargado…», el resto va detrás en minúscula y separado por
 *  «;» («Ya lo tienes descargado: puedes empezar ahora; usa el motor
 *  Strata; más lento en este equipo.»); si no, las frases una tras otra. */
export function differenceText(parts: readonly UiTextDto[], i18n: I18n = ES): string {
  const texts = parts.map((part) => uiText(part, i18n));
  if (parts[0]?.code !== "recommender.difference.alreadyDownloaded") return texts.join(" ");
  const inline = (text: string) => {
    const bare = text.replace(/\.$/, "");
    return bare.charAt(0).toLocaleLowerCase(i18n.language) + bare.slice(1);
  };
  return `${texts.map((text, index) => (index === 0 ? text.replace(/\.$/, "") : inline(text))).join("; ")}.`;
}

/** Fecha corta de una marca en ms, en el idioma dado. */
export function formatMeasuredDate(ms: number, language: Language = "es"): string {
  return dateFormat(language, { day: "numeric", month: "short", year: "numeric" }).format(
    new Date(ms),
  );
}

/** Avanzado: «147 tok/s medidos (mediana de 5 respuestas, del 12 dic 2026
 *  al 13 dic 2026)»; por debajo del mínimo, «82,8 tok/s medidos (1
 *  respuesta, el 12 dic 2026; no cuenta: hacen falta 3)». */
export function measuredAdvancedLine(measured: MeasuredSpeedDto, i18n: I18n = ES): string {
  const t = i18n.t.start;
  const first = formatMeasuredDate(measured.firstAtMs, i18n.language);
  const last = formatMeasuredDate(measured.lastAtMs, i18n.language);
  const when = first === last ? t.measuredOn(last) : t.measuredBetween(first, last);
  const figure = t.measuredFigure(numberFormat(i18n.language).format(measured.tokensPerSecond));
  if (!measured.counts) {
    return t.measuredNotCounting(
      figure,
      t.measuredAnswers(measured.answers),
      when,
      measured.minAnswers,
    );
  }
  return t.measuredMedian(figure, measured.answers, when);
}

export function isCandidate(value: unknown): value is CandidateDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.variantId === "string" &&
    typeof value.engineId === "string" &&
    typeof value.engineName === "string" &&
    typeof value.baseId === "string" &&
    typeof value.modelName === "string" &&
    typeof value.label === "string" &&
    isModelAction(value.action) &&
    (value.downloadBytes === null ||
      (typeof value.downloadBytes === "number" && value.downloadBytes >= 0)) &&
    (value.extraDownloadBytes === null ||
      (typeof value.extraDownloadBytes === "number" && value.extraDownloadBytes >= 0)) &&
    typeof value.present === "boolean" &&
    isNullableString(value.presentPath) &&
    isNullableUiText(value.presentNote) &&
    typeof value.engineInstalled === "boolean" &&
    typeof value.engineStatus === "string" &&
    ENGINE_STATUSES.includes(value.engineStatus) &&
    typeof value.licenseName === "string" &&
    typeof value.licenseUrl === "string" &&
    typeof value.licenseStandardOpen === "boolean" &&
    typeof value.modelCard === "string" &&
    typeof value.eligible === "boolean" &&
    isNullableUiText(value.exclusion) &&
    (value.speedTier === null ||
      (typeof value.speedTier === "string" && SPEED_TIERS.includes(value.speedTier))) &&
    isNullableUiText(value.speedPlain) &&
    (value.measured === null || isMeasuredSpeed(value.measured)) &&
    (value.published === null || isPublishedSpeed(value.published)) &&
    typeof value.engineForCard === "boolean" &&
    (value.declaredBillions === null ||
      (typeof value.declaredBillions === "number" && value.declaredBillions > 0)) &&
    typeof value.fitComplete === "boolean" &&
    (value.rank === null ||
      (typeof value.rank === "number" && Number.isInteger(value.rank) && value.rank >= 1)) &&
    // Solo una opción elegible puede tener puesto.
    (value.rank === null || value.eligible === true) &&
    typeof value.answersHere === "number" &&
    Number.isInteger(value.answersHere) &&
    value.answersHere >= 0 &&
    typeof value.usesScore === "number" &&
    Number.isInteger(value.usesScore) &&
    isUiTextArray(value.reasons) &&
    isUiTextArray(value.cautions) &&
    isNullableUiText(value.memoryPlain) &&
    isNullablePositive(value.contextTokens) &&
    isNullablePositive(value.contextPages) &&
    (value.contextTokens === null) === (value.contextPages === null) &&
    (value.difference === null || (isUiTextArray(value.difference) && value.difference.length > 0)) &&
    Array.isArray(value.evidence) &&
    value.evidence.every(isCriterion)
  );
}

export function isExcludedModel(value: unknown): value is ExcludedModelDto {
  return (
    isRecord(value) &&
    typeof value.what === "string" &&
    isUiText(value.reason) &&
    isUiText(value.source)
  );
}

export function isRecommendation(value: unknown): value is RecommendationDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.knowledgeVersion === "string" &&
    typeof value.knowledgeGatheredOn === "string" &&
    isAnswers(value.answers) &&
    Array.isArray(value.effectiveUses) &&
    value.effectiveUses.every(isUse) &&
    (value.recommended === null || isCandidate(value.recommended)) &&
    Array.isArray(value.alternatives) &&
    value.alternatives.every(isCandidate) &&
    isNullableUiText(value.noneReason) &&
    Array.isArray(value.ranking) &&
    value.ranking.every(isCandidate) &&
    isUiTextArray(value.rules) &&
    Array.isArray(value.excludedModels) &&
    value.excludedModels.every(isExcludedModel)
  );
}

export function isRecommendCommandError(value: unknown): value is RecommendCommandErrorDto {
  return isRecord(value) && typeof value.code === "string" && isUiText(value.message);
}

/* ─────────────── Comando IPC ─────────────── */

/** T3b 4b-4: `message` es el texto con código de Rust o la frase de una
 *  alerta de la app; la interfaz lo pinta con `errorText(error, i18n)`. */
export class RecommendError extends BackendError {
  constructor(
    readonly code: string,
    message: BackendMessage,
  ) {
    super(message);
    this.name = "RecommendError";
  }
}

/** Pide la recomendación (solo lectura: no descarga ni ejecuta nada). */
export async function modelRecommend(answers: AnswersDto): Promise<RecommendationDto> {
  let response: unknown;
  try {
    response = await invoke("model_recommend", { answers });
  } catch (rejection) {
    if (isRecommendCommandError(rejection)) {
      throw new RecommendError(rejection.code, rejection.message);
    }
    throw new RecommendError(
      "ipcRejected",
      isUiText(rejection)
        ? rejection
        : rejection instanceof Error
          ? rejection.message
          : String(rejection),
    );
  }
  if (!isRecommendation(response)) {
    throw new RecommendError(
      "ipcRejected",
      contractShapeMessage("recommendation"),
    );
  }
  return response;
}

/* ─────────────── Textos llanos ─────────────── */

// Textos en el diccionario (T3b, fase 4a-2); estas constantes son la
// versión española, la de siempre. La interfaz usa `t.start.*`.
export const USE_LABEL: Readonly<Record<UseDto, string>> = ES.t.start.uses;
export const PREFERENCE_LABEL: Readonly<Record<PreferenceDto, string>> = ES.t.start.preferences;
export const PREFERENCE_HINT: Readonly<Record<PreferenceDto, string>> = ES.t.start.preferenceHints;
export const SPEED_TIER_LABEL: Readonly<Record<SpeedTierDto, string>> = ES.t.start.speedTiers;

/** Tamaño de descarga en GB decimales (lo que anuncia la fuente). */
export function formatDownloadGb(bytes: number | null, i18n: I18n = ES): string {
  if (bytes === null) return i18n.t.start.sizeUnknown;
  return `${formatDecimal(bytes / 1_000_000_000, 1, i18n.language)} GB`;
}

/* ─────────────── Respuestas recordadas ─────────────── */

export const START_ANSWERS_STORAGE_KEY = "law.start.answers.v1";

/** Respuestas por defecto: «para todo», equilibrado. */
export const DEFAULT_ANSWERS: AnswersDto = { uses: [], preference: "balanced" };

/** Las respuestas en uso: las últimas, o «para todo» si aún no hay. */
export function currentAnswers(): AnswersDto {
  return readStoredAnswers() ?? DEFAULT_ANSWERS;
}

/** Normaliza: usos válidos, sin repetidos y en orden estable. */
export function normalizeAnswers(answers: AnswersDto): AnswersDto {
  return {
    uses: ALL_USES.filter((use) => answers.uses.includes(use)),
    preference: answers.preference,
  };
}

/** Últimas respuestas (lectura tolerante: lo ilegible se ignora). */
export function readStoredAnswers(): AnswersDto | null {
  try {
    const raw = localStorage.getItem(START_ANSWERS_STORAGE_KEY);
    if (raw === null) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed)) return null;
    const uses = Array.isArray(parsed.uses) ? parsed.uses.filter(isUse) : [];
    const preference = isPreference(parsed.preference)
      ? parsed.preference
      : DEFAULT_ANSWERS.preference;
    return normalizeAnswers({ uses, preference });
  } catch {
    return null;
  }
}

export function writeStoredAnswers(answers: AnswersDto): void {
  try {
    localStorage.setItem(START_ANSWERS_STORAGE_KEY, JSON.stringify(normalizeAnswers(answers)));
  } catch {
    // Sin almacén: las respuestas valen para esta sesión.
  }
}
