/**
 * Strata (T1.7B-1): catálogo documentado de modelos, encaje, descubrimiento
 * de solo lectura y descarga vía `strata install`.
 *
 * Wrappers de los comandos IPC `strata_models_scan`, `strata_model_catalog`,
 * `strata_model_download`, `strata_model_cards` (CORRECCIÓN 2 T1.7B:
 * reescritura de tarjetas de un modelo ya descargado),
 * `strata_model_download_cancel` y `strata_model_download_status` (espejo de
 * `src-tauri/src/engines/strata_models.rs` y
 * `src-tauri/src/engines/strata_download.rs`).
 *
 * Reglas del módulo (espejo de Rust):
 * - El CATÁLOGO lo fija el backend (tabla declarativa de los modelos que
 *   `docs/MODELS.md` documenta para Strata, con fuente por fila): la interfaz
 *   solo muestra filas y veredictos. El ENCAJE lo evalúa el backend (puro)
 *   frente a los hechos del equipo: la interfaz nunca lo recalcula.
 * - «sin verificar» (`unverified`) es un veredicto de primera clase: sin
 *   cifra documentada o sin hecho verificable no se afirma encaje ni
 *   rechazo (nunca se inventa un diagnóstico).
 * - El escaneo de modelos ya presentes es de SOLO LECTURA: nunca escribe,
 *   nunca lanza procesos, nunca toca la red.
 * - La descarga exige CONFIRMACIÓN explícita por contrato (`confirmed`): sin
 *   ella el backend no lanza nada. Solo familias/modelos del catálogo
 *   documentado (fail-closed) y contexto acotado a los límites del setup.
 * - La descarga NUNCA borra modelos ajenos: de lo escrito por otros
 *   instaladores de Strata no se toca nada.
 * - Los rechazos viajan con código estable (`{code, message}`): la interfaz
 *   diferencia el motivo (confirmación, catálogo, espacio, cancelación…).
 */

import { Channel, invoke } from "@tauri-apps/api/core";
import { trackDownload } from "./downloadSignal";
import { isUiText, isUiTextArray, type UiTextDto } from "./uiText";
import type { CertaintyDto } from "./guidedSetup";
import {
  BackendError,
  contractShapeMessage,
  isBackendMessage,
  type BackendMessage,
} from "./contractError";
import { ES } from "../i18n";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Veredicto de encaje (código cerrado; `unverified` = «sin verificar»). */
export type StrataFitVerdictDto = "fits" | "doesNotFit" | "unverified";

/** Hechos del equipo usados por la evaluación de encaje (espejo de
 *  `FitFacts`). Todo campo nullable es «desconocido declarado»: nunca se
 *  afirma rechazo por ausencia de hecho. */
export interface StrataFitFactsDto {
  ramTotalBytes: number | null;
  vramTotalBytes: number | null;
  unifiedTotalBytes: number | null;
  unifiedAvailable: boolean;
  nvidiaGpus: boolean;
  nvidiaDetectionConclusive: boolean;
  diskFreeBytes: number | null;
}

/** Encaje de una fila del catálogo frente a los hechos del equipo (espejo de
 *  `StrataModelFitDto`): veredicto + por qué legible, de memoria y de
 *  espacio. La interfaz muestra los veredictos; NUNCA los recalcula. */
export interface StrataModelFitDto {
  fit: StrataFitVerdictDto;
  fitDetail: UiTextDto;
  /** No cabe entero en la tarjeta, pero si ya está en el equipo se puede usar
   *  con el resto en la RAM; `null` = cabe, o ni así. */
  shared: UiTextDto | null;
  space: StrataFitVerdictDto;
  spaceDetail: UiTextDto;
  /** Descarga TOTAL documentada (GB decimales); `null` = sin cifras. */
  downloadTotalGb: number | null;
}

/** Fila del catálogo documentado (espejo de `StrataCatalogRowDto`). Las
 *  cifras son las QUE DOCUMENTA LA FUENTE (GB decimales tal cual las cita);
 *  `memoryCriterion` es el nombre estable del criterio documentado + sus
 *  cifras (la interfaz lo describe, nunca lo recalcula). */
