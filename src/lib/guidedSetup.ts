/**
 * Configuración guiada del motor instalado al chat (T1.6).
 *
 * DTOs que viajan desde el backend Rust (`src-tauri/src/engines/guided.rs`)
 * y wrappers de los comandos IPC `guided_models_scan`, `guided_setup_suggest`
 * y `guided_setup_confirm` (todos de solo lectura salvo la confirmación, que
 * crea un perfil NUEVO).
 *
 * Reglas del módulo (espejo de Rust):
 * - La propuesta usa SOLO opciones documentadas por el motor (Basalt 0.7.2);
 *   cada valor lleva explicación, nivel de certeza y evidencia.
 * - El descubrimiento de modelos es de solo lectura, con el mismo ámbito
 *   endurecido y límites que el descubrimiento de instalaciones (T1.2).
 * - La confirmación NUNCA sobrescribe ni modifica un perfil existente: el
 *   nombre se hace único y el identificador lo asigna el store.
 * - Las cifras de encaje son ESTIMACIONES declaradas; ninguna se afirma como
 *   medida.
 * - Las frases viajan como código + datos (T3b 4b-2) y se redactan con
 *   `uiText` en el idioma de la interfaz; `evidence` es una cita.
 */

import { formatDecimal } from "./format";
import { ES, type I18n } from "../i18n";
import { invoke } from "@tauri-apps/api/core";
import { isNullableUiText, isUiText, isUiTextArray, type UiTextDto } from "./uiText";
import type { EngineProfileDto, StoredProfileDto } from "./profiles";
import { ContractShapeError } from "./contractError";
import { messageText, type BackendMessage } from "./contractError";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Nivel de certeza de un valor propuesto (código cerrado; espejo de
 * `Certainty` en Rust, camelCase: `prudentDefault` y `machineFact`
 * incluidos). `machineFact` (CORRECCIÓN 2 de T1.6B): HECHO DEL EQUIPO
 * (ejecutable, Python, modelo, tamaños de sección, espacio libre del disco). */
export type CertaintyDto =
  | "documented"
  | "estimated"
  | "prudentDefault"
  | "machineFact";

/** Un valor propuesto con explicación, certeza y evidencia. */
export interface GuidedEntryDto {
  field: string;
  label: UiTextDto;
  value: UiTextDto;
  explanation: UiTextDto;
  certainty: CertaintyDto;
  evidence: UiTextDto;
}

/** Estimación de memoria (declarada como estimación). */
export interface GuidedFitDto {
  fits: boolean;
  weightsBytes: number | null;
  vramTotalBytes: number | null;
  ramAvailableBytes: number | null;
  usableBytes: number | null;
  kvPerTokenKnown: boolean;
  summary: UiTextDto;
  estimate: UiTextDto;
}

/** GPU excluida de la selección, con motivo técnico y llano. */
export interface GuidedGpuExclusionDto {
  index: number;
  name: string | null;
  reason: UiTextDto;
  simpleReason: UiTextDto;
}

/** Nivel del reparto de memoria (T1.6B). */
export type PlanLevelDto = "vram" | "ram" | "ssd";

/** Un nivel del reparto de memoria: qué vive en él, su cifra estimada, su
 * evidencia y su certeza (T1.6B). ETIQUETADO como estimación: ninguna cifra
 * es una medida. */
export interface GuidedPlanLevelDto {
  level: PlanLevelDto;
  description: UiTextDto;
  /** Bytes estimados asignados al nivel; `null` = no estimable (declarado). */
  bytes: number | null;
  evidence: UiTextDto;
  certainty: CertaintyDto;
}

/** Veredicto del encaje en 4 niveles (T1.6B), ETIQUETADO como estimación. */
export type FitVerdictDto =
  | "cards"
  | "cardsRam"
  | "cardsRamDisk"
  | "doesNotFit"
  | "unknown";

/** Reparto de memoria en 3 niveles (VRAM/RAM/SSD) con veredicto (T1.6B). Solo
 * existe para familias RECONOCIDAS: sin coincidencia exacta de nombre, rige el
 * comportamiento prudente de T1.6 (sin plan de niveles; la clave no viaja). */
