/**
 * Estado global de las descargas de modelos y de «Instalar y empezar» (T5,
 * fase 4): espejo de `src-tauri/src/engines/model_downloads.rs`.
 *
 * El backend es la fuente de verdad: una sola consulta dice qué se descarga
 * (sin saber de antemano el motor), cómo acabó lo último y qué recorrido está
 * abierto. Ninguno de estos comandos cancela nada.
 */

import { invoke } from "@tauri-apps/api/core";
import type { I18n } from "../i18n";
import { isBasaltDownloadProgress, type BasaltDownloadProgressDto } from "./basaltModels";
import { BackendError, contractShapeMessage } from "./contractError";
import {
  basaltProgressLine,
  basaltStage,
  strataProgressLine,
  strataStage,
  type DownloadStage,
} from "./installAndStart";
import { isStrataDownloadProgress, type StrataDownloadProgressDto } from "./strataModels";
import type { CandidateDto } from "./recommender";
import { isNullableUiText, isUiText, type UiTextDto } from "./uiText";

export interface DownloadTargetDto {
  /** `null` = no está en la tabla de la app (no se puede continuar con ella). */
  variantId: string | null;
  engineId: string;
  modelName: string;
  label: string;
  /** No es el modelo, sino lo que le hace ver imágenes (T13). */
  vision?: boolean;
}

/** Cómo se llama lo que se descarga. */
export function downloadName(
  { modelName, label, vision }: Pick<DownloadTargetDto, "modelName" | "label" | "vision">,
  simple: boolean,
  { t }: I18n,
): string {
  const name = simple ? modelName : label;
  return vision === true ? t.downloads.visionName(name) : name;
}

export interface ActiveDownloadDto {
  target: DownloadTargetDto;
  startedAtMs: number;
  /** Progreso del motor que descarga; ambos `null` = recién empezada. */
  basalt: BasaltDownloadProgressDto | null;
  strata: StrataDownloadProgressDto | null;
}

export type DownloadOutcomeDto = "completed" | "cancelled" | "failed";

export interface FinishedDownloadDto {
  target: DownloadTargetDto;
  outcome: DownloadOutcomeDto;
  code: string | null;
  message: UiTextDto | null;
  finishedAtMs: number;
}

export interface InstallFlowDto {
  target: DownloadTargetDto;
  /** El candidato elegido; se comprueba con `isCandidate` al reanudar. */
  candidate: unknown;
  paused: boolean;
}