export interface StrataCatalogRowDto {
  family: string;
  model: string;
  label: string;
  provider: string;
  downloadGb: number | null;
  extraDownloadGb: number | null;
  downloadTotalGb: number | null;
  memoryCriterion: string;
  nvidiaOnly: boolean;
  note: UiTextDto;
  source: UiTextDto;
  fit: StrataModelFitDto;
  /** Plan de tarjetas para este modelo en este equipo (CORRECCIÓN 2
   *  T1.7B): UNA tarjeta principal cuando el requisito documentado cabe en
   *  ella; varias, si no. */
  cardPlan: StrataCardPlanDto;
}

/** Modo de tarjetas que la app propone (código cerrado; espejo de
 *  `StrataCardMode`). */
export type StrataCardModeDto = "single" | "multiple";

/** Plan de tarjetas de una fila del catálogo (espejo de
 *  `StrataCardPlanDto`): el modo propuesto, la tarjeta principal (índice
 *  nvidia-smi) y la explicación legible con su certeza. */
export interface StrataCardPlanDto {
  mode: StrataCardModeDto;
  gpuIndex: number | null;
  gpuName: string | null;
  gpuVramGb: number | null;
  requirementGb: number | null;
  reason: UiTextDto;
  certainty: CertaintyDto;
}

/** Informe del catálogo (espejo de `StrataModelCatalogReportDto`). */
export interface StrataModelCatalogReportDto {
  schemaVersion: number;
  rows: StrataCatalogRowDto[];
  facts: StrataFitFactsDto;
  catalogAtMs: number;
}

/** Lugar de run configs del escaneo (espejo de `StrataConfigPlaceDto`). */
export interface StrataConfigPlaceDto {
  path: string;
  /** Fuente documentada de discovery.py (`explicit`, `datadir`,
   *  `remembered`, `app`) o `default` (el lugar por defecto). */
  source: string;
  configCount: number;
}

/** Run config ya presente (espejo de `StrataRunConfigDto`; solo lectura). */
export interface StrataRunConfigDto {
  tag: string;
  path: string;
  placeSource: string;
  modelName: string | null;
  arch: string | null;
  port: number | null;
  /** Las tarjetas que la run config usa (numeración nvidia-smi; CORRECCIÓN 2
   *  T1.7B). `null` = sin ese campo o ilegible (declarado, nunca se
   *  adivina). */
  gpu: number[] | null;
}

/** Carpeta de datos destino del escaneo (espejo de `StrataDataFolderDto`). */
export interface StrataDataFolderDto {
  path: string;
  /** Fuente (`settings`, `app`, `documents`, `default`). */
  source: string;
}

/** Informe del escaneo de modelos ya presentes (espejo de
 *  `StrataModelsScanReportDto`; solo lectura, sin red ni procesos). */
export interface StrataModelsScanReportDto {
  schemaVersion: number;
  places: StrataConfigPlaceDto[];
  runConfigs: StrataRunConfigDto[];
  mainInstall: StrataConfigPlaceDto;
  dataFolder: StrataDataFolderDto;
  /** Avisos parciales DECLARADOS (lecturas fallidas, truncamientos,
   *  limitaciones): nunca derruban el informe. */
  warnings: UiTextDto[];
  scannedAtMs: number;
}

/** Progreso de una descarga en curso (espejo de
 *  `StrataDownloadProgressDto`): bytes REALES de la descarga que reporta el
 *  instalador de Strata (nunca porcentajes inventados), la fase derivada de
 *  su etiqueta (CORRECCIÓN 2 T1.7B) y el momento de observación (con el que
 *  la interfaz calcula velocidad/tiempo restante —como estimación— y detecta
 *  el silencio del descargador sin quedarse congelada). */
/** Fase de la descarga de Strata (espejo de `StrataDownloadPhase`). */
export type StrataDownloadPhaseDto =
  | "downloading"
  | "verifying"
  | "draft"
  | "preparing"
  /** Pasos previos a la descarga: lo que el modelo necesita para funcionar. */
  | "installing"
  /** Escribiendo la configuración de arranque. */
  | "configuring";

/** Estado LLANO del medidor de la descarga (CORRECCIÓN 3 T1.7B; espejo de
 *  `StrataDownloadState`): lo deriva el backend de datos REALES (evento de
 *  Strata + contadores de E/S del sistema); la interfaz lo muestra y nunca
 *  lo recalcula. */
export type StrataDownloadStateDto =
  /** Actividad medida normal (la descarga escribe a ritmo). */
  | "active"
  /** Tramo final lento: «Terminando la descarga (últimos trozos, va más
   *  lento)». */
  | "finishing"
  /** Comprobando el archivo (Strata LEE, no escribe). */
  | "verifying"
  /** Esperando al servidor (sin actividad medida). */
  | "waiting";

