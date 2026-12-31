/**
 * Supervisor de procesos gestionados (Fase 2.1E.2A: lectura; 2.1E.2B: control).
 * DTOs que viajan desde el backend Rust y wrappers de los comandos IPC
 * `supervisor_status` (lectura) y `supervisor_start` / `supervisor_stop` /
 * `supervisor_restart` (control real del motor gestionado).
 *
 * Los DTOs espejan la serialización `camelCase` de
 * `src-tauri/src/processes/ipc.rs`. Este módulo describe **únicamente** los
 * procesos iniciados y contenidos por ForJalAI (Job Object propio):
 * un motor externo arrancado por el usuario (p. ej. Basalt) nunca aparece
 * aquí, no puede aparecer (no hay API de adopción) y nunca se le puede pedir
 * la parada: se consulta aparte, de solo lectura, vía `lib/engine.ts`.
 *
 * El control viaja **solo** con el `profileId`: el ejecutable, los argumentos,
 * el puerto y la sonda los resuelve el backend desde el almacén de perfiles.
 * Ninguna llamada de este módulo envía rutas, líneas de mando ni puertos.
 */

import { invoke } from "@tauri-apps/api/core";
import type { BadgeVariant } from "../components";
import { isTauriRuntime } from "./engine";
import { ES, type I18n } from "../i18n";
import type { ThinkingDto } from "./inference";
import type { LastLaunchEngine } from "./lastLaunch";
import { BackendError, ContractShapeError, errorText } from "./contractError";
import { isNullableUiText, isUiText, uiText, type UiTextDto } from "./uiText";
import { isValidationIssue, type ValidationIssueDto } from "./profiles";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Estado del ciclo de vida; código cerrado (`SupervisorState::code`). */
export type SupervisorStateDto =
  | "stopped"
  | "starting"
  | "ready"
  | "stopping"
  | "error";

/** Instantánea del supervisor devuelta por `supervisor_status`. */
export interface SupervisorStatusDto {
  state: SupervisorStateDto;
  /** Generación en curso o de la última terminada; 0 si nunca hubo ninguna. */
  generation: number;
  /** PID del proceso gestionado, solo si existe en este momento. */
  pid: number | null;
  /** Código de salida de la última terminación conocida. */
  exitCode: number | null;
  /** Tiempo de funcionamiento en ms (en curso, o último registrado). */
  uptimeMs: number | null;
  /** Último error legible conocido; `null` si no hay ninguno. */
  lastError: UiTextDto | null;
  /**
   * Identificador del perfil que lanzó la ejecución en curso (o de la última
   * reserva en `error`). `null` si la reserva no vino de un perfil o si la
   * ejecución ya se cerró: nunca describe una ejecución terminada por parada.
   */
  profileId: string | null;
  startRequests: number;
  stopRequests: number;
  restartRequests: number;
  readyCount: number;
  unexpectedTerminations: number;
  /**
   * `true` mientras hay una ejecución en curso (`starting`/`ready`/
   * `stopping`). Deliberadamente distinto de `pid !== null`: durante
   * `stopping` el proceso ya se retiró del estado pero la ejecución no ha
   * terminado. «Hay proceso gestionado» = `active`; el PID solo se muestra.
   */
  active: boolean;
}

/* ─────────────── Estado de presentación ─────────────── */

/** Etiquetas en español de cada estado del supervisor (las de otro
 *  idioma: `t.engines.supervisorState`). */
export const SUPERVISOR_STATE_LABEL: Readonly<Record<SupervisorStateDto, string>> =
  ES.t.engines.supervisorState;

export const SUPERVISOR_STATE_VARIANT: Record<SupervisorStateDto, BadgeVariant> = {
  stopped: "neutral",
  starting: "warning",
  ready: "success",
  stopping: "warning",
  error: "danger",
};

/** Reconoce el DTO devuelto por `supervisor_status` (defensa ante formas
 * inesperadas: el frontend no debe pintar nunca un estado inventado). */
export function isSupervisorStatus(value: unknown): value is SupervisorStatusDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<SupervisorStatusDto>;
  return (
    typeof candidate.state === "string" &&
    (SUPERVISOR_STATE_LABEL as Record<string, unknown>)[candidate.state] !== undefined &&
    typeof candidate.generation === "number" &&
    typeof candidate.active === "boolean" &&
    (candidate.profileId === null || typeof candidate.profileId === "string") &&
    // T3b 4b-3: el último error es un texto con código (o `null`).
    isNullableUiText(candidate.lastError)
  );
}

