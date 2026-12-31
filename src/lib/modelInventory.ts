/**
 * Model Studio (T5): espejo del contrato de
 * `src-tauri/src/engines/model_inventory.rs` + wrappers de sus comandos.
 *
 * Reglas del módulo:
 * - La interfaz NO decide nada: muestra el inventario que da Rust (qué es
 *   cada modelo, su versión, si cabe y qué acciones admite).
 * - Borrar y actualizar envían SOLO el nombre del paquete de la tabla; la
 *   ruta la deriva Rust. Las carpetas solo cambian la lista.
 */

import { Channel, invoke } from "@tauri-apps/api/core";
import { trackDownload } from "./downloadSignal";
import {
  isAnswers,
  isCandidate,
  isExcludedModel,
  isUse,
  type AnswersDto,
  type CandidateDto,
  type ExcludedModelDto,
  type UseDto,
} from "./recommender";
import { isNullableUiText, isUiText, isUiTextArray, type UiTextDto } from "./uiText";
import { BackendError, contractShapeMessage, type BackendMessage, type ContractKey } from "./contractError";
import {
  asBasaltDownloadError,
  BasaltDownloadError,
  isBasaltDownloadProgress,
  isBasaltDownloadReport,
  type BasaltDownloadProgressDto,
  type BasaltDownloadReportDto,
} from "./basaltModels";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

export type ModelEngineDto = "basalt" | "strata" | "llama-cpp";
/** En el orden en que se ofrecen. */
export const MODEL_ENGINES: readonly ModelEngineDto[] = ["basalt", "strata", "llama-cpp"];
export type ModelOriginDto = "appDownload" | "appFolder" | "profile" | "userFolder" | "strataPlace";
export type IdentificationStatusDto = "identified" | "unidentified";
export type VersionStatusDto = "current" | "earlier" | "unknown";
export type FitVerdictDto = "fits" | "doesNotFit" | "unverified";
export type StartActionDto = "flow" | "assistant";
export type UpdateActionDto = "replace" | "downloadPublished";
export type SizeSourceDto = "file" | "documented" | "unknown";
export type FolderStatusDto = "ok" | "missing" | "unavailable";

export interface IdentificationDto {
  status: IdentificationStatusDto;
  variantId: string | null;
  label: string | null;
  modelName: string | null;
  reason: UiTextDto | null;
}

export interface VersionDto {
  status: VersionStatusDto;
  detail: UiTextDto;
}

export interface FitDto {
  verdict: FitVerdictDto;
  reason: UiTextDto;
}

export interface ProfileUseDto {
  engineId: string;
  profileId: string;
  profileName: string;
}

export interface ActionsDto {
  start: StartActionDto | null;
  update: UpdateActionDto | null;
  packId: string | null;
  delete: boolean;
  hide: boolean;
}

export interface InventoryModelDto {
  key: string;
  engine: ModelEngineDto;
  name: string;
  path: string;
  sizeBytes: number | null;
  sizeSource: SizeSourceDto;
  origins: ModelOriginDto[];
  identification: IdentificationDto;
  version: VersionDto;
  usedBy: ProfileUseDto[];
  fit: FitDto | null;
  actions: ActionsDto;
  hidden: boolean;
  candidate: CandidateDto | null;
}

export interface ModelFolderDto {
  path: string;
  status: FolderStatusDto;
  reason: UiTextDto | null;
}

export interface ModelFoldersDto {
  folders: ModelFolderDto[];
  hidden: string[];
  maxFolders: number;
}

export interface ModelScanLimitsDto {
  maxDepth: number;
  maxDirsPerRoot: number;
  maxEntriesPerRoot: number;
  maxUserFolders: number;
  maxModels: number;
  maxMillisPerRoot: number;
  maxMillisTotal: number;
}

export interface ModelInventoryDto {
  schemaVersion: number;
  scannedAtMs: number;
  models: InventoryModelDto[];
  hiddenCount: number;
  folders: ModelFoldersDto;
  foldersError: UiTextDto | null;
  appModelsDir: string | null;
  warnings: UiTextDto[];
  truncated: boolean;
  limits: ModelScanLimitsDto;
}

export interface ModelDeleteReportDto {
  packId: string;
  path: string;
  freedBytes: number;
  pendingCleanup: boolean;
  removedProfiles: ProfileUseDto[];
  keptProfiles: ProfileUseDto[];
  profileErrors: UiTextDto[];
}