/** Qué término manda en el progreso mostrado (CORRECCIÓN 3 T1.7B + 3b;
 *  espejo de `StrataProgressSource`). */
export type StrataProgressSourceDto =
  /** Manda el mayor done_bytes recibido de Strata (evento real). */
  | "strataEvent"
  /** Manda la medida del sistema: bytes ya presentes al lanzar la fase +
   *  escritos medidos desde el lanzamiento. El progreso mostrado es el
   *  MÁXIMO de ambos términos (acotado al total): la medida manda cuando
   *  es mayor y la barra NUNCA retrocede (CORRECCIÓN 3b). */
  | "estimated";

export interface StrataDownloadProgressDto {
  phase: StrataDownloadPhaseDto;
  state: StrataDownloadStateDto;
  label: string;
  /** Bytes MOSTRADOS como progreso (CORRECCIÓN 3b, MONOTÓNICOS por
   *  fase+etiqueta): máximo entre el mayor done_bytes recibido de Strata y
   *  (bytes ya presentes al lanzar la fase + bytes escritos medidos por el
   *  sistema desde el lanzamiento), acotado al total. NUNCA retroceden: un
   *  evento repetido o menor no los baja. */
  doneBytes: number;
  /** Bytes totales de la fase+etiqueta en curso (tope de `doneBytes`). */
  totalBytes: number;
  /** Qué término manda ahora en `doneBytes`: el mayor evento de Strata o
   *  la medida del sistema. */
  doneSource: StrataProgressSourceDto;
  observedAtMs: number;
  /** Bytes CRUDOS del último evento REAL de Strata (0 = todavía no hay
   *  evento real): la procedencia de lo que Strata dijo la última vez (la
   *  regla del progreso mostrado usa el MAYOR done_bytes de la fase). */
  lastEventDoneBytes: number;
  /** Momento del último evento REAL de Strata (epoch ms; 0 = todavía no
   *  hay evento real). */
  lastEventAtMs: number;
  /** Bytes ESCRITOS medidos por el sistema para todo el árbol de la
   *  descarga (job, contadores del kernel, acumulados desde el
   *  lanzamiento). 0 = sin medición disponible (declarado). */
  measuredWriteBytes: number;
  /** Bytes LEÍDOS medidos por el sistema (mismos contadores: la fase
   *  «Comprobando el archivo» LEE —SHA-256—, no escribe). */
  measuredReadBytes: number;
  /** Momento de la última muestra de E/S (epoch ms; 0 = sin muestras). */
  measuredAtMs: number;
  /** Velocidad de ESCRITURA medida (bytes/s): media móvil de ~5 s de los
   *  contadores del job (estimación: cubren todo el árbol). 0 = no
   *  calculable. */
  writeSpeedBytesPerSec: number;
  /** Velocidad de LECTURA medida (bytes/s): media móvil ~5 s. 0 = no
   *  calculable. */
  readSpeedBytesPerSec: number;
  /** Momento en que los contadores de E/S avanzaron por última vez
   *  (epoch ms; sin avances, el inicio de la medición). La interfaz
   *  declara el silencio (2 min) SOLO contra esta referencia: si los
   *  contadores avanzan, NUNCA «sin noticias». 0 = sin medición
   *  disponible. */
  lastActivityMs: number;
}

/** Informe de una descarga completada (espejo de
 *  `StrataDownloadReportDto`). */
export interface StrataDownloadReportDto {
  installationId: string;
  family: string;
  model: string;
  contextTokens: number;
  /** Ruta de la run config escrita por el instalador (evento `done` del
   *  flujo jsonl); `null` = el instalador no la escribió (declarado). */
  runConfig: string | null;
  finishedAtMs: number;
}

/** Estado de la descarga en curso (espejo de `StrataDownloadStatusDto`;
 *  remontaje de la interfaz sin esperar el siguiente evento del canal). */
