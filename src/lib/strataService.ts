/**
 * Strata (T1.7B-2): arranque gestionado del servicio (`strata serve` en
 * primer plano bajo el supervisor existente), estado con evidencia de ciclo
 * de vida jsonl + frase llana del fallo, y comandos mínimos de perfiles
 * (crear nunca sobrescribe, listar, borrar).
 *
 * Wrappers de los comandos IPC `strata_service_start`,
 * `strata_service_status`, `strata_profiles_create`,
 * `strata_profiles_list` y `strata_profiles_delete` (espejo de
 * `src-tauri/src/engines/strata_serve.rs` y
 * `src-tauri/src/engines/strata_service.rs`).
 *
 * Reglas del módulo (espejo de Rust):
 * - El arranque viaja **solo** con el `profileId`: intérprete incluido, run
 *   config, puerto, entorno y sonda los resuelve el backend desde el
 *   almacén de Strata, revalidados contra el sistema real. Ninguna llamada
 *   envía rutas, argumentos ni puertos.
 * - La respuesta de `strataServiceStart` es el estado tras aceptar el
 *   arranque (normalmente `starting`): **nunca** afirma disponibilidad.
 *   Hay que seguir consultando `strataServiceStatus` para saber cuándo hay
 *   `ready`. «Detener» es `supervisorStop` existente (idempotente).
 * - La evidencia de ciclo de vida son eventos jsonl REALES del servicio
 *   (parseados en Rust con contrato tolerante): todo campo ausente o de
 *   otro tipo es `null` (desconocido declarado), nunca un valor inventado.
 *   Lo que no es evento (basura, truncados) se declara por conteo.
 * - El fallo solo existe cuando la ejecución es de Strata y terminó en
 *   error: frase LLANA (modo sencillo) + fase y código. El detalle
 *   completo viaja por `managedRunDiagnostics` existente.
 * - `strata_profiles_create` NUNCA sobrescribe: si el identificador ya
 *   existe el backend rechaza con `idAlreadyExists`. Con `id` vacío la app
 *   asigna un slug único derivado del nombre.
 */

import { LAUNCH_ENGINES, type LastLaunchEngine } from "./lastLaunch";
import { isKnob, type KnobDto, type Tuning } from "./tuning";
import { invoke } from "@tauri-apps/api/core";
import {
  isSupervisorStatus,
  SUPERVISOR_STATE_LABEL,
  type SupervisorStateDto,
  type SupervisorStatusDto,
} from "./supervisor";
import { asStrataCommandError, StrataCommandError } from "./strataModels";
import { contractShapeMessage } from "./contractError";
import { acceptedSlowStart } from "./slowStart";
import { isValidationIssue, type Listed, type ValidationIssueDto } from "./profiles";
import { isNullableUiText, isUiText, type UiTextDto } from "./uiText";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Evento de ciclo de vida del `serve` de Strata en modo jsonl (espejo de
 *  `StrataLifecycleEvent`; etiqueta serde `event`). Todos los campos son
 *  opcionales por contrato del parser tolerante de Rust: `null` = campo
 *  ausente o de otro tipo (desconocido declarado), nunca un valor
 *  inventado. */
export type StrataLifecycleEventDto =
  | {
      event: "starting";
      profile: string | null;
      modelId: string | null;
      pid: number | null;
    }
  | {
      event: "ready";
      instanceId: string | null;
      pid: number | null;
      apiUrl: string | null;
      boundHost: string | null;
      boundPort: number | null;
      modelId: string | null;
      modelState: string | null;
      apiState: string | null;
    }
  | { event: "stopping"; instanceId: string | null; reason: string | null }
  | {
      event: "draining";
      instanceId: string | null;
      pendingRequests: number | null;
      deadlineS: number | null;
    }
  | {
      event: "stopped";
      instanceId: string | null;
      reason: string | null;
      drained: boolean | null;
      cancelledRequests: number | null;
      exitCode: number | null;
    }
  | {
      event: "failed";
      phase: string | null;
      exitCode: number | null;
      message: string | null;
    };

/** Evidencia de ciclo de vida de una generación (espejo de
 *  `StrataLifecycleDto`): eventos reconocidos en orden de llegada y los
 *  contadores de lo que NO es evento (basura y truncados, declarados por
 *  conteo: nunca se ocultan). */
export interface StrataLifecycleDto {
  events: StrataLifecycleEventDto[];
  garbageLines: number;
  truncatedLines: number;
}

/** Fallo de una ejecución de Strata (espejo de `StrataFailureDto`): fase y
 *  código del evento `failed` (si lo hubo) y frase LLANA para el modo
 *  sencillo. El detalle completo viaja por `managedRunDiagnostics`. */