/** Tiempo de servicio legible a partir de ms; `null` si no hay dato. */
export function formatUptime(ms: number | null): string | null {
  if (ms === null) return null;
  if (ms < 1_000) return `${ms} ms`;
  const totalSeconds = Math.floor(ms / 1_000);
  if (totalSeconds < 60) return `${totalSeconds} s`;
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (minutes < 60) return seconds === 0 ? `${minutes} min` : `${minutes} min ${seconds} s`;
  const hours = Math.floor(minutes / 60);
  const restMinutes = minutes % 60;
  return restMinutes === 0 ? `${hours} h` : `${hours} h ${restMinutes} min`;
}

/* ─────────────── Acciones de control (Fase 2.1E.2B) ─────────────── */

/** Petición de control en curso. Determina qué botón muestra su indicador. */
export type SupervisorAction = "start" | "stop" | "restart";

export const SUPERVISOR_ACTION_LABEL: Readonly<Record<SupervisorAction, string>> =
  ES.t.engines.supervisorAction;

/**
 * Estados de transición: hay una orden en marcha cuyo resultado todavía no se
 * ha materializado. El frontend los vigila con sondeo acotado; **nunca** saca
 * la conclusión de «listo» por su cuenta.
 */
export function isTransitionState(state: SupervisorStateDto): boolean {
  return state === "starting" || state === "stopping";
}

/**
 * Error de control devuelto por el backend (rechazo IPC). Espejo de
 * `SupervisorCommandError`: `code` estable + mensaje (texto con código) + `issues`
 * solo cuando el fallo proviene del perfil.
 */
export interface SupervisorCommandErrorDto {
  /**
   * Códigos: `alreadyActive` | `spawnFailed` | `stoppedDuringStart` (supervisor);
   * `profileNotFound` | `invalidId` | `corrupted` | `incompatibleSchema` |
   * `tooLarge` | `storageUnavailable` | `invalidProfile` | `pathsInvalid` |
   * `portOccupied` | `insufficientMemory` | `slowStart` (preflight);
   * `internalError` (puente).
   */
  code: string;
  message: UiTextDto;
  /** Hallazgos del perfil (T3b 4b-3: su mensaje es un texto con código). */
  issues: ValidationIssueDto[];
}

/** Reconoce el error estructurado de los comandos de control: el objeto que
 *  llega de Rust o el `BackendError` en que lo convierten las llamadas de
 *  Strata (su `message` es ya una frase; el texto con código va en `text`).
 *  Una alerta de la propia app conserva su código y sale en `i18n`. */
export function asSupervisorError(
  rejection: unknown,
  i18n: I18n = ES,
): SupervisorCommandErrorDto | null {
  if (typeof rejection !== "object" || rejection === null) return null;
  const candidate = rejection as Record<string, unknown>;
  let message: unknown = candidate.message;
  if (rejection instanceof BackendError) {
    message = isUiText(rejection.text)
      ? rejection.text
      : { code: "common.data.literal", params: { text: errorText(rejection, i18n) } };
  }
  if (typeof candidate.code !== "string" || !isUiText(message)) {
    return null;
  }
  return {
    code: candidate.code,
    message,
    issues: Array.isArray(candidate.issues) ? candidate.issues.filter(isValidationIssue) : [],
  };
}

/* ─────────────── Llamadas IPC ─────────────── */

/** La consulta al supervisor solo existe dentro de la app de escritorio. */
export function supervisorSupported(): boolean {
  return isTauriRuntime();
}

/**
 * Estado real del supervisor (solo lectura). Nunca lanza, termina ni
 * modifica nada. El rechazo IPC se propaga tal cual: la interfaz lo muestra
 * como error real, nunca lo sustituye por un estado simulado.
 */
export function supervisorStatus(): Promise<SupervisorStatusDto> {
  return invoke<SupervisorStatusDto>("supervisor_status");
}

/**
 * Inicia el motor descrito por un perfil guardado (Fase 2.1E.2B). Viaja
 * **solo** el identificador: exe, argumentos, puerto y sonda los resuelve el
 * backend desde su almacén, revalidados contra el sistema real.
 *
 * La respuesta es el estado tras aceptar el arranque (normalmente `starting`):
 * **nunca** afirma disponibilidad. Hay que seguir consultando
 * `supervisor_status` para saber cuándo hay `ready`.
 */