export interface StrataDownloadStatusDto {
  inProgress: boolean;
  installationId: string | null;
  family: string | null;
  model: string | null;
  startedAtMs: number | null;
  progress: StrataDownloadProgressDto | null;
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const FIT_VERDICTS: readonly string[] = ["fits", "doesNotFit", "unverified"];

const PLACE_SOURCES: readonly string[] = [
  "explicit",
  "datadir",
  "remembered",
  "app",
  "default",
];

const DATA_FOLDER_SOURCES: readonly string[] = [
  "settings",
  "app",
  "documents",
  "default",
];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNullableNumber(value: unknown): boolean {
  return value === null || (typeof value === "number" && Number.isFinite(value));
}

function isNonNegativeInteger(value: unknown): boolean {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

function isNullableString(value: unknown): boolean {
  return value === null || typeof value === "string";
}

/** Reconoce los hechos de encaje (todo campo presente; los nullable,
 *  «desconocido declarado»). */
export function isStrataFitFacts(value: unknown): value is StrataFitFactsDto {
  if (!isRecord(value)) return false;
  return (
    isNullableNumber(value.ramTotalBytes) &&
    isNullableNumber(value.vramTotalBytes) &&
    isNullableNumber(value.unifiedTotalBytes) &&
    typeof value.unifiedAvailable === "boolean" &&
    typeof value.nvidiaGpus === "boolean" &&
    typeof value.nvidiaDetectionConclusive === "boolean" &&
    isNullableNumber(value.diskFreeBytes)
  );
}

/** Reconoce el encaje de una fila (veredictos del código cerrado + porqués). */
export function isStrataModelFit(value: unknown): value is StrataModelFitDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.fit === "string" &&
    FIT_VERDICTS.includes(value.fit) &&
    isUiText(value.fitDetail) &&
    (value.shared === null || isUiText(value.shared)) &&
    typeof value.space === "string" &&
    FIT_VERDICTS.includes(value.space) &&
    isUiText(value.spaceDetail) &&
    isNullableNumber(value.downloadTotalGb)
  );
}

/** Reconoce el plan de tarjetas de una fila (CORRECCIÓN 2 T1.7B). */
export function isStrataCardPlan(value: unknown): value is StrataCardPlanDto {
  if (!isRecord(value)) return false;
  return (
    (value.mode === "single" || value.mode === "multiple") &&
    (value.gpuIndex === null || isNonNegativeInteger(value.gpuIndex)) &&
    isNullableString(value.gpuName) &&
    isNullableNumber(value.gpuVramGb) &&
    isNullableNumber(value.requirementGb) &&
    isUiText(value.reason) &&
    typeof value.certainty === "string" &&
    ["documented", "estimated", "prudentDefault", "machineFact"].includes(
      value.certainty,
    )
  );
}

/** Reconoce una fila del catálogo documentado. */
export function isStrataCatalogRow(value: unknown): value is StrataCatalogRowDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.family === "string" &&
    value.family !== "" &&
    typeof value.model === "string" &&
    value.model !== "" &&
    typeof value.label === "string" &&
    typeof value.provider === "string" &&
    isNullableNumber(value.downloadGb) &&
    isNullableNumber(value.extraDownloadGb) &&
    isNullableNumber(value.downloadTotalGb) &&
    typeof value.memoryCriterion === "string" &&
    value.memoryCriterion !== "" &&
    typeof value.nvidiaOnly === "boolean" &&
    isUiText(value.note) &&
    isUiText(value.source) &&
    isStrataModelFit(value.fit) &&
    isStrataCardPlan(value.cardPlan)
  );
}

/** Reconoce el informe completo del catálogo. */
export function isStrataModelCatalogReport(
  value: unknown,
): value is StrataModelCatalogReportDto {
  if (!isRecord(value)) return false;
  return (
    isNonNegativeInteger(value.schemaVersion) &&
    Array.isArray(value.rows) &&
    value.rows.every(isStrataCatalogRow) &&
    isStrataFitFacts(value.facts) &&
    isNonNegativeInteger(value.catalogAtMs)
  );
}

/** Reconoce un lugar de run configs. */
export function isStrataConfigPlace(value: unknown): value is StrataConfigPlaceDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.path === "string" &&
    value.path !== "" &&
    typeof value.source === "string" &&
    PLACE_SOURCES.includes(value.source) &&
    isNonNegativeInteger(value.configCount)
  );
}

/** Reconoce una run config listada. */
export function isStrataRunConfig(value: unknown): value is StrataRunConfigDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.tag === "string" &&
    value.tag !== "" &&
    typeof value.path === "string" &&
    value.path !== "" &&
    typeof value.placeSource === "string" &&
    PLACE_SOURCES.includes(value.placeSource) &&
    isNullableString(value.modelName) &&
    isNullableString(value.arch) &&
    isNullableNumber(value.port) &&
    (value.gpu === null ||
      (Array.isArray(value.gpu) &&
        value.gpu.every((index) => isNonNegativeInteger(index))))
  );
}

