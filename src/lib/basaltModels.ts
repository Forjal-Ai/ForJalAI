/**
 * Descarga de modelos de Basalt (T2, fase 2): espejo del contrato de
 * `src-tauri/src/engines/basalt_model_download.rs` + wrappers de
 * `basalt_model_download`, `basalt_model_download_cancel` y
 * `basalt_model_download_status`.
 *
 * Reglas del módulo (espejo de Rust):
 * - La interfaz solo envía el nombre del paquete: la dirección, la versión
 *   fijada, el tamaño y la huella los pone el backend (tabla A).
 * - Progreso real por `Channel` (bytes del archivo, nunca porcentajes
 *   inventados); la velocidad y el tiempo restante son ESTIMACIONES.
 * - Detener conserva lo descargado: volver a pulsar continúa.
 * - Los rechazos llegan con código estable y frase llana (`message`); el
 *   detalle técnico (`detail`) es para Avanzado.
 */

import { Channel, invoke } from "@tauri-apps/api/core";
import { trackDownload } from "./downloadSignal";
import { ES } from "../i18n";
import { BackendError, contractShapeMessage, type BackendMessage } from "./contractError";
import { isUiText, type UiTextDto } from "./uiText";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

export type BasaltDownloadPhaseDto =
  | "preparing"
  | "verifyingPartial"
  | "downloading"
  | "finalStretch"
  | "done";

export interface BasaltDownloadProgressDto {
  packId: string;
  phase: BasaltDownloadPhaseDto;
  doneBytes: number;
  totalBytes: number;
  resumedFromBytes: number;
  speedBytesPerSec: number;
  etaSeconds: number | null;
  observedAtMs: number;
}

/** `replaced` (T5, D5): «Actualizar» sustituyó una versión anterior publicada. */
export type BasaltDownloadOutcomeDto = "downloaded" | "alreadyPresent" | "replaced";

export interface BasaltDownloadReportDto {
  packId: string;
  file: string;
  path: string;
  sizeBytes: number;
  sha256: string;
  outcome: BasaltDownloadOutcomeDto;
  resumedFromBytes: number;
  restartedFromZero: boolean;
  downloadedBytes: number;
  networkMs: number;
  averageBytesPerSec: number;
  headerCheck: { kind: string };
}

export interface BasaltDownloadStatusDto {
  inProgress: boolean;
  packId: string | null;
  startedAtMs: number | null;
  progress: BasaltDownloadProgressDto | null;
}

export interface BasaltDownloadCommandErrorDto {
  code: string;
  message: UiTextDto;
  detail?: UiTextDto;
  resumable: boolean;
}

/* ─────────────── Guardas ─────────────── */

const PHASES: readonly string[] = [
  "preparing",
  "verifyingPartial",
  "downloading",
  "finalStretch",
  "done",
];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isCount(value: unknown): boolean {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

export function isBasaltDownloadProgress(value: unknown): value is BasaltDownloadProgressDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.packId === "string" &&
    typeof value.phase === "string" &&
    PHASES.includes(value.phase) &&
    isCount(value.doneBytes) &&
    isCount(value.totalBytes) &&
    isCount(value.resumedFromBytes) &&
    isCount(value.speedBytesPerSec) &&
    (value.etaSeconds === null || isCount(value.etaSeconds)) &&
    isCount(value.observedAtMs)
  );
}

export function isBasaltDownloadReport(value: unknown): value is BasaltDownloadReportDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.packId === "string" &&
    typeof value.file === "string" &&
    typeof value.path === "string" &&
    value.path !== "" &&
    isCount(value.sizeBytes) &&
    typeof value.sha256 === "string" &&
    (value.outcome === "downloaded" || value.outcome === "alreadyPresent" || value.outcome === "replaced") &&
    isCount(value.resumedFromBytes) &&
    typeof value.restartedFromZero === "boolean" &&
    isCount(value.downloadedBytes) &&
    isCount(value.networkMs) &&
    isCount(value.averageBytesPerSec) &&
    isRecord(value.headerCheck) &&
    typeof value.headerCheck.kind === "string"
  );
}