export function supervisorStart(profileId: string): Promise<SupervisorStatusDto> {
  return invoke<SupervisorStatusDto>("supervisor_start", { profileId });
}

/**
 * Detiene la ejecución gestionada en curso. No acepta PIDs ni puertos: no
 * existe vía para pedir la parada de un motor externo. Idempotente: si no hay
 * nada vivo devuelve el estado de reposo sin error.
 */
export function supervisorStop(): Promise<SupervisorStatusDto> {
  return invoke<SupervisorStatusDto>("supervisor_stop");
}

/**
 * Reinicia la ejecución gestionada con el perfil indicado. El backend
 * prefierta el perfil **antes** de parar la ejecución anterior, así un perfil
 * roto no deja al usuario sin motor a mitad de camino. Sin ejecución en curso
 * equivale a un arranque en frío.
 */
export function supervisorRestart(profileId: string): Promise<SupervisorStatusDto> {
  return invoke<SupervisorStatusDto>("supervisor_restart", { profileId });
}

/* ─────────────── Motor gestionado: servicio verificado (2.1E.3A) ─────────────── */

/**
 * Modelo del motor gestionado (espejo de `engines::types::EngineModel`):
 * campos tal como los reporta la API del motor; todo lo desconocido es `null`
 * y la interfaz lo muestra como «no disponible».
 */
export interface ManagedEngineModelDto {
  id: string;
  created: number | null;
  /** Autorreporte del servidor; no verifica la identidad. */
  ownedBy: string | null;
  /** Estado declarado por el motor (p. ej. `loaded`). */
  status: string | null;
  asleep: boolean | null;
  /** Contexto en tokens declarado por el motor (`meta.n_ctx`). */
  contextTokens: number | null;
  /** Modalidades de entrada declaradas (`architecture.input_modalities`);
   *  `null` = el motor no las reporta (desconocidas, no incompatibles). */
  inputModalities: string[] | null;
  /** Modalidades de salida declaradas (`architecture.output_modalities`). */
  outputModalities: string[] | null;
  /** Qué se le puede pedir al pensar, aparte de lo normal. Ausente = nada, o no
   *  se sabe. */
  thinking?: ThinkingDto[];
  /** ¿Sabe usar herramientas, según el motor (T8, fase 2b)? Ausente = no lo dice. */
  tools?: boolean;
}

/**
 * Modelo que puede generar **ahora**: cargado (`status === "loaded"`) y
 * despierto (`asleep !== true`). Un `asleep` ausente se trata como
 * despierto: solo `true` declarado prueba que está dormido. Espejo de
 * `chat_ipc::model_ready_now` en Rust. Vive en la capa de DTOs porque lo
 * consumen tanto la derivación del Workspace como la vigilancia de carga
 * del contexto gestionado.
 */
export function isModelReadyNow(model: ManagedEngineModelDto): boolean {
  return model.status === "loaded" && model.asleep !== true;
}

/**
 * El motor **declara** que el modelo sigue cargando (`status === "loading"`):
 * el único estado transitorio que el propio motor afirma (evidencia real de
 * Basalt: la transición `loading → loaded`). Ningún otro valor se interpreta:
 * `null` es «no reportado» y un valor distinto se muestra tal cual, nunca
 * como carga en curso. Sin ampliar el contrato del motor.
 */
export function isModelLoading(model: ManagedEngineModelDto): boolean {
  return model.status === "loading";
}

/**
 * El motor declara chat de texto si sus modalidades lo permiten. `null` = el
 * motor no reporta `architecture`: se desconocen, **nunca** se declaran
 * incompatibles (muchas versiones de Basalt no las exponen). Espejo exacto de
 * `chat_ipc::chat_compatible` en Rust.
 */
export function isChatCompatible(model: ManagedEngineModelDto): boolean {
  const declaresText = (modalities: string[] | null): boolean =>
    modalities === null || modalities.includes("text");
  return declaresText(model.inputModalities) && declaresText(model.outputModalities);
}

/**
 * Modelo **elegible para el chat de texto ahora mismo**: el motor lo declara
 * compatible con texto y además está cargado y despierto. Espejo de la
 * selección que aplica `chat_ipc` en Rust y única definición de «elegible» que
 * comparten el AI Workspace (`listChatModels`) y la vigilancia de carga del
 * contexto gestionado: ambas pantallas hablan del mismo criterio.
 */