/** Reconoce la carpeta de datos destino. */
export function isStrataDataFolder(value: unknown): value is StrataDataFolderDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.path === "string" &&
    value.path !== "" &&
    typeof value.source === "string" &&
    DATA_FOLDER_SOURCES.includes(value.source)
  );
}

/** Reconoce el informe del escaneo de modelos ya presentes. */
export function isStrataModelsScanReport(
  value: unknown,
): value is StrataModelsScanReportDto {
  if (!isRecord(value)) return false;
  return (
    isNonNegativeInteger(value.schemaVersion) &&
    Array.isArray(value.places) &&
    value.places.every(isStrataConfigPlace) &&
    Array.isArray(value.runConfigs) &&
    value.runConfigs.every(isStrataRunConfig) &&
    isStrataConfigPlace(value.mainInstall) &&
    isStrataDataFolder(value.dataFolder) &&
    isUiTextArray(value.warnings) &&
    isNonNegativeInteger(value.scannedAtMs)
  );
}

/** Reconoce el progreso de una descarga (CORRECCIÓN 3 T1.7B: estado del
 *  medidor, procedencia y medición del sistema son obligatorios —una forma
 *  inesperada se descarta sin detener la descarga, nunca se inventa una
 *  cifra—). */
const STRATA_DOWNLOAD_PHASES: readonly string[] = [
  "downloading",
  "verifying",
  "draft",
  "preparing",
  "installing",
  "configuring",
];

const STRATA_DOWNLOAD_STATES: readonly string[] = [
  "active",
  "finishing",
  "verifying",
  "waiting",
];

const STRATA_PROGRESS_SOURCES: readonly string[] = ["strataEvent", "estimated"];

export function isStrataDownloadProgress(
  value: unknown,
): value is StrataDownloadProgressDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.phase === "string" &&
    STRATA_DOWNLOAD_PHASES.includes(value.phase) &&
    typeof value.state === "string" &&
    STRATA_DOWNLOAD_STATES.includes(value.state) &&
    typeof value.label === "string" &&
    isNonNegativeInteger(value.doneBytes) &&
    isNonNegativeInteger(value.totalBytes) &&
    typeof value.doneSource === "string" &&
    STRATA_PROGRESS_SOURCES.includes(value.doneSource) &&
    isNonNegativeInteger(value.observedAtMs) &&
    isNonNegativeInteger(value.lastEventDoneBytes) &&
    isNonNegativeInteger(value.lastEventAtMs) &&
    isNonNegativeInteger(value.measuredWriteBytes) &&
    isNonNegativeInteger(value.measuredReadBytes) &&
    isNonNegativeInteger(value.measuredAtMs) &&
    isNonNegativeInteger(value.writeSpeedBytesPerSec) &&
    isNonNegativeInteger(value.readSpeedBytesPerSec) &&
    isNonNegativeInteger(value.lastActivityMs)
  );
}

/** Reconoce el informe de una descarga completada. */
export function isStrataDownloadReport(value: unknown): value is StrataDownloadReportDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.installationId === "string" &&
    value.installationId !== "" &&
    typeof value.family === "string" &&
    typeof value.model === "string" &&
    isNonNegativeInteger(value.contextTokens) &&
    isNullableString(value.runConfig) &&
    isNonNegativeInteger(value.finishedAtMs)
  );
}

/** Reconoce el estado de la descarga en curso. */
export function isStrataDownloadStatus(value: unknown): value is StrataDownloadStatusDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.inProgress === "boolean" &&
    isNullableString(value.installationId) &&
    isNullableString(value.family) &&
    isNullableString(value.model) &&
    isNullableNumber(value.startedAtMs) &&
    (value.progress === null || isStrataDownloadProgress(value.progress))
  );
}

/** Error de los comandos de Strata: código estable + mensaje llano +
 *  (T1.7B corrección, opcional) detalle acotado y SANEADO de la ejecución
 *  fallida —código de salida + últimas líneas reales de stdout/stderr— para
 *  el modo avanzado. Solo existe en el fallo del instalador de Strata
 *  (`strataInstallFailed`): el resto de rechazos no tienen ejecución que
 *  detallar (campo ausente, nunca vacío inventado). */
