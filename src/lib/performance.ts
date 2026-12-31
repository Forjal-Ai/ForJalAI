/**
 * Rendimiento (T6, contrato 4.4; espejo de `performance.rs`): lo que dicen las
 * respuestas ya guardadas. Rust hace las cuentas —las mismas que el
 * recomendador— y aquí solo se comprueba la forma y se escriben las cifras.
 */

import { invoke } from "@tauri-apps/api/core";
import { ES, type I18n, type Language } from "../i18n";
import { dateFormat, numberFormat } from "../i18n/format";
import { ContractShapeError } from "./contractError";
import { LAUNCH_ENGINES, type LastLaunchEngine } from "./lastLaunch";

/** Velocidad de un grupo de respuestas. */
export interface GroupSpeedDto {
  /** Respuestas completas. */
  answers: number;
  /** Las usadas para la velocidad. */
  counted: number;
  /** Mediana de `counted` (tokens/s); `null` = ninguna sirve. */
  tokensPerSecond: number | null;
  /** ¿Llega al mínimo? Si no, la cifra es solo informativa. */
  enough: boolean;
}

export interface ProfileSpeedDto extends GroupSpeedDto {
  /** `null` = la respuesta no guarda con qué perfil se hizo. */
  id: string | null;
  /** `null` con `id` = el perfil ya no existe. */
  name: string | null;
}

export interface ModelSpeedDto extends GroupSpeedDto {
  key: string;
  /** `null` = la respuesta no dice con qué modelo se hizo. */
  name: string | null;
  /** Versión exacta del catálogo (Avanzado). */
  label: string | null;
  recognized: boolean;
  engine: LastLaunchEngine | null;
  profiles: ProfileSpeedDto[];
}

export interface ConversationSpeedDto {
  id: string;
  title: string;
  /** Los que contestaron, del que más al que menos; vacío = no se guardó cuál
   *  fue. `label`: la versión exacta del catálogo (Avanzado). */
  models: { name: string; label: string | null }[];
  createdAtMs: number;
  answers: number;
  failed: number;
  completionTokens: number | null;
  tokensPerSecond: number | null;
  durationMs: number | null;
}

export interface PerformanceReportDto {
  summary: {
    answers: number;
    measured: number;
    failed: number;
    cancelled: number;
    promptReadMsMedian: number | null;
  };
  rule: { minAnswers: number; window: number; minTokens: number };
  models: ModelSpeedDto[];
  conversations: ConversationSpeedDto[];
  /** Respuestas de cuando ForJalAI estaba en otro equipo, o con otra tarjeta: no cuentan para la
   *  velocidad. */
  elsewhere: number;
}

export interface CsvSavedDto {
  path: string;
  conversations: number;
}

type Shape = Record<string, unknown>;

const isShape = (value: unknown): value is Shape =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isCount = (value: unknown): value is number => Number.isInteger(value) && (value as number) >= 0;
const isName = (value: unknown) => value === null || typeof value === "string";
/** Cifra finita no negativa, o que falta. */
const isFigure = (value: unknown) =>
  value === null || (typeof value === "number" && Number.isFinite(value) && value >= 0);

function isGroup(value: Shape, minAnswers: number): boolean {
  return (
    isCount(value.answers) &&
    isCount(value.counted) &&
    value.counted <= value.answers &&
    isFigure(value.tokensPerSecond) &&
    // Hay cifra si, y solo si, alguna respuesta sirvió para calcularla.
    (value.tokensPerSecond === null) === (value.counted === 0) &&
    value.enough === value.counted >= minAnswers
  );
}

function isModel(value: unknown, minAnswers: number): boolean {
  return (
    isShape(value) &&
    typeof value.key === "string" &&
    isName(value.name) &&
    isName(value.label) &&
    typeof value.recognized === "boolean" &&
    (value.engine === null || (LAUNCH_ENGINES as readonly unknown[]).includes(value.engine)) &&
    isGroup(value, minAnswers) &&
    Array.isArray(value.profiles) &&
    value.profiles.every(
      (profile) =>
        isShape(profile) && isName(profile.id) && isName(profile.name) && isGroup(profile, minAnswers),
    )
  );
}