export function isChatModelReadyNow(model: ManagedEngineModelDto): boolean {
  return isChatCompatible(model) && isModelReadyNow(model);
}

/**
 * El motor declara que un modelo **posible para el chat** sigue cargando: es
 * la única carga que conviene vigilar. Un modelo declarado incompatible con el
 * texto (p. ej. solo visión o embeddings) que aparezca o desaparezca de la
 * lista no dice nada del modelo conversacional, así que no debe abrir ni cerrar
 * la vigilancia de este.
 */
export function isChatModelLoading(model: ManagedEngineModelDto): boolean {
  return isChatCompatible(model) && isModelLoading(model);
}

/** Identidad del servicio verificado (espejo de `ServerIdentity`). */
export type ManagedEngineIdentityDto = "notChecked" | "verified" | "mismatch";

/**
 * Motor de la ejecución gestionada (código cerrado del backend; `null` = sin
 * ejecución o motor no reconocible: no se adivina). Espejo de
 * `ManagedEngineStatusDto.engine` (T1.7B corrección).
 */
export type ManagedEngineKindDto = LastLaunchEngine;

/** Nombre legible de cada motor gestionado (para etiquetar, nunca para
 * afirmar identidad: la identidad la verifica el backend con `/health`). */
export const MANAGED_ENGINE_LABEL: Record<ManagedEngineKindDto, string> = {
  basalt: "Basalt",
  strata: "Strata",
  "llama-cpp": "llama.cpp",
};

/**
 * Estado verificado del servicio del motor gestionado (espejo de
 * `ManagedEngineStatusDto`). Garantías del backend que la interfaz asume:
 * - `serviceVerified === true` solo si el puerto era y siguió siendo posesión
 *   demostrable del proceso de la generación consultada, y `/health` declaró
 *   la identidad del motor que lanzó la ejecución (`service == "basalt"` o
 *   `service == "strata"`; desde T1.7B-2 el motor se resuelve con los dos
 *   almacenes de perfiles, decisión 73);
 * - si la verificación falló, `models` viene **vacío** y el motivo viaja en
 *   `errorCode` + `error` (los datos de red se descartaron en Rust);
 * - los datos describen solo la ejecución **en curso**: tras parada o
 *   reinicio no hay resultados viejos (`present === false` o nueva
 *   `generation`/`port`).
 */
export interface ManagedEngineStatusDto {
  /** Hay ejecución gestionada vinculada. `false` no es un error: no hay nada. */
  present: boolean;
  state: SupervisorStateDto;
  generation: number | null;
  profileId: string | null;
  /**
   * Motor que lanzó la ejecución gestionada (T1.7B corrección: la interfaz
   * etiqueta cada motor con su propio nombre —nunca «Basalt verificado»
   * para una ejecución de Strata—). `null` sin ejecución vinculada o con
   * motor no reconocible: NO se adivina.
   */
  engine: ManagedEngineKindDto | null;
  /** Puerto **efectivo del lanzamiento**, resuelto por Rust. Nunca un puerto tecleado. */
  port: number | null;
  url: string | null;
  checkedAtMs: number;
  httpStatus: number | null;
  identity: ManagedEngineIdentityDto;
  serviceVerified: boolean;
  models: ManagedEngineModelDto[];
  /**
   * Códigos de descarte propio (`portNotOwned` | `generationChanged` |
   * `runStopped` | `notBasalt`) o del adaptador HTTP
   * (`unreachable` | `timeout` | `httpStatus` | `invalidJson` | `badStructure`).
   */
  errorCode: string | null;
  error: UiTextDto | null;
}

/**
 * Motivos de descarte que emite la capa de verificación gestionada.
 * `notBasalt`/`notStrata` dependen del motor que lanzó la ejecución
 * (resuelto con los dos almacenes de perfiles; T1.7B-2, decisión 73).
 */
export const MANAGED_DISCARD_CODES: readonly string[] = [
  "portNotOwned",
  "generationChanged",
  "runStopped",
  "notBasalt",
  "notStrata",
];

/**
 * Etiquetas de identidad NEUTRALES (independientes del motor): las usa la
 * guarda de forma y el modo sin motor reconocible. La etiqueta CON nombre de
 * motor la compone [`managedIdentityLabel`] (T1.7B corrección: nunca se
 * etiqueta una ejecución de Strata como «Basalt verificado»).
 */