export interface ModelInventoryErrorDto {
  code: string;
  message: UiTextDto;
}

/** Versión del contrato que entiende esta interfaz. */
export const MODEL_INVENTORY_SCHEMA_VERSION = 1;

/* ─────────────── Guardas ─────────────── */

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isCount(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function oneOf<T extends string>(options: readonly T[]) {
  return (value: unknown): value is T =>
    typeof value === "string" && (options as readonly string[]).includes(value);
}

function isNullableString(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

const isEngine = oneOf<ModelEngineDto>(MODEL_ENGINES);
const isOrigin = oneOf<ModelOriginDto>([
  "appDownload",
  "appFolder",
  "profile",
  "userFolder",
  "strataPlace",
]);
const isIdentificationStatus = oneOf<IdentificationStatusDto>(["identified", "unidentified"]);
const isVersionStatus = oneOf<VersionStatusDto>(["current", "earlier", "unknown"]);
const isFitVerdict = oneOf<FitVerdictDto>(["fits", "doesNotFit", "unverified"]);
const isStartAction = oneOf<StartActionDto>(["flow", "assistant"]);
const isUpdateAction = oneOf<UpdateActionDto>(["replace", "downloadPublished"]);
const isSizeSource = oneOf<SizeSourceDto>(["file", "documented", "unknown"]);
const isFolderStatus = oneOf<FolderStatusDto>(["ok", "missing", "unavailable"]);

export function isIdentification(value: unknown): value is IdentificationDto {
  if (!isRecord(value) || !isIdentificationStatus(value.status)) return false;
  const identified = value.status === "identified";
  return (
    isNullableString(value.variantId) &&
    isNullableString(value.label) &&
    isNullableString(value.modelName) &&
    isNullableUiText(value.reason) &&
    // Identificado ⇔ trae variante y no trae motivo.
    (value.variantId !== null) === identified &&
    (value.reason === null) === identified
  );
}

export function isProfileUse(value: unknown): value is ProfileUseDto {
  return (
    isRecord(value) &&
    typeof value.engineId === "string" &&
    typeof value.profileId === "string" &&
    typeof value.profileName === "string"
  );
}

export function isActions(value: unknown): value is ActionsDto {
  return (
    isRecord(value) &&
    (value.start === null || isStartAction(value.start)) &&
    (value.update === null || isUpdateAction(value.update)) &&
    isNullableString(value.packId) &&
    typeof value.delete === "boolean" &&
    typeof value.hide === "boolean" &&
    // Borrar o actualizar siempre llevan el paquete.
    (!(value.delete || value.update !== null) || typeof value.packId === "string")
  );
}

export function isInventoryModel(value: unknown): value is InventoryModelDto {
  if (!isRecord(value)) return false;
  const fit = value.fit;
  const version = value.version;
  return (
    typeof value.key === "string" &&
    value.key !== "" &&
    isEngine(value.engine) &&
    typeof value.name === "string" &&
    typeof value.path === "string" &&
    (value.sizeBytes === null || isCount(value.sizeBytes)) &&
    isSizeSource(value.sizeSource) &&
    Array.isArray(value.origins) &&
    value.origins.length > 0 &&
    value.origins.every(isOrigin) &&
    isIdentification(value.identification) &&
    isRecord(version) &&
    isVersionStatus(version.status) &&
    isUiText(version.detail) &&
    Array.isArray(value.usedBy) &&
    value.usedBy.every(isProfileUse) &&
    (fit === null || (isRecord(fit) && isFitVerdict(fit.verdict) && isUiText(fit.reason))) &&
    isActions(value.actions) &&
    typeof value.hidden === "boolean" &&
    (value.candidate === null || isCandidate(value.candidate)) &&
    // «Empezar con este» por el flujo de T2 necesita su candidato.
    ((value.actions as ActionsDto).start === "flow") === (value.candidate !== null)
  );
}

export function isModelFolders(value: unknown): value is ModelFoldersDto {
  return (
    isRecord(value) &&
    Array.isArray(value.folders) &&
    value.folders.every(
      (folder) =>
        isRecord(folder) &&
        typeof folder.path === "string" &&
        isFolderStatus(folder.status) &&
        isNullableUiText(folder.reason),
    ) &&
    Array.isArray(value.hidden) &&
    value.hidden.every((path) => typeof path === "string") &&
    isCount(value.maxFolders)
  );
}

function isLimits(value: unknown): value is ModelScanLimitsDto {
  return (
    isRecord(value) &&
    isCount(value.maxDepth) &&
    isCount(value.maxDirsPerRoot) &&
    isCount(value.maxEntriesPerRoot) &&
    isCount(value.maxUserFolders) &&
    isCount(value.maxModels) &&
    isCount(value.maxMillisPerRoot) &&
    isCount(value.maxMillisTotal)
  );
}

export function isModelInventory(value: unknown): value is ModelInventoryDto {
  return (
    isRecord(value) &&
    value.schemaVersion === MODEL_INVENTORY_SCHEMA_VERSION &&
    isCount(value.scannedAtMs) &&
    Array.isArray(value.models) &&
    value.models.every(isInventoryModel) &&
    isCount(value.hiddenCount) &&
    isModelFolders(value.folders) &&
    isNullableUiText(value.foldersError) &&
    isNullableString(value.appModelsDir) &&
    isUiTextArray(value.warnings) &&
    typeof value.truncated === "boolean" &&
    isLimits(value.limits)
  );
}

export function isModelDeleteReport(value: unknown): value is ModelDeleteReportDto {
  return (
    isRecord(value) &&
    typeof value.packId === "string" &&
    typeof value.path === "string" &&
    isCount(value.freedBytes) &&
    typeof value.pendingCleanup === "boolean" &&
    Array.isArray(value.removedProfiles) &&
    value.removedProfiles.every(isProfileUse) &&
    Array.isArray(value.keptProfiles) &&
    value.keptProfiles.every(isProfileUse) &&
    isUiTextArray(value.profileErrors)
  );
}

export function isModelInventoryError(value: unknown): value is ModelInventoryErrorDto {
  return isRecord(value) && typeof value.code === "string" && value.code !== "" && isUiText(value.message);
}

/* ─────────────── Error ─────────────── */

export class ModelInventoryError extends BackendError {
  constructor(
    readonly code: string,
    message: BackendMessage,
  ) {
    super(message);
    this.name = "ModelInventoryError";
  }
}

function asInventoryError(rejection: unknown): ModelInventoryError {
  if (isModelInventoryError(rejection)) {
    return new ModelInventoryError(rejection.code, rejection.message);
  }
  return new ModelInventoryError(
    "ipcRejected",
    isUiText(rejection)
      ? rejection
      : rejection instanceof Error
        ? rejection.message
        : String(rejection),
  );
}

async function call<T>(
  command: string,
  args: Record<string, unknown> | undefined,
  guard: (value: unknown) => value is T,
  contract: ContractKey,
): Promise<T> {
  let response: unknown;
  try {
    response = await invoke(command, args);
  } catch (rejection) {
    throw asInventoryError(rejection);
  }
  if (!guard(response)) {
    throw new ModelInventoryError("ipcRejected", contractShapeMessage(contract));
  }
  return response;
}

/* ─────────────── Comandos IPC ─────────────── */

/** Inventario completo (solo lectura). */
export function modelInventory(): Promise<ModelInventoryDto> {
  return call("model_inventory", undefined, isModelInventory, "modelInventory");
}

export function modelFoldersList(): Promise<ModelFoldersDto> {
  return call("model_folders_list", undefined, isModelFolders, "modelFolders");
}

/** Recuerda una carpeta (elegida con el diálogo nativo). */
export function modelFoldersAdd(path: string): Promise<ModelFoldersDto> {
  return call("model_folders_add", { path }, isModelFolders, "modelFolders");
}

/** Deja de buscar en una carpeta (no toca archivos). */
export function modelFoldersRemove(path: string): Promise<ModelFoldersDto> {
  return call("model_folders_remove", { path }, isModelFolders, "modelFolders");
}

/** Quita (o devuelve) un modelo de la lista (no toca archivos). */
export function modelSetHidden(path: string, hidden: boolean): Promise<ModelFoldersDto> {
  return call("model_set_hidden", { path, hidden }, isModelFolders, "modelFolders");
}

/** Borra un paquete descargado por la app (solo el nombre del paquete). */
export function modelDelete(packId: string, removeProfiles: boolean): Promise<ModelDeleteReportDto> {
  return call("model_delete", { packId, removeProfiles }, isModelDeleteReport, "modelDelete");
}

/** «Actualizar a la versión publicada»: mismo progreso y errores que la
 *  descarga de un paquete de Basalt. */
export async function modelUpdate(
  packId: string,
  onProgress?: (progress: BasaltDownloadProgressDto) => void,
): Promise<BasaltDownloadReportDto> {
  const channel = new Channel<BasaltDownloadProgressDto>((message) => {
    if (onProgress !== undefined && isBasaltDownloadProgress(message)) onProgress(message);
  });
  let response: unknown;
  try {
    response = await trackDownload(invoke("model_update", { packId, onProgress: channel }));
  } catch (rejection) {
    throw asBasaltDownloadError(rejection);
  }
  if (!isBasaltDownloadReport(response)) {
    throw new BasaltDownloadError("ipcRejected", contractShapeMessage("basaltDownload"), null, false);
  }
  return response;
}

/* ─────────────── Catálogo (T5, fase 3) ─────────────── */

/** Qué se puede hacer con una variante desde el catálogo. */
export type CatalogStartDto = "installAndStart" | "startWithThis";

/** Qué distingue a una variante de las otras de su modelo (según la fuente). */
export interface VariantNoteDto {
  text: UiTextDto;
  /** `null` = la fuente no documenta ninguna diferencia. */
  source: UiTextDto | null;
}

export interface CatalogRowDto {
  candidate: CandidateDto;
  fit: FitDto;
  /** Usos que documenta la ficha del modelo («sin dato» no cuenta). */
  uses: UseDto[];
  /** `null` = es la única variante de su modelo con ese motor. */
  variantNote: VariantNoteDto | null;
  start: CatalogStartDto | null;
}

export interface ModelCatalogDto {
  schemaVersion: number;
  knowledgeVersion: string;
  knowledgeGatheredOn: string;
  /** Respuestas con las que se ha ordenado, y los usos que cuentan. */
  answers: AnswersDto;
  effectiveUses: UseDto[];
  /** Reglas del recomendador (Avanzado). */
  rules: UiTextDto[];
  /** En el orden del recomendador: la primera es la que recomienda «Empezar». */
  rows: CatalogRowDto[];
  excludedModels: ExcludedModelDto[];
}

export const MODEL_CATALOG_SCHEMA_VERSION = 2;

const isCatalogStart = oneOf<CatalogStartDto>(["installAndStart", "startWithThis"]);

function isFit(value: unknown): value is FitDto {
  return isRecord(value) && isFitVerdict(value.verdict) && isUiText(value.reason);
}

function isVariantNote(value: unknown): value is VariantNoteDto {
  return isRecord(value) && isUiText(value.text) && (value.source === null || isUiText(value.source));
}

export function isCatalogRow(value: unknown): value is CatalogRowDto {
  if (!isRecord(value) || !isCandidate(value.candidate) || !isFit(value.fit)) return false;
  const candidate = value.candidate;
  const start = value.start;
  return (
    Array.isArray(value.uses) &&
    value.uses.every(isUse) &&
    value.uses.includes("chat") &&
    (value.variantNote === null || isVariantNote(value.variantNote)) &&
    (start === null || isCatalogStart(start)) &&
    // Solo se ofrece lo que cabe, y «Empezar con este» solo si ya está.
    (start !== null) === (candidate.eligible && value.fit.verdict === "fits") &&
    (start === null || (start === "startWithThis") === candidate.present)
  );
}

export function isModelCatalog(value: unknown): value is ModelCatalogDto {
  return (
    isRecord(value) &&
    value.schemaVersion === MODEL_CATALOG_SCHEMA_VERSION &&
    typeof value.knowledgeVersion === "string" &&
    typeof value.knowledgeGatheredOn === "string" &&
    isAnswers(value.answers) &&
    Array.isArray(value.effectiveUses) &&
    value.effectiveUses.every(isUse) &&
    isUiTextArray(value.rules) &&
    Array.isArray(value.rows) &&
    value.rows.every(isCatalogRow) &&
    // Una sola «mejor para ti», y va la primera.
    value.rows.every((row, index) => row.candidate.rank !== 1 || index === 0) &&
    Array.isArray(value.excludedModels) &&
    value.excludedModels.every(isExcludedModel)
  );
}

/** Todas las variantes, ordenadas para esas respuestas y con el veredicto de este
 *  equipo (solo lectura). */
export function modelCatalog(answers: AnswersDto): Promise<ModelCatalogDto> {
  return call("model_catalog", { answers }, isModelCatalog, "modelCatalog");
}