function isConversation(value: unknown): boolean {
  return (
    isShape(value) &&
    typeof value.id === "string" &&
    typeof value.title === "string" &&
    Array.isArray(value.models) &&
    value.models.every(
      (model) => isShape(model) && typeof model.name === "string" && isName(model.label),
    ) &&
    typeof value.createdAtMs === "number" &&
    isCount(value.answers) &&
    isCount(value.failed) &&
    isFigure(value.completionTokens) &&
    isFigure(value.tokensPerSecond) &&
    isFigure(value.durationMs)
  );
}

export function isPerformanceReport(value: unknown): value is PerformanceReportDto {
  if (!isShape(value) || !isShape(value.summary) || !isShape(value.rule)) return false;
  const { summary, rule } = value;
  return (
    [summary.answers, summary.measured, summary.failed, summary.cancelled].every(isCount) &&
    (summary.measured as number) <= (summary.answers as number) &&
    isFigure(summary.promptReadMsMedian) &&
    isCount(value.elsewhere) &&
    [rule.minAnswers, rule.window, rule.minTokens].every((count) => isCount(count) && count > 0) &&
    Array.isArray(value.models) &&
    value.models.every((model) => isModel(model, rule.minAnswers as number)) &&
    Array.isArray(value.conversations) &&
    value.conversations.every(isConversation)
  );
}

export async function performanceReport(): Promise<PerformanceReportDto> {
  const response = await invoke("performance_report");
  if (!isPerformanceReport(response)) throw new ContractShapeError("performanceReport");
  return response;
}

/** Pide dónde guardar el CSV (diálogo nativo, desde Rust) y lo escribe.
 *  `null` = el usuario lo canceló. */
export async function performanceExportCsv(i18n: I18n, now = new Date()): Promise<CsvSavedDto | null> {
  const { fileName, ...texts } = i18n.t.performance.csv;
  const day = [now.getFullYear(), now.getMonth() + 1, now.getDate()]
    .map((part) => String(part).padStart(2, "0"))
    .join("-");
  const response = await invoke("performance_export_csv", {
    request: { language: i18n.language, fileName: `${fileName(day)}.csv`, ...texts },
  });
  if (response === null) return null;
  if (!isShape(response) || typeof response.path !== "string" || !isCount(response.conversations)) {
    throw new ContractShapeError("performanceCsv");
  }
  return { path: response.path, conversations: response.conversations };
}

/* ─────────────── Cifras ─────────────── */

/** La cifra sola: entera en Sencillo (como «Empezar») y con su decimal en
 *  Avanzado (como el Catálogo). */
export function speedFigure(value: number, simple: boolean, language: Language = "es"): string {
  return numberFormat(language, { maximumFractionDigits: simple ? 0 : 1 }).format(value);
}

/** «0,4 s», «13,6 s», «5 min 40 s». */
export function formatElapsed(ms: number, i18n: I18n = ES): string {
  const seconds = ms / 1000;
  if (seconds < 59.95) {
    return `${numberFormat(i18n.language, { maximumFractionDigits: seconds < 0.1 ? 2 : 1 }).format(seconds)} s`;
  }
  const whole = Math.round(seconds);
  return `${Math.floor(whole / 60)} min ${whole % 60} s`;
}

/** «22/12/2026, 14:05». */
export function formatDay(ms: number, language: Language = "es"): string {
  return dateFormat(language, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).format(new Date(ms));
}

/** Respuestas que no han servido para la velocidad por cortas o por no guardar
 *  sus tokens. Con la ventana llena no se sabe: las demás son solo antiguas. */
export function discarded(group: GroupSpeedDto, window: number): number {
  return group.counted < window ? group.answers - group.counted : 0;
}