export const MANAGED_IDENTITY_LABEL: Readonly<Record<ManagedEngineIdentityDto, string>> =
  ES.t.engines.identity;

/**
 * Etiqueta de identidad del servicio verificado SEGÚN EL MOTOR que lanzó la
 * ejecución (T1.7B corrección: «Basalt verificado» / «Strata verificado»,
 * «No es Basalt» / «No es Strata»). Sin motor reconocible se usa la
 * redacción neutra de [`MANAGED_IDENTITY_LABEL`]: no se adivina el nombre.
 */
export function managedIdentityLabel(
  identity: ManagedEngineIdentityDto,
  engine: ManagedEngineKindDto | null,
  i18n: I18n = ES,
): string {
  const t = i18n.t.engines;
  const name = engine === null ? null : MANAGED_ENGINE_LABEL[engine];
  switch (identity) {
    case "verified":
      return name === null ? t.identity.verified : t.identityVerified(name);
    case "mismatch":
      return name === null ? t.identity.mismatch : t.identityNot(name);
    case "notChecked":
      return t.identity.notChecked;
  }
}

/**
 * Presentación de la consulta gestionada: cuatro situaciones cerradas, sin
 * inventar. Derivada **solo** del DTO (nunca de conjeturas de la interfaz).
 */
export type ManagedEngineUiState =
  | "absent" // sin ejecución gestionada: no hay nada que consultar
  | "verifying" // ejecución viva aún sin verificar: transitoria o con motivo
  | "verified" // servicio propio verificado: los modelos son reales
  | "unsupported"; // navegador de desarrollo: no hay backend

/** Deriva el estado de presentación del DTO (o de su ausencia). */
export function deriveManagedEngineUiState(
  dto: ManagedEngineStatusDto | null,
  runtimeAvailable: boolean,
): ManagedEngineUiState {
  if (!runtimeAvailable) return "unsupported";
  if (dto === null) return "absent";
  if (dto.serviceVerified) return "verified";
  return "verifying";
}

/** Reconoce el DTO gestionado (defensa ante formas inesperadas). */
export function isManagedEngineStatus(value: unknown): value is ManagedEngineStatusDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<ManagedEngineStatusDto>;
  return (
    typeof candidate.present === "boolean" &&
    typeof candidate.state === "string" &&
    (SUPERVISOR_STATE_LABEL as Record<string, unknown>)[candidate.state] !== undefined &&
    typeof candidate.serviceVerified === "boolean" &&
    Array.isArray(candidate.models) &&
    (MANAGED_IDENTITY_LABEL as Record<string, unknown>)[candidate.identity ?? ""] !== undefined &&
    // Motor de la ejecución (T1.7B): el backend SIEMPRE serializa el campo
    // (`null` o código cerrado declarado); cualquier otro valor —incluido
    // el ausente— es una forma inesperada (se declara, no se adivina).
    (candidate.engine !== undefined &&
      (candidate.engine === null ||
        (typeof candidate.engine === "string" &&
          (MANAGED_ENGINE_LABEL as Record<string, unknown>)[candidate.engine] !== undefined))) &&
    // T3b 4b-3: el motivo del descarte es un texto con código (o `null`).
    candidate.error !== undefined &&
    isNullableUiText(candidate.error)
  );
}

/**
 * Consulta verificada del motor lanzado por esta app (Fase 2.1E.3A). Solo
 * lectura: no lanza, no termina, no modifica nada, y no pide ningún puerto —
 * el puerto lo aporta el backend desde el vínculo real de lanzamiento, y solo
 * publica datos si quedó demostrada la posesión y la identidad del servicio
 * de la generación consultada. El rechazo IPC se propaga como error real.
 */
export function managedServiceStatus(): Promise<ManagedEngineStatusDto> {
  return invoke<ManagedEngineStatusDto>("managed_service_status");
}

/* ─────────────── Informe de diagnóstico de la ejecución (T1.6) ─────────────── */

/** Código estable del tipo de hallazgo (espejo de `DiagnosticCode` en Rust). */
export type DiagnosticCodeDto =
  | "PORT_IN_USE"
  | "OUT_OF_MEMORY"
  | "CUDA_INIT_FAILED"
  | "NO_CUDA_DEVICE"
  | "CARD_NOT_RESPONDING"
  | "MODEL_NOT_FOUND"
  | "PERMISSION_DENIED"
  | "MODEL_FORMAT_INCOMPATIBLE"
  | "UNRECOGNIZED_ARGUMENT"
  | "MODEL_LOAD_FAILED";