export interface StrataFailureDto {
  /** Fase declarada por el evento `failed` (`startup`/`running`); `null`
   *  si no hubo evento (p. ej. fallo de creación del proceso). */
  phase: string | null;
  /** Código de salida: el del evento `failed` si lo hubo, si no el de la
   *  última terminación del proceso. */
  exitCode: number | null;
  /** Frase llana del fallo (jamás un diagnóstico inventado). */
  phrase: UiTextDto;
}

/** Motor de la ejecución gestionada (código cerrado; `null` = sin
 *  ejecución o perfil no reconocible: no se adivina). */
export type StrataServiceEngineDto = LastLaunchEngine | null;

/** Subestado del arranque (T1.8; código cerrado). `"loadingModel"` = la
 *  última `/health` verificada de la ejecución en `starting` declaró
 *  `loaded: false` (el modelo sigue cargando). `null` = nada que afirmar. */
export type StrataStartingDetailDto = "loadingModel" | null;

/** Instantánea del estado del servicio gestionado (espejo de
 *  `StrataServiceStatusDto`). Garantías que definen cada campo:
 *  - `engine` describe la ejecución EN CURSO (o la última en error mientras
 *    su etiqueta sobrevive): `null` no se adivina;
 *  - `lifecycle` son los eventos jsonl REALES conservados para la
 *    generación consultada (o `null` si no hay nada que describir);
 *  - `failure` solo existe cuando la ejecución es de Strata y terminó en
 *    `error`;
 *  - `startingDetail` (T1.8) solo es `"loadingModel"` con estado
 *    `starting`, ejecución de Strata y evidencia de `/health` de ESE PID.
 *
 *  Complementa —nunca sustituye— a `SupervisorStatusDto` (contrato cerrado
 *  del proceso gestionado). */
export interface StrataServiceStatusDto {
  state: SupervisorStateDto;
  generation: number;
  engine: StrataServiceEngineDto;
  profileId: string | null;
  pid: number | null;
  exitCode: number | null;
  uptimeMs: number | null;
  lastError: UiTextDto | null;
  lifecycle: StrataLifecycleDto | null;
  failure: StrataFailureDto | null;
  startingDetail: StrataStartingDetailDto;
}

/** Perfil de Strata (espejo de `StrataProfile`; `deny_unknown_fields` en
 *  Rust: exactamente estos campos). */
export interface StrataProfileDto {
  id: string;
  name: string;
  /** Raíz de la instalación de Strata (absoluta; la fija la descarga). */
  installRoot: string;
  /** Run config escrita por la descarga del modelo (absoluta). */
  runConfig: string;
  family: string;
  model: string;
  contextTokens: number;
  port: number;
  /** Ajustes finos (`tuning.ts`). Sin ninguno, Rust omite la clave. */
  tuning?: Tuning;
}

/** Sobre de almacenamiento de un perfil (espejo de
 *  `StoredStrataProfile`): datos de gestión alrededor del perfil. */