export interface StrataCommandErrorDto {
  code: string;
  message: UiTextDto;
  detail?: UiTextDto;
}

/** Error propio de los comandos de Strata con código estable del backend.
 *  Los rechazos no estructurados (p. ej. un error interno de Tauri con
 *  cadena suelta) se declaran con el código `ipcRejected`: jamás se
 *  inventa un diagnóstico. `detail` (T1.7B) es opcional: lo que la propia
 *  ejecución produjo, saneado y acotado por el backend; `null` cuando el
 *  rechazo no trae detalle. */
export class StrataCommandError extends BackendError {
  readonly code: string;
  readonly detail: UiTextDto | null;
  /** T3b 4b-3: `message` es el texto con código de Rust (o la frase de una
   *  alerta de la app); la interfaz lo pinta con `errorText(error, i18n)` y
   *  el detalle con `uiText`. */
  constructor(code: string, message: BackendMessage, detail: UiTextDto | null = null) {
    super(message);
    this.name = "StrataCommandError";
    this.code = code;
    this.detail = detail;
  }
}

/** Extrae el error estructurado de un rechazo IPC de Strata; un rechazo sin
 *  forma reconocida se declara con `ipcRejected` (no se inventa el motivo).
 *  El `detail` (T1.7B) solo viaja si el backend lo serializó como cadena:
 *  cualquier otra forma se declara como ausencia de detalle. */
export function asStrataCommandError(rejection: unknown): StrataCommandError {
  if (rejection instanceof StrataCommandError) return rejection;
  // Rechazo como frase suelta, o (T3b 4b-3) como texto con código: el de los
  // comandos de escaneo y catálogo.
  if (typeof rejection === "string" || isUiText(rejection)) {
    return new StrataCommandError("ipcRejected", rejection);
  }
  if (rejection instanceof Error) {
    return new StrataCommandError("ipcRejected", rejection.message);
  }
  if (typeof rejection === "object" && rejection !== null) {
    const candidate = rejection as Record<string, unknown>;
    if (isBackendMessage(candidate.message)) {
      return new StrataCommandError(
        typeof candidate.code === "string" ? candidate.code : "ipcRejected",
        candidate.message,
        isUiText(candidate.detail) ? candidate.detail : null,
      );
    }
  }
  return new StrataCommandError("ipcRejected", ES.t.contract.rejectedStrata);
}

/** Códigos estables de rechazo de los comandos de Strata (espejo de
 *  `StrataDownloadError::code()` y de los errores de los comandos de
 *  catálogo/escaneo). */
export const STRATA_ERROR_CODES: readonly string[] = [
  // Descarga (`strata_model_download`) y reescritura de tarjetas
  // (`strata_model_cards`).
  "operationInProgress",
  "notAppManaged",
  "notStrataInstallation",
  "bundledRuntimeMissing",
  "unknownModel",
  "invalidContext",
  "invalidGpuIndex",
  "modelNotPresent",
  "unconfirmed",
  "insufficientSpace",
  "cancelled",
  "inactivityTimedOut",
  "spawnFailed",
  "strataInstallFailed",
  "internal",
];

/** Reconoce un rechazo `{code, message[, detail]}` bien formado (T1.7B:
 *  `detail` es opcional; si viene, debe ser cadena —lo que la ejecución
 *  produjo, saneado por el backend—; cualquier otra forma es inesperada). */
export function isStrataCommandError(value: unknown): value is StrataCommandErrorDto {
  if (!isRecord(value)) return false;
  if (typeof value.code !== "string" || value.code === "") return false;
  if (!isUiText(value.message)) return false;
  return value.detail === undefined || isUiText(value.detail);
}

/* ─────────────── Comandos IPC ─────────────── */

/**
 * Escaneo de SOLO LECTURA de modelos de Strata ya presentes (run configs +
 * carpeta de datos destino, resuelta como Strata la resuelve). Nunca
 * escribe, nunca lanza procesos, nunca toca la red. Si el backend rechaza el
 * comando, el rechazo se propaga con su código estable: la interfaz muestra
 * el error real, jamás un escaneo inventado.
 */
export async function strataModelsScan(): Promise<StrataModelsScanReportDto> {
  let response: unknown;
  try {
    response = await invoke("strata_models_scan");
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataModelsScanReport(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataScan"),
    );
  }
  return response;
}