/** Severidad del hallazgo (espejo de `DiagnosticSeverity`). */
export type DiagnosticSeverityDto = "warning" | "error";

/** Un hallazgo del motor de diagnóstico sobre los registros reales del
 * buffer (texto ya saneado y redactado). La evidencia se cita por
 * secuencia: el texto vive solo en el buffer. */
export interface DiagnosticDto {
  code: DiagnosticCodeDto;
  severity: DiagnosticSeverityDto;
  /** Título corto en español. */
  title: UiTextDto;
  /** Hecho confirmado (nunca afirma causas). */
  observation: UiTextDto;
  /** Hipótesis de causa, siempre redactada como posible. */
  possibleCause: UiTextDto;
  /** Recomendación accionable. */
  recommendation: UiTextDto;
  /** Generación de ejecución a la que pertenecen los registros citados. */
  generation: number;
  /** Secuencias de los registros de evidencia (ordenadas). */
  evidence: number[];
  /** Total de registros que coincidieron con la regla. */
  evidenceTotal: number;
  /** `true` si la evidencia está incompleta (cortes o truncamientos). */
  evidenceIncomplete: boolean;
}

/** Informe devuelto por `managed_run_diagnostics` (espejo de
 * `ManagedRunDiagnosticsDto` en Rust). Los indicadores de integridad
 * (`snapshotCapped`, `bufferDiscontinuity` y los contadores) impiden leer
 * «sin hallazgos» como «sin errores». */
export interface ManagedRunDiagnosticsDto {
  /** Generación diagnosticada; 0 si nunca se reservó ninguna. */
  generation: number;
  findings: DiagnosticDto[];
  recordsAnalyzed: number;
  recordsInBuffer: number;
  snapshotCapped: boolean;
  bufferDiscontinuity: boolean;
  droppedRecords: number;
  clearedRecords: number;
  truncatedRecords: number;
}

const DIAGNOSTIC_CODES: readonly string[] = [
  "PORT_IN_USE",
  "OUT_OF_MEMORY",
  "CUDA_INIT_FAILED",
  "NO_CUDA_DEVICE",
  "CARD_NOT_RESPONDING",
  "MODEL_NOT_FOUND",
  "PERMISSION_DENIED",
  "MODEL_FORMAT_INCOMPATIBLE",
  "UNRECOGNIZED_ARGUMENT",
  "MODEL_LOAD_FAILED",
];

/** Reconoce un hallazgo bien formado (defensa ante formas inesperadas). */
export function isDiagnostic(value: unknown): value is DiagnosticDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<DiagnosticDto>;
  return (
    typeof candidate.code === "string" &&
    DIAGNOSTIC_CODES.includes(candidate.code) &&
    (candidate.severity === "warning" || candidate.severity === "error") &&
    isUiText(candidate.title) &&
    isUiText(candidate.observation) &&
    isUiText(candidate.possibleCause) &&
    isUiText(candidate.recommendation) &&
    typeof candidate.generation === "number" &&
    Array.isArray(candidate.evidence) &&
    candidate.evidence.every((sequence) => typeof sequence === "number") &&
    typeof candidate.evidenceTotal === "number" &&
    typeof candidate.evidenceIncomplete === "boolean"
  );
}

/** Reconoce el informe de diagnóstico bien formado. */
export function isManagedRunDiagnostics(value: unknown): value is ManagedRunDiagnosticsDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<ManagedRunDiagnosticsDto>;
  return (
    typeof candidate.generation === "number" &&
    Array.isArray(candidate.findings) &&
    candidate.findings.every(isDiagnostic) &&
    typeof candidate.recordsAnalyzed === "number" &&
    typeof candidate.recordsInBuffer === "number" &&
    typeof candidate.snapshotCapped === "boolean" &&
    typeof candidate.bufferDiscontinuity === "boolean" &&
    typeof candidate.droppedRecords === "number" &&
    typeof candidate.clearedRecords === "number" &&
    typeof candidate.truncatedRecords === "number"
  );
}