export interface StrataProfileEnvelopeDto {
  schemaVersion: number;
  createdAtMs: number;
  updatedAtMs: number;
  profile: StrataProfileDto;
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const LIFECYCLE_EVENTS: readonly string[] = [
  "starting",
  "ready",
  "stopping",
  "draining",
  "stopped",
  "failed",
];

const SERVICE_ENGINES: readonly string[] = LAUNCH_ENGINES;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNullableString(value: unknown): boolean {
  return value === null || typeof value === "string";
}

function isNullableNumber(value: unknown): boolean {
  return value === null || (typeof value === "number" && Number.isFinite(value));
}

function isNullableBoolean(value: unknown): boolean {
  return value === null || typeof value === "boolean";
}

function isNonNegativeInteger(value: unknown): boolean {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

/** Reconoce un evento jsonl del ciclo de vida de `serve` (etiqueta `event`
 *  del código cerrado + campos nullable del contrato tolerante). */
export function isStrataLifecycleEvent(
  value: unknown,
): value is StrataLifecycleEventDto {
  if (!isRecord(value)) return false;
  if (typeof value.event !== "string" || !LIFECYCLE_EVENTS.includes(value.event)) {
    return false;
  }
  switch (value.event) {
    case "starting":
      return (
        isNullableString(value.profile) &&
        isNullableString(value.modelId) &&
        isNullableNumber(value.pid)
      );
    case "ready":
      return (
        isNullableString(value.instanceId) &&
        isNullableNumber(value.pid) &&
        isNullableString(value.apiUrl) &&
        isNullableString(value.boundHost) &&
        isNullableNumber(value.boundPort) &&
        isNullableString(value.modelId) &&
        isNullableString(value.modelState) &&
        isNullableString(value.apiState)
      );
    case "stopping":
      return isNullableString(value.instanceId) && isNullableString(value.reason);
    case "draining":
      return (
        isNullableString(value.instanceId) &&
        isNullableNumber(value.pendingRequests) &&
        isNullableNumber(value.deadlineS)
      );
    case "stopped":
      return (
        isNullableString(value.instanceId) &&
        isNullableString(value.reason) &&
        isNullableBoolean(value.drained) &&
        isNullableNumber(value.cancelledRequests) &&
        isNullableNumber(value.exitCode)
      );
    case "failed":
      return (
        isNullableString(value.phase) &&
        isNullableNumber(value.exitCode) &&
        isNullableString(value.message)
      );
    default:
      return false;
  }
}

/** Reconoce la evidencia de ciclo de vida (eventos + contadores
 *  declarados). */
export function isStrataLifecycle(value: unknown): value is StrataLifecycleDto {
  if (!isRecord(value)) return false;
  return (
    Array.isArray(value.events) &&
    value.events.every(isStrataLifecycleEvent) &&
    isNonNegativeInteger(value.garbageLines) &&
    isNonNegativeInteger(value.truncatedLines)
  );
}

/** Reconoce el fallo de una ejecución de Strata. */
export function isStrataFailure(value: unknown): value is StrataFailureDto {
  if (!isRecord(value)) return false;
  return (
    isNullableString(value.phase) &&
    isNullableNumber(value.exitCode) &&
    isUiText(value.phrase)
  );
}

/** Reconoce la instantánea del estado del servicio gestionado. */
export function isStrataServiceStatus(
  value: unknown,
): value is StrataServiceStatusDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.state === "string" &&
    (SUPERVISOR_STATE_LABEL as Record<string, unknown>)[value.state] !==
      undefined &&
    isNonNegativeInteger(value.generation) &&
    (value.engine === null ||
      (typeof value.engine === "string" && SERVICE_ENGINES.includes(value.engine))) &&
    isNullableString(value.profileId) &&
    isNullableNumber(value.pid) &&
    isNullableNumber(value.exitCode) &&
    isNullableNumber(value.uptimeMs) &&
    isNullableUiText(value.lastError) &&
    (value.lifecycle === null || isStrataLifecycle(value.lifecycle)) &&
    (value.failure === null || isStrataFailure(value.failure)) &&
    // T1.8: clave OBLIGATORIA (ausente = forma inesperada) y código cerrado.
    (value.startingDetail === null || value.startingDetail === "loadingModel")
  );
}

/** Reconoce un perfil de Strata (contrato `deny_unknown_fields`: se
 *  exige la forma exacta declarada en Rust). */
export function isStrataProfile(value: unknown): value is StrataProfileDto {
  if (!isRecord(value)) return false;
  return (
    typeof value.id === "string" &&
    value.id !== "" &&
    typeof value.name === "string" &&
    typeof value.installRoot === "string" &&
    value.installRoot !== "" &&
    typeof value.runConfig === "string" &&
    value.runConfig !== "" &&
    typeof value.family === "string" &&
    value.family !== "" &&
    typeof value.model === "string" &&
    value.model !== "" &&
    isNonNegativeInteger(value.contextTokens) &&
    isNonNegativeInteger(value.port) &&
    (value.tuning === undefined || isRecord(value.tuning))
  );
}

/** Reconoce el sobre de almacenamiento de un perfil. */
export function isStrataProfileEnvelope(
  value: unknown,
): value is StrataProfileEnvelopeDto {
  if (!isRecord(value)) return false;
  return (
    isNonNegativeInteger(value.schemaVersion) &&
    isNonNegativeInteger(value.createdAtMs) &&
    isNonNegativeInteger(value.updatedAtMs) &&
    isStrataProfile(value.profile)
  );
}

/* ─────────────── Comandos IPC ─────────────── */

/**
 * Inicia el servicio gestionado de Strata descrito por un perfil guardado.
 * Viaja **solo** el identificador, y el aviso de lentitud aceptado si lo hay:
 * el resto lo resuelve el backend desde el almacén de Strata, revalidado
 * contra el sistema real (motor ausente, run config ausente o puerto ocupado
 * se rechazan ANTES de crear nada).
 *
 * La respuesta es la instantánea del estado tras aceptar el arranque
 * (normalmente `starting`): **nunca** afirma disponibilidad. Hay que
 * seguir consultando `strataServiceStatus`. Una ejecución gestionada a la
 * vez: con otra en curso el backend rechaza con `alreadyActive`. Si va a ir
 * muy despacio, con `slowStart`, hasta que se acepta ([`acceptSlowStart`]).
 */
export async function strataServiceStart(
  profileId: string,
): Promise<SupervisorStatusDto> {
  let response: unknown;
  try {
    const accepted = acceptedSlowStart(profileId);
    response = await invoke("strata_service_start", {
      profileId,
      ...(accepted === null ? {} : { accepted }),
    });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isSupervisorStatus(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("supervisorStatus"),
    );
  }
  return response;
}