export interface GuidedMemoryPlanDto {
  levels: GuidedPlanLevelDto[];
  verdict: FitVerdictDto;
  /** Frase llana del veredicto (el modo sencillo la muestra). */
  verdictSimple: UiTextDto;
  /** Declaración de la fórmula y de lo que NO se pudo calcular. */
  estimate: UiTextDto;
}

/** Modelo `.basalt` descubierto. */
export interface GuidedModelDto {
  name: string;
  path: string;
  folder: string;
  sizeBytes: number | null;
}

/** Aviso parcial del descubrimiento de modelos. */
export interface GuidedModelWarningDto {
  code: string;
  message: UiTextDto;
  path: string | null;
}

/** Informe de `guided_models_scan`. */
export interface GuidedModelsReportDto {
  models: GuidedModelDto[];
  warnings: GuidedModelWarningDto[];
  scannedAtMs: number;
  truncated: boolean;
}

/** Componente pendiente de una instalación (etiquetas sin jerga). */
export interface GuidedPendingComponentDto {
  simpleLabel: UiTextDto;
  detail: UiTextDto;
  guidance: UiTextDto | null;
}

/** Estado de la instalación elegida en la sugerencia. */
export interface GuidedInstallationDto {
  exePath: string;
  version: string | null;
  appManaged: boolean;
  ready: boolean;
  pending: GuidedPendingComponentDto[];
}

/** Sugerencia completa de `guided_setup_suggest`. */
export interface GuidedSuggestionDto {
  engineId: string;
  engineName: string;
  installation: GuidedInstallationDto;
  model: GuidedModelDto;
  profile: EngineProfileDto;
  entries: GuidedEntryDto[];
  fit: GuidedFitDto;
  /** Reparto de memoria en 3 niveles (T1.6B). OPCIONAL en el cable: Rust lo
   * omite cuando la familia NO es reconocida (`skip_serializing_if`), así que
   * la salida es idéntica a T1.6. ETIQUETADO como estimación. */
  memoryPlan?: GuidedMemoryPlanDto | null;
  excludedGpus: GuidedGpuExclusionDto[];
  simpleSummary: UiTextDto[];
  warnings: UiTextDto[];
  suggestedAtMs: number;
}

/** Fallo de la sugerencia para la interfaz: el error de Rust o, si el
 *  rechazo no tenía esa forma, el texto que se pudo leer (T3b 4b-3). */
export interface GuidedSetupFailure {
  code: string;
  message: BackendMessage;
}

/** Error estructurado de `guided_setup_suggest`. */
export interface GuidedSetupErrorDto {
  code: string;
  message: UiTextDto;
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const CERTAINTIES: readonly string[] = [
  "documented",
  "estimated",
  "prudentDefault",
  "machineFact",
];

/** Reconoce un nivel de certeza bien formado. */
export function isCertainty(value: unknown): value is CertaintyDto {
  return typeof value === "string" && CERTAINTIES.includes(value);
}

/** Reconoce una entrada propuesta bien formada. */
export function isGuidedEntry(value: unknown): value is GuidedEntryDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.field === "string" &&
    isUiText(candidate.label) &&
    isUiText(candidate.value) &&
    isUiText(candidate.explanation) &&
    isCertainty(candidate.certainty) &&
    isUiText(candidate.evidence)
  );
}

/** Reconoce una estimación de memoria bien formada. */
export function isGuidedFit(value: unknown): value is GuidedFitDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  const optionalNumber = (v: unknown): boolean =>
    v === null || (typeof v === "number" && Number.isFinite(v));
  return (
    typeof candidate.fits === "boolean" &&
    optionalNumber(candidate.weightsBytes) &&
    optionalNumber(candidate.vramTotalBytes) &&
    optionalNumber(candidate.ramAvailableBytes) &&
    optionalNumber(candidate.usableBytes) &&
    typeof candidate.kvPerTokenKnown === "boolean" &&
    isUiText(candidate.summary) &&
    isUiText(candidate.estimate)
  );
}

/** Reconoce una GPU excluida bien formada. */
export function isGuidedGpuExclusion(value: unknown): value is GuidedGpuExclusionDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.index === "number" &&
    (candidate.name === null || typeof candidate.name === "string") &&
    isUiText(candidate.reason) &&
    isUiText(candidate.simpleReason)
  );
}