export function isBasaltDownloadStatus(value: unknown): value is BasaltDownloadStatusDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.inProgress === "boolean" &&
    (value.packId === null || typeof value.packId === "string") &&
    (value.startedAtMs === null || isCount(value.startedAtMs)) &&
    (value.progress === null || isBasaltDownloadProgress(value.progress))
  );
}

export function isBasaltDownloadCommandError(
  value: unknown,
): value is BasaltDownloadCommandErrorDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.code === "string" &&
    value.code !== "" &&
    isUiText(value.message) &&
    (value.detail === undefined || isUiText(value.detail)) &&
    typeof value.resumable === "boolean"
  );
}

/* ─────────────── Error ─────────────── */

/** T3b 4b-3: `message` es el texto con código de Rust (o la frase de una
 *  alerta de la app); la interfaz lo pinta con `errorText(error, i18n)` y el
 *  detalle con `uiText`. */
export class BasaltDownloadError extends BackendError {
  constructor(
    readonly code: string,
    message: BackendMessage,
    readonly detail: UiTextDto | null,
    readonly resumable: boolean,
  ) {
    super(message);
    this.name = "BasaltDownloadError";
  }
}

export function asBasaltDownloadError(rejection: unknown): BasaltDownloadError {
  if (rejection instanceof BasaltDownloadError) return rejection;
  if (isBasaltDownloadCommandError(rejection)) {
    return new BasaltDownloadError(
      rejection.code,
      rejection.message,
      rejection.detail ?? null,
      rejection.resumable,
    );
  }
  return new BasaltDownloadError(
    "ipcRejected",
    isUiText(rejection)
      ? rejection
      : rejection instanceof Error
        ? rejection.message
        : String(rejection),
    null,
    false,
  );
}

/* ─────────────── Comandos IPC ─────────────── */

/** Descarga (o continúa) el paquete. */
export async function basaltModelDownload(
  packId: string,
  onProgress?: (progress: BasaltDownloadProgressDto) => void,
): Promise<BasaltDownloadReportDto> {
  const channel = new Channel<BasaltDownloadProgressDto>((message) => {
    if (onProgress !== undefined && isBasaltDownloadProgress(message)) onProgress(message);
  });
  let response: unknown;
  try {
    response = await trackDownload(
      invoke("basalt_model_download", { packId, onProgress: channel }),
    );
  } catch (rejection) {
    throw asBasaltDownloadError(rejection);
  }
  if (!isBasaltDownloadReport(response)) {
    throw new BasaltDownloadError(
      "ipcRejected",
      contractShapeMessage("basaltDownload"),
      null,
      false,
    );
  }
  return response;
}

/** Detiene la descarga en curso (conserva lo descargado). */
export async function basaltModelDownloadCancel(): Promise<boolean> {
  try {
    return await invoke<boolean>("basalt_model_download_cancel");
  } catch (rejection) {
    throw asBasaltDownloadError(rejection);
  }
}

/** Borra lo que quedó a medias de un paquete (nunca un modelo completo). */
export async function basaltModelDownloadDiscard(packId: string): Promise<boolean> {
  try {
    return await invoke<boolean>("basalt_model_download_discard", { packId });
  } catch (rejection) {
    throw asBasaltDownloadError(rejection);
  }
}

/** Estado de la descarga en curso (remontaje). */
export async function basaltModelDownloadStatus(): Promise<BasaltDownloadStatusDto> {
  let response: unknown;
  try {
    response = await invoke("basalt_model_download_status");
  } catch (rejection) {
    throw asBasaltDownloadError(rejection);
  }
  if (!isBasaltDownloadStatus(response)) {
    throw new BasaltDownloadError(
      "ipcRejected",
      contractShapeMessage("downloadStatus"),
      null,
      false,
    );
  }
  return response;
}

/* ─────────────── Textos llanos ─────────────── */

export const BASALT_DOWNLOAD_PHASE_LABEL: Readonly<Record<BasaltDownloadPhaseDto, string>> =
  ES.t.start.basaltPhase;