/**
 * Estado del servicio gestionado (solo lectura): motor de la ejecución en
 * curso, evidencia de ciclo de vida jsonl conservada y, si terminó en
 * error, la frase llana del fallo. Nunca lanza, nunca termina, nunca
 * modifica nada. El detalle completo del diagnóstico viaja por
 * `managedRunDiagnostics` existente.
 */
export async function strataServiceStatus(): Promise<StrataServiceStatusDto> {
  let response: unknown;
  try {
    response = await invoke("strata_service_status");
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataServiceStatus(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataService"),
    );
  }
  return response;
}

/**
 * Crea un perfil de Strata NUEVO. Si `profile.id` viene vacío, Rust asigna
 * un identificador único derivado del nombre (la interfaz no inventa
 * claves). NUNCA sobrescribe un perfil existente (`idAlreadyExists`).
 */
export async function strataProfilesCreate(
  profile: StrataProfileDto,
): Promise<StrataProfileEnvelopeDto> {
  let response: unknown;
  try {
    response = await invoke("strata_profiles_create", { profile });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataProfileEnvelope(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataProfile"),
    );
  }
  return response;
}

/** Guarda los cambios de un perfil de Strata existente (T6). */
export async function strataProfilesUpdate(
  profile: StrataProfileDto,
): Promise<StrataProfileEnvelopeDto> {
  let response: unknown;
  try {
    response = await invoke("strata_profiles_update", { profile });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataProfileEnvelope(response)) {
    throw new StrataCommandError("ipcRejected", contractShapeMessage("strataProfile"));
  }
  return response;
}

/** Lo que dice un archivo de configuración de modelo (espejo de
 *  `StrataConfigInfoDto`). `label` `null` = el modelo no está en el
 *  catálogo. */
export interface StrataConfigInfoDto {
  family: string;
  model: string;
  label: string | null;
  contextTokens: number;
  port: number | null;
}

/** Comprobación de los archivos de un perfil (espejo de
 *  `StrataProfileCheck`): `issues` por campo (`installRoot`, `runConfig`). */
export interface StrataProfileCheckDto {
  config: StrataConfigInfoDto | null;
  /** Lo que se puede ajustar en ese modelo (vacío = nada). */
  tuning: KnobDto[];
  issues: ValidationIssueDto[];
}

export function isStrataProfileCheck(value: unknown): value is StrataProfileCheckDto {
  if (!isRecord(value) || !Array.isArray(value.issues) || !Array.isArray(value.tuning)) return false;
  const { config } = value;
  return (
    value.issues.every(isValidationIssue) &&
    value.tuning.every(isKnob) &&
    (config === null ||
      (isRecord(config) &&
        typeof config.family === "string" &&
        config.family !== "" &&
        typeof config.model === "string" &&
        config.model !== "" &&
        isNullableString(config.label) &&
        isNonNegativeInteger(config.contextTokens) &&
        (config.port === null || isNonNegativeInteger(config.port))))
  );
}

/** Comprueba en disco, sin ejecutar nada, la instalación y el archivo de
 *  configuración de un perfil de Strata (T6), y si `tuning` vale para ese
 *  modelo. Lo vacío no da avisos. */
export async function strataProfileCheck(
  installRoot: string,
  runConfig: string,
  tuning: Tuning = {},
): Promise<StrataProfileCheckDto> {
  let response: unknown;
  try {
    response = await invoke("strata_profile_check", { installRoot, runConfig, tuning });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isStrataProfileCheck(response)) {
    throw new StrataCommandError("ipcRejected", contractShapeMessage("strataProfile"));
  }
  return response;
}

/**
 * Lista los perfiles de Strata guardados, ordenados por identificador
 * (solo lectura del almacén propio de Strata; los perfiles de Basalt
 * quedan intactos). Un archivo dañado se propaga como error en lugar de
 * ocultarse.
 */
export async function strataProfilesList(): Promise<Listed<StrataProfileEnvelopeDto>[]> {
  let response: unknown;
  try {
    response = await invoke("strata_profiles_list");
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!Array.isArray(response) || !response.every(isStrataProfileEnvelope)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataProfiles"),
    );
  }
  return response as Listed<StrataProfileEnvelopeDto>[];
}

/**
 * Elimina un perfil de Strata (también uno dañado, para recuperación:
 * opera sobre la ruta, no sobre el contenido). Devuelve el registro
 * borrado si era legible. Solo toca el almacén propio de Strata.
 */
export async function strataProfilesDelete(
  id: string,
): Promise<StrataProfileEnvelopeDto | null> {
  let response: unknown;
  try {
    response = await invoke("strata_profiles_delete", { id });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (response !== null && !isStrataProfileEnvelope(response)) {
    throw new StrataCommandError(
      "ipcRejected",
      contractShapeMessage("strataProfileDeleted"),
    );
  }
  return response;
}