/**
 * Informe de diagnóstico de la ejecución gestionada en curso o de la última
 * terminada (T1.6). Solo lectura: lo consume la configuración guiada para
 * explicar un arranque fallido con una frase llana (modo sencillo) y el
 * detalle completo (modo avanzado). El rechazo IPC se propaga como error
 * real; una forma inesperada también se declara como error (jamás se pinta
 * un diagnóstico inventado).
 */
export async function managedRunDiagnostics(): Promise<ManagedRunDiagnosticsDto> {
  const response = await invoke("managed_run_diagnostics");
  if (!isManagedRunDiagnostics(response)) {
    throw new ContractShapeError("diagnostics");
  }
  return response;
}

/* ─── Últimas líneas reales de la ejecución (T1.7B corrección) ─── */

/** Conducto de un registro (espejo de `LogSource`; `stderr` NO implica
 * error: la severidad se deduce del texto, no del canal). */
export type ManagedRunLogSourceDto = "stdout" | "stderr" | "supervisor";

/** Severidad de un registro (espejo de `LogSeverity`). */
export type ManagedRunLogSeverityDto = "info" | "warning" | "error" | "unknown";

/** Un registro REAL del buffer (espejo de `LogRecord`): texto ya saneado
 * (ANSI/controles retirados) y redactado (sin secretos). `truncated` marca
 * una línea cortada por un límite: se declara, nunca se oculta. */
export interface ManagedRunLogRecordDto {
  /** Secuencia monotónica global del buffer (nunca se reutiliza). */
  sequence: number;
  /** Momento de registro (epoch ms, UTC). */
  timestampMs: number;
  /** Generación de ejecución a la que pertenece el registro. */
  generation: number;
  source: ManagedRunLogSourceDto;
  severity: ManagedRunLogSeverityDto;
  /** Mensaje saneado y redactado (la versión original no se conserva). */
  message: string;
  /** `true` si el contenido se cortó por un límite (línea o registro). */
  truncated: boolean;
}

/** Copia acotada de las líneas REALES de la ejecución gestionada (espejo de
 * `ManagedRunLogsDto`). Los indicadores de integridad (`snapshotCapped`,
 * `bufferDiscontinuity` y los contadores globales) impiden leer «sin
 * líneas» como «sin nada que declarar»: mismo contrato que
 * `ManagedRunDiagnosticsDto`. */
export interface ManagedRunLogsDto {
  /** Generación consultada (la ejecución en curso o la última terminada;
   * `0` si nunca se reservó ninguna: no hay registros que enseñar). */
  generation: number;
  /** Registros reales en orden de inserción (los más recientes dentro del
   * límite); texto ya saneado y redactado. */
  records: ManagedRunLogRecordDto[];
  /** Total de registros de la generación presentes al copiar. */
  recordsInBuffer: number;
  /** `true` si el límite dejó líneas anteriores fuera. */
  snapshotCapped: boolean;
  /** `true` si el buffer ha perdido registros alguna vez. */
  bufferDiscontinuity: boolean;
  droppedRecords: number;
  clearedRecords: number;
  truncatedRecords: number;
}

const MANAGED_RUN_LOG_SOURCES: readonly string[] = ["stdout", "stderr", "supervisor"];
const MANAGED_RUN_LOG_SEVERITIES: readonly string[] = ["info", "warning", "error", "unknown"];

/** Reconoce un registro real bien formado (defensa ante formas inesperadas). */
export function isManagedRunLogRecord(value: unknown): value is ManagedRunLogRecordDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<ManagedRunLogRecordDto>;
  return (
    typeof candidate.sequence === "number" &&
    typeof candidate.timestampMs === "number" &&
    typeof candidate.generation === "number" &&
    typeof candidate.source === "string" &&
    MANAGED_RUN_LOG_SOURCES.includes(candidate.source) &&
    typeof candidate.severity === "string" &&
    MANAGED_RUN_LOG_SEVERITIES.includes(candidate.severity) &&
    typeof candidate.message === "string" &&
    typeof candidate.truncated === "boolean"
  );
}

/** Reconoce la copia de líneas reales bien formada. */
export function isManagedRunLogs(value: unknown): value is ManagedRunLogsDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<ManagedRunLogsDto>;
  return (
    typeof candidate.generation === "number" &&
    Array.isArray(candidate.records) &&
    candidate.records.every(isManagedRunLogRecord) &&
    typeof candidate.recordsInBuffer === "number" &&
    typeof candidate.snapshotCapped === "boolean" &&
    typeof candidate.bufferDiscontinuity === "boolean" &&
    typeof candidate.droppedRecords === "number" &&
    typeof candidate.clearedRecords === "number" &&
    typeof candidate.truncatedRecords === "number"
  );
}