/**
 * Catálogo documentado de modelos de Strata con encaje puro frente a los
 * hechos del equipo (`refresh = false` conserva la caché de hechos del
 * sistema). Solo lectura: el catálogo informa; no descarga nada.
 */
export async function strataModelCatalog(
  refresh: boolean,
): Promise<StrataModelCatalogReportDto> {
  let response: unknown;
  try {
    response = await invoke("strata_model_catalog", { refresh });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataModelCatalogReport(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataCatalog"),
    );
  }
  return response;
}

/**
 * Descarga un modelo documentado de Strata vía `strata install` (confirmación
 * EXPLÍCITA por contrato: sin `confirmed` el backend no lanza nada). El
 * progreso viaja por un `Channel` de Tauri (bytes reales del instalador,
 * nunca porcentajes inventados) y el estado es recuperable con
 * `strataModelDownloadStatus`. La descarga NUNCA borra modelos ajenos.
 */
export async function strataModelDownload(options: {
  readonly installationId: string;
  readonly family: string;
  readonly model: string;
  readonly contextTokens: number;
  /** Tarjeta única (índice nvidia-smi; CORRECCIÓN 2 T1.7B). `undefined`/
   *  `null` = el instalador aplica su política documentada. */
  readonly gpuIndex?: number | null;
  readonly confirmed: boolean;
  readonly onProgress?: (progress: StrataDownloadProgressDto) => void;
}): Promise<StrataDownloadReportDto> {
  // Canal de progreso por petición (sin canal global): Rust lo entrega en
  // el argumento `onProgress` del comando. Una actualización de forma
  // inesperada se descarta sin detener la descarga (jamás se inventa una
  // cifra).
  const channel = new Channel<StrataDownloadProgressDto>((message) => {
    if (options.onProgress === undefined) return;
    if (isStrataDownloadProgress(message)) options.onProgress(message);
  });
  let response: unknown;
  try {
    response = await trackDownload(
      invoke("strata_model_download", {
        installationId: options.installationId,
        family: options.family,
        model: options.model,
        contextTokens: options.contextTokens,
        gpuIndex: options.gpuIndex ?? null,
        confirmed: options.confirmed,
        onProgress: channel,
      }),
    );
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataDownloadReport(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataDownload"),
    );
  }
  return response;
}

/**
 * Reescribe la configuración de tarjetas de un modelo YA descargado con el
 * comando documentado de Strata SIN volver a descargar (CORRECCIÓN 2
 * T1.7B): el backend lanza `strata install ... [--gpu N] ... --yes
 * --no-start` —la lógica propia de Strata conserva lo que existe—. El
 * backend comprueba de antemano (solo lectura) que la run config del modelo
 * existe: si el modelo no está, el comando lo DECLARA (`modelNotPresent`) y
 * no lanza nada. Devuelve el mismo informe que la descarga (identidad + run
 * config reescrita).
 */
export async function strataModelCards(options: {
  readonly installationId: string;
  readonly family: string;
  readonly model: string;
  readonly contextTokens: number;
  /** Tarjeta única pedida (índice nvidia-smi). `undefined`/`null` = «todas»:
   *  el instalador aplica su política documentada. */
  readonly gpuIndex?: number | null;
  readonly confirmed: boolean;
}): Promise<StrataDownloadReportDto> {
  let response: unknown;
  try {
    response = await invoke("strata_model_cards", {
      installationId: options.installationId,
      family: options.family,
      model: options.model,
      contextTokens: options.contextTokens,
      gpuIndex: options.gpuIndex ?? null,
      confirmed: options.confirmed,
    });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataDownloadReport(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataRewrite"),
    );
  }
  return response;
}

/**
 * Cancela la descarga en curso (colaborativa: la capa de procesos la recoge
 * entre sondeos). Devuelve `true` si había descarga que cancelar.
 */
export async function strataModelDownloadCancel(): Promise<boolean> {
  try {
    return await invoke<boolean>("strata_model_download_cancel");
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
}

/**
 * Estado de la descarga en curso (remontaje de la interfaz: qué modelo se
 * está descargando + último progreso conocido). Solo lectura.
 */
export async function strataModelDownloadStatus(): Promise<StrataDownloadStatusDto> {
  let response: unknown;
  try {
    response = await invoke("strata_model_download_status");
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataDownloadStatus(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("downloadStatus"),
    );
  }
  return response;
}