const PLAN_LEVELS: readonly string[] = ["vram", "ram", "ssd"];

const FIT_VERDICTS: readonly string[] = [
  "cards",
  "cardsRam",
  "cardsRamDisk",
  "doesNotFit",
  "unknown",
];

/** Reconoce un nivel del reparto de memoria bien formado (T1.6B). */
export function isGuidedPlanLevel(value: unknown): value is GuidedPlanLevelDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.level === "string" &&
    PLAN_LEVELS.includes(candidate.level) &&
    isUiText(candidate.description) &&
    (candidate.bytes === null ||
      (typeof candidate.bytes === "number" && Number.isFinite(candidate.bytes))) &&
    isUiText(candidate.evidence) &&
    isCertainty(candidate.certainty)
  );
}

/** Reconoce un veredicto de encaje bien formado (T1.6B). */
export function isFitVerdict(value: unknown): value is FitVerdictDto {
  return typeof value === "string" && FIT_VERDICTS.includes(value);
}

/** Reconoce el reparto de memoria en 3 niveles bien formado (T1.6B). */
export function isGuidedMemoryPlan(value: unknown): value is GuidedMemoryPlanDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    Array.isArray(candidate.levels) &&
    candidate.levels.length === 3 &&
    candidate.levels.every(isGuidedPlanLevel) &&
    isFitVerdict(candidate.verdict) &&
    isUiText(candidate.verdictSimple) &&
    isUiText(candidate.estimate)
  );
}

/** Reconoce un modelo descubierto bien formado. */
export function isGuidedModel(value: unknown): value is GuidedModelDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.name === "string" &&
    typeof candidate.path === "string" &&
    typeof candidate.folder === "string" &&
    (candidate.sizeBytes === null ||
      (typeof candidate.sizeBytes === "number" && Number.isFinite(candidate.sizeBytes)))
  );
}

/** Reconoce un aviso de descubrimiento bien formado. */
export function isGuidedModelWarning(value: unknown): value is GuidedModelWarningDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.code === "string" &&
    isUiText(candidate.message) &&
    (candidate.path === null || typeof candidate.path === "string")
  );
}

/** Reconoce un informe de descubrimiento de modelos bien formado. */
export function isGuidedModelsReport(value: unknown): value is GuidedModelsReportDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    Array.isArray(candidate.models) &&
    candidate.models.every(isGuidedModel) &&
    Array.isArray(candidate.warnings) &&
    candidate.warnings.every(isGuidedModelWarning) &&
    typeof candidate.scannedAtMs === "number" &&
    typeof candidate.truncated === "boolean"
  );
}

/** Reconoce un componente pendiente bien formado. */
export function isGuidedPendingComponent(
  value: unknown,
): value is GuidedPendingComponentDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    isUiText(candidate.simpleLabel) &&
    isUiText(candidate.detail) &&
    isNullableUiText(candidate.guidance)
  );
}

/** Reconoce el estado de instalación de la sugerencia bien formado. */
export function isGuidedInstallation(value: unknown): value is GuidedInstallationDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.exePath === "string" &&
    (candidate.version === null || typeof candidate.version === "string") &&
    typeof candidate.appManaged === "boolean" &&
    typeof candidate.ready === "boolean" &&
    Array.isArray(candidate.pending) &&
    candidate.pending.every(isGuidedPendingComponent)
  );
}

/** Reconoce una sugerencia guiada bien formada. */
export function isGuidedSuggestion(value: unknown): value is GuidedSuggestionDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  // `memoryPlan` es OPCIONAL (familia no reconocida → la clave no viaja,
  // salida idéntica a T1.6). Si presente, debe estar bien formada.
  const memoryPlanOk =
    candidate.memoryPlan === undefined ||
    candidate.memoryPlan === null ||
    isGuidedMemoryPlan(candidate.memoryPlan);
  return (
    typeof candidate.engineId === "string" &&
    typeof candidate.engineName === "string" &&
    isGuidedInstallation(candidate.installation) &&
    isGuidedModel(candidate.model) &&
    typeof candidate.profile === "object" &&
    candidate.profile !== null &&
    Array.isArray(candidate.entries) &&
    candidate.entries.every(isGuidedEntry) &&
    isGuidedFit(candidate.fit) &&
    memoryPlanOk &&
    Array.isArray(candidate.excludedGpus) &&
    candidate.excludedGpus.every(isGuidedGpuExclusion) &&
    isUiTextArray(candidate.simpleSummary) &&
    isUiTextArray(candidate.warnings) &&
    typeof candidate.suggestedAtMs === "number"
  );
}