export interface ModelDownloadsDto {
  active: ActiveDownloadDto | null;
  last: FinishedDownloadDto | null;
  flow: InstallFlowDto | null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isTarget(value: unknown): value is DownloadTargetDto {
  return (
    isRecord(value) &&
    (value.variantId === null || typeof value.variantId === "string") &&
    typeof value.engineId === "string" &&
    typeof value.modelName === "string" &&
    typeof value.label === "string" &&
    (value.vision === undefined || typeof value.vision === "boolean")
  );
}

function isActive(value: unknown): value is ActiveDownloadDto {
  return (
    isRecord(value) &&
    isTarget(value.target) &&
    typeof value.startedAtMs === "number" &&
    (value.basalt === null || isBasaltDownloadProgress(value.basalt)) &&
    (value.strata === null || isStrataDownloadProgress(value.strata))
  );
}

function isFinished(value: unknown): value is FinishedDownloadDto {
  return (
    isRecord(value) &&
    isTarget(value.target) &&
    (value.outcome === "completed" || value.outcome === "cancelled" || value.outcome === "failed") &&
    (value.code === null || typeof value.code === "string") &&
    isNullableUiText(value.message) &&
    typeof value.finishedAtMs === "number"
  );
}

function isFlow(value: unknown): value is InstallFlowDto {
  return (
    isRecord(value) &&
    isTarget(value.target) &&
    "candidate" in value &&
    typeof value.paused === "boolean"
  );
}

export function isModelDownloads(value: unknown): value is ModelDownloadsDto {
  return (
    isRecord(value) &&
    (value.active === null || isActive(value.active)) &&
    (value.last === null || isFinished(value.last)) &&
    (value.flow === null || isFlow(value.flow))
  );
}

/** Qué se descarga, cómo acabó lo último y qué recorrido está abierto. */
export async function modelDownloadsStatus(): Promise<ModelDownloadsDto> {
  const response: unknown = await invoke("model_downloads_status");
  if (!isModelDownloads(response)) {
    throw new BackendError(contractShapeMessage("modelDownloads"));
  }
  return response;
}

/* ─────────────── A medias y espacio libre (T6, fase 2) ─────────────── */

/** Descarga de Basalt que quedó a medias en el disco. */
export interface PartialDownloadDto {
  target: DownloadTargetDto;
  packId: string;
  doneBytes: number;
  totalBytes: number;
  /** `false` = lo guardado no sirve: se empezaría desde cero. */
  resumable: boolean;
}

export type DownloadPlaceDto = "appModels" | "strataData";

export interface DownloadSpaceDto {
  place: DownloadPlaceDto;
  path: string;
  /** `null` = no se pudo saber. */
  freeBytes: number | null;
}

export interface PendingDownloadsDto {
  partials: PartialDownloadDto[];
  /** Lo que Strata tiene a medias (no se sabe de qué modelo). */
  strataPartialBytes: number | null;
  space: DownloadSpaceDto[];
}

function isBytes(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isPartial(value: unknown): value is PartialDownloadDto {
  return (
    isRecord(value) &&
    isTarget(value.target) &&
    typeof value.packId === "string" &&
    isBytes(value.doneBytes) &&
    isBytes(value.totalBytes) &&
    typeof value.resumable === "boolean"
  );
}

function isSpace(value: unknown): value is DownloadSpaceDto {
  return (
    isRecord(value) &&
    (value.place === "appModels" || value.place === "strataData") &&
    typeof value.path === "string" &&
    (value.freeBytes === null || isBytes(value.freeBytes))
  );
}

export function isPendingDownloads(value: unknown): value is PendingDownloadsDto {
  return (
    isRecord(value) &&
    Array.isArray(value.partials) &&
    value.partials.every(isPartial) &&
    (value.strataPartialBytes === null || isBytes(value.strataPartialBytes)) &&
    Array.isArray(value.space) &&
    value.space.every(isSpace)
  );
}

/** Lo que quedó a medias y el espacio libre de cada destino (solo lectura). */
export async function modelDownloadsPending(): Promise<PendingDownloadsDto> {
  let response: unknown;
  try {
    response = await invoke("model_downloads_pending");
  } catch (rejection) {
    if (isRecord(rejection) && isUiText(rejection.message)) {
      throw new BackendError(rejection.message);
    }
    throw rejection;
  }
  if (!isPendingDownloads(response)) {
    throw new BackendError(contractShapeMessage("modelDownloads"));
  }
  return response;
}

/** Descarta el aviso de la última descarga. */
export async function modelDownloadsDismiss(): Promise<void> {
  await invoke("model_downloads_dismiss");
}

/** Recuerda el recorrido abierto (`paused` = espera al usuario). */
export async function installFlowSet(candidate: CandidateDto, paused: boolean): Promise<void> {
  await invoke("install_flow_set", { candidate, paused });
}

/** Olvida el recorrido (no cancela la descarga). */
export async function installFlowClear(): Promise<void> {
  await invoke("install_flow_clear");
}

/** Frase de progreso de una descarga en curso, con el idioma del momento. */
export function activeDownloadLine(active: ActiveDownloadDto, i18n: I18n): string {
  return active.target.engineId === "strata"
    ? strataProgressLine(active.strata, i18n)
    : basaltProgressLine(active.basalt, i18n);
}

/** Qué está haciendo de verdad: descargar, instalar o configurar. */
export function activeDownloadStage(active: ActiveDownloadDto): DownloadStage {
  return active.target.engineId === "strata"
    ? strataStage(active.strata)
    : basaltStage(active.basalt);
}

/** Porcentaje entero (0–100); `null` = el motor aún no ha dado cifras. */
export function activeDownloadPercent(active: ActiveDownloadDto): number | null {
  const progress = active.strata ?? active.basalt;
  if (progress === null || progress.totalBytes <= 0) return null;
  return Math.floor((Math.min(progress.doneBytes, progress.totalBytes) / progress.totalBytes) * 100);
}