/**
 * Últimas líneas REALES (saneadas y redactadas) del registro de la ejecución
 * gestionada en curso o de la última terminada (T1.7B corrección). Solo
 * lectura: lo consume el modo AVANZADO del fallo de arranque para enseñar lo
 * que el motor dijo de veras (complementa al diagnóstico, que cita la
 * evidencia por secuencia sin llevar el texto). El rechazo IPC se propaga
 * como error real; una forma inesperada también se declara (jamás se pinta
 * un registro inventado).
 */
export async function managedRunLogs(limit?: number): Promise<ManagedRunLogsDto> {
  const response = await invoke("managed_run_logs", limit === undefined ? {} : { limit });
  if (!isManagedRunLogs(response)) {
    throw new ContractShapeError("runLogs");
  }
  return response;
}

/**
 * Líneas de DETALLE del registro real para el modo avanzado: integridad de
 * la evidencia y, por registro, secuencia + conducto + severidad + texto.
 * Sin registros, se declara lo que la evidencia conservada permite afirmar
 * (nunca «sin errores»).
 */
export function managedRunLogsDetailLines(dto: ManagedRunLogsDto, i18n: I18n = ES): string[] {
  const t = i18n.t.engines.logs;
  if (dto.generation === 0) {
    return [t.noRun];
  }
  const lines: string[] = [t.header(dto.generation, dto.recordsInBuffer, dto.records.length)];
  if (dto.snapshotCapped) {
    lines.push(t.capped);
  }
  if (dto.bufferDiscontinuity) {
    lines.push(t.discontinuity(dto.droppedRecords, dto.clearedRecords, dto.truncatedRecords));
  }
  for (const record of dto.records) {
    const cut = record.truncated ? t.cut : "";
    lines.push(`[#${record.sequence}] ${record.source}/${record.severity}: ${record.message}${cut}`);
  }
  return lines;
}

/**
 * Frases LLANAS del informe para el modo sencillo (una por hallazgo: título
 * + recomendación). Un informe sin hallazgos NO se lee como «sin errores»:
 * se declara lo que la evidencia conservada permite afirmar.
 */
export function diagnosticsSimpleLines(dto: ManagedRunDiagnosticsDto, i18n: I18n = ES): string[] {
  const t = i18n.t.engines.logs;
  if (dto.generation === 0) {
    return [t.diagNoRun];
  }
  if (dto.findings.length === 0) {
    return [dto.bufferDiscontinuity || dto.snapshotCapped ? t.diagIncomplete : t.diagUnclear];
  }
  return dto.findings.map(
    // La recomendación empieza en minúscula: también se cita detrás de otra frase.
    (finding) => `${uiText(finding.title, i18n)}: ${uiText(finding.recommendation, i18n)}`,
  );
}

/**
 * Líneas de DETALLE del informe para el modo avanzado: integridad de la
 * evidencia y, por hallazgo, código, severidad, hecho confirmado, hipótesis,
 * recomendación y evidencia citada por secuencia.
 */
export function diagnosticsDetailLines(dto: ManagedRunDiagnosticsDto, i18n: I18n = ES): string[] {
  const t = i18n.t.engines.logs;
  const lines: string[] = [t.diagHeader(dto.generation, dto.recordsAnalyzed, dto.recordsInBuffer)];
  if (dto.snapshotCapped) {
    lines.push(t.diagCapped);
  }
  if (dto.bufferDiscontinuity) {
    lines.push(t.diagDiscontinuity(dto.droppedRecords, dto.clearedRecords, dto.truncatedRecords));
  }
  for (const finding of dto.findings) {
    const evidence = finding.evidence.length > 0 ? t.evidence(finding.evidence.join(", ")) : "";
    const incomplete = finding.evidenceIncomplete ? t.evidenceIncomplete : "";
    lines.push(
      `[${finding.code}] ${uiText(finding.title, i18n)} — ${finding.severity}. ${uiText(finding.observation, i18n)}. ${uiText(finding.possibleCause, i18n)} ${uiText(finding.recommendation, i18n)}${evidence}${incomplete}`,
    );
  }
  return lines;
}