/* ─────────────── Llamadas IPC ─────────────── */

/**
 * Descubre archivos `.basalt` de solo lectura en las rutas de modelo de los
 * perfiles guardados, las carpetas elegidas con el diálogo seguro y la carpeta
 * de modelos de la app. `folders` son rutas de carpeta ya elegidas por el
 * usuario (el diálogo seguro); el backend las valida antes de escanearlas.
 *
 * Si el backend rechaza el comando, el rechazo se propaga: la interfaz muestra
 * el error real, jamás un informe inventado.
 */
export async function guidedModelsScan(
  folders: string[] | null,
): Promise<GuidedModelsReportDto> {
  const response = await invoke("guided_models_scan", { folders });
  if (!isGuidedModelsReport(response)) {
    throw new ContractShapeError("guidedModels");
  }
  return response;
}

/**
 * Propone una configuración guiada a partir de la instalación y el modelo
 * elegidos. Solo lectura: hechos del sistema, chequeo de dependencias y tabla
 * TCP del kernel. No ejecuta ningún programa ni descarga nada.
 *
 * El rechazo del backend (`GuidedSetupErrorDto`: `code` + `message`) se
 * propaga tal cual: la interfaz muestra el error real con su código estable.
 */
export async function guidedSetupSuggest(
  exePath: string,
  modelPath: string,
): Promise<GuidedSuggestionDto> {
  const response = await invoke("guided_setup_suggest", {
    exePath,
    modelPath,
  });
  if (!isGuidedSuggestion(response)) {
    throw new ContractShapeError("guidedSuggestion");
  }
  return response;
}

/**
 * Confirma la configuración guiada creando un perfil NUEVO. Nunca sobrescribe
 * ni modifica un perfil existente. El rechazo del backend (error estructurado
 * de perfiles) se propaga tal cual.
 */
export async function guidedSetupConfirm(
  profile: EngineProfileDto,
): Promise<StoredProfileDto> {
  return invoke<StoredProfileDto>("guided_setup_confirm", { profile });
}

/* ─────────────── Formato para la interfaz ─────────────── */

/**
 * Etiqueta en español del nivel de certeza (sin jerga). `prudentDefault` es
 * el «valor por defecto prudente» elegido por la app; `machineFact` (CORRECCIÓN
 * 2 de T1.6B) es un HECHO DEL EQUIPO medido o leído de solo lectura (nada que
 * verificar en la documentación del motor).
 */
export const CERTAINTY_LABEL: Readonly<Record<CertaintyDto, string>> = ES.t.guided.certainty;

/**
 * Formatea un tamaño en bytes como «X GB» (GiB, estilo es-ES con coma
 * decimal). `null` → «no legible». Las cifras del encaje son estimaciones.
 */
export function formatModelSize(bytes: number | null, i18n: I18n = ES): string {
  if (bytes === null) return i18n.t.guided.notReadable;
  const gib = bytes / (1024 * 1024 * 1024);
  return `${formatDecimal(gib, gib >= 10 ? 0 : 1, i18n.language)} GB`;
}

/**
 * Reconoce el error estructurado de `guided_setup_suggest`
 * (`GuidedSetupErrorDto`).
 */
export function asGuidedSetupError(rejection: unknown): GuidedSetupErrorDto | null {
  if (typeof rejection !== "object" || rejection === null) return null;
  const candidate = rejection as Record<string, unknown>;
  if (typeof candidate.code !== "string" || !isUiText(candidate.message)) {
    return null;
  }
  return { code: candidate.code, message: candidate.message };
}

/**
 * Frase llana para el rechazo de la sugerencia según su código estable (modo
 * sencillo). Códigos desconocidos → mensaje genérico declarado.
 */
export function guidedSetupErrorSimpleMessage(
  error: GuidedSetupFailure,
  i18n: I18n = ES,
): string {
  return i18n.t.guided.suggestErrors[error.code] ?? messageText(error.message, i18n);
}