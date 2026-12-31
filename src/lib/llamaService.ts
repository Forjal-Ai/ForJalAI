/**
 * llama.cpp (T7, fase 2a): perfiles, comprobación de sus archivos y arranque.
 * Espejo de `src-tauri/src/engines/llama.rs`.
 *
 * El motor y el modelo pueden ser los que instala y descarga ForJalAI (fase 2b) u
 * otros que ya estén en el equipo. Para arrancar solo viaja el identificador del
 * perfil; se para con `supervisorStop`, como los demás.
 */
import { invoke } from "@tauri-apps/api/core";
import { contractShapeMessage } from "./contractError";
import { isValidationIssue, type Listed, type ValidationIssueDto } from "./profiles";
import { asStrataCommandError, StrataCommandError } from "./strataModels";
import { isSupervisorStatus, type SupervisorStatusDto } from "./supervisor";
import { isKnob, type KnobDto, type Tuning } from "./tuning";
import { isNullableUiText, type UiTextDto } from "./uiText";

export const LLAMA_DEFAULT_PORT = 8080;

export interface LlamaProfileDto {
  /** Vacío al crear: lo asigna Rust. */
  id: string;
  name: string;
  /** Ruta de `llama-server.exe`. */
  exePath: string;
  /** Ruta del GGUF (la primera parte, si está dividido). */
  modelPath: string;
  port: number;
  /** Ajustes finos (`tuning.ts`). Sin ninguno, Rust omite la clave. */
  tuning?: Tuning;
}

export interface LlamaProfileEnvelopeDto {
  schemaVersion: number;
  createdAtMs: number;
  updatedAtMs: number;
  profile: LlamaProfileDto;
}

/** Lo que dice la cabecera del GGUF. `null` = no lo dice. */
export interface GgufInfoDto {
  architecture: string;
  name: string | null;
  contextLength: number | null;
  blockCount: number | null;
  /** `null` = modelo sin expertos. */
  expertCount: number | null;
  sizeBytes: number;
}

export interface LlamaProfileCheckDto {
  model: GgufInfoDto | null;
  tuning: KnobDto[];
  /** Por campo: `exePath`, `modelPath` o el identificador de un ajuste. */
  issues: ValidationIssueDto[];
  /** El reparto deja la tarjeta casi vacía y la RAM casi llena. Solo avisa. */
  notice: UiTextDto | null;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isCount = (value: unknown): value is number =>
  typeof value === "number" && Number.isInteger(value) && value >= 0;
const isText = (value: unknown): value is string => typeof value === "string" && value !== "";

export function isLlamaProfileEnvelope(value: unknown): value is LlamaProfileEnvelopeDto {
  if (!isRecord(value) || !isRecord(value.profile)) return false;
  const { profile } = value;
  return (
    isCount(value.schemaVersion) &&
    isCount(value.createdAtMs) &&
    isCount(value.updatedAtMs) &&
    isText(profile.id) &&
    typeof profile.name === "string" &&
    isText(profile.exePath) &&
    isText(profile.modelPath) &&
    isCount(profile.port) &&
    (profile.tuning === undefined || isRecord(profile.tuning))
  );
}

function isGgufInfo(value: unknown): value is GgufInfoDto {
  return (
    isRecord(value) &&
    isText(value.architecture) &&
    (value.name === null || typeof value.name === "string") &&
    [value.contextLength, value.blockCount, value.expertCount].every(
      (count) => count === null || isCount(count),
    ) &&
    isCount(value.sizeBytes)
  );
}

export function isLlamaProfileCheck(value: unknown): value is LlamaProfileCheckDto {
  return (
    isRecord(value) &&
    (value.model === null || isGgufInfo(value.model)) &&
    Array.isArray(value.tuning) &&
    value.tuning.every(isKnob) &&
    Array.isArray(value.issues) &&
    value.issues.every(isValidationIssue) &&
    isNullableUiText(value.notice)
  );
}

async function call<T>(
  command: string,
  args: Record<string, unknown> | undefined,
  accepts: (response: unknown) => response is T,
  shape: "llamaProfile" | "supervisorStatus" = "llamaProfile",
): Promise<T> {
  let response: unknown;
  try {
    response = await invoke(command, args);
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!accepts(response)) throw new StrataCommandError("ipcRejected", contractShapeMessage(shape));
  return response;
}

export function llamaProfilesList(): Promise<Listed<LlamaProfileEnvelopeDto>[]> {
  return call(
    "llama_profiles_list",
    undefined,
    (response): response is Listed<LlamaProfileEnvelopeDto>[] =>
      Array.isArray(response) && response.every(isLlamaProfileEnvelope),
  );
}

/** Crea un perfil nuevo; nunca sobrescribe otro. */
export function llamaProfilesCreate(profile: LlamaProfileDto): Promise<LlamaProfileEnvelopeDto> {
  return call("llama_profiles_create", { profile }, isLlamaProfileEnvelope);
}

export function llamaProfilesUpdate(profile: LlamaProfileDto): Promise<LlamaProfileEnvelopeDto> {
  return call("llama_profiles_update", { profile }, isLlamaProfileEnvelope);
}

/** Borra el perfil. Ni el motor ni el modelo se tocan. */
export function llamaProfilesDelete(id: string): Promise<LlamaProfileEnvelopeDto | null> {
  return call(
    "llama_profiles_delete",
    { id },
    (response): response is LlamaProfileEnvelopeDto | null =>
      response === null || isLlamaProfileEnvelope(response),
  );
}

/** Mira en disco, sin ejecutar nada, los dos archivos y si `tuning` vale para
 *  ese modelo. Una ruta vacía no da avisos. */
export function llamaProfileCheck(
  exePath: string,
  modelPath: string,
  tuning: Tuning = {},
): Promise<LlamaProfileCheckDto> {
  return call("llama_profile_check", { exePath, modelPath, tuning }, isLlamaProfileCheck);
}

/** Cómo se arranca, si no es sin más. */
export interface StartOptions {
  /** Lo pide ForJalAI, no el usuario: un motor que no es para la tarjeta de este equipo no
   *  arranca (`wrongCard`). */
  readonly automatic?: boolean;
  /** Hay una imagen esperando: que vea, aunque escriba más despacio (T13). */
  readonly images?: boolean;
}

/** Arranca el perfil. La respuesta es el arranque aceptado, nunca «listo». */
export function llamaServiceStart(
  profileId: string,
  { automatic = false, images = false }: StartOptions = {},
): Promise<SupervisorStatusDto> {
  return call(
    "llama_service_start",
    { profileId, ...(automatic ? { automatic } : {}), ...(images ? { images } : {}) },
    isSupervisorStatus,
    "supervisorStatus",
  );
}
