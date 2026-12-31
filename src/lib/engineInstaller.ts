/**
 * Instalación, preparación del entorno Python y desinstalación de paquetes
 * oficiales de motor (T1.5A + T1.5B).
 *
 * Wrappers de los comandos IPC `engine_install`, `engine_install_cancel`,
 * `engine_install_status`, `engine_uninstall` (espejo de
 * `src-tauri/src/engines/install.rs`) y `engine_prepare`,
 * `engine_prepare_cancel`, `engine_prepare_status` (espejo de
 * `src-tauri/src/engines/prepare.rs`).
 *
 * T1.5B — flujo continuo: al terminar la instalación, la preparación del
 * entorno Python de las dependencias `appManaged` (crear la `.venv` con el
 * Python base detectado e instalar `requirements.txt`) empieza sola como
 * fases más de la MISMA operación; el resultado viaja en
 * `InstallReportDto.preparation`. El botón «Preparar» de «Instalaciones
 * locales» repite la preparación (`enginePrepare`) para instalaciones que
 * quedaron a medias. La preparación ejecuta el Python del equipo y el pip
 * de la venv SIEMPRE por la capa de procesos (Job Object kill-on-close, sin
 * shell); la interfaz solo envía el identificador de instalación.
 *
 * Reglas del instalador (espejo de Rust):
 * - La interfaz solo envía `engineId` + `version` (instalar) o el
 *   identificador de instalación (desinstalar): la URL de descarga, el
 *   asset, el digest, el tipo de archive y la ruta de instalación los
 *   resuelve el backend desde el registro, el manifiesto, el catálogo
 *   conservado y la fuente tipada. La interfaz JAMÁS aporta URLs, rutas ni
 *   nombres de archivo.
 * - La instalación solo procede si el paquete recomendado para este equipo
 *   es `compatible` y la fuente publica su digest sha256 (sin digest
 *   verifiable no se instala: no existe «instalar sin verificar»). La
 *   fuente DEBE publicar además el tamaño del paquete (sin tamaño no se
 *   instala) y debe haber espacio en disco para la estimación declarada.
 * - UNA sola operación de motor a la vez (T1.5B: plaza COMPARTIDA entre
 *   instalación y preparación): la segunda concurrente se rechaza (la
 *   instalación con `installInProgress`; la preparación con
 *   `operationInProgress`). El progreso viaja por un `Channel` de Tauri
 *   (≤4 actualizaciones/s de bytes; datos reales, nunca porcentajes
 *   inventados) y el estado es recuperable en un remontaje con
 *   `engineInstallStatus`. La cancelación es colaborativa
 *   (`engineInstallCancel` → código `cancelled`).
 * - La desinstalación es segura: rechaza con `inUse` si el supervisor
 *   ejecuta un motor de esa carpeta o un perfil guardado apunta a ella
 *   (reporta cuál, sin modificar los perfiles); la instalación se renombra
 *   a una papelera antes de borrarse.
 * - La instalación y la desinstalación NUNCA ejecutan nada. La preparación
 *   del entorno Python (flujo continuo y botón «Preparar») SÍ ejecuta el
 *   Python base del equipo y el pip de la venv, SIEMPRE por la capa de
 *   procesos y solo en instalaciones hechas por la app.
 * - Los rechazos viajan con código estable (`InstallCommandErrorDto`): la
 *   interfaz diferencia el fallo (digest, compatibilidad, red, tamaño…).
 */

import { Channel, invoke } from "@tauri-apps/api/core";
// T1.5B: la preparación reutiliza el informe de dependencias de T1.4C (la
// MISMA forma que ve la interfaz en «Versiones»). `engineCompatibility`
// NO importa este módulo (sin dependencia circular).
import {
  isInstallationDependencyReport,
  type InstallationDependencyReportDto,
} from "./engineCompatibility";
import { ES, type I18n } from "../i18n";
import {
  BackendError,
  contractShapeMessage,
  isBackendMessage,
  type BackendMessage,
} from "./contractError";
import { isUiText, type UiTextDto } from "./uiText";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Informe de una instalación completada (espejo de `InstallReport`). */
export interface InstallReportDto {
  engineId: string;
  version: string;
  /** Identificador de la instalación (el que consume la desinstalación). */
  installationId: string;
  /** Ruta de la instalación (`<raíz>/<motor>/<versión>`). */
  installDir: string;
  /** Ruta al ejecutable del paquete (entrypoint verificado). */
  exePath: string;
  assetId: number;
  assetName: string;
  releaseTag: string;
  /** Digest sha256 publicado por la fuente y verificado contra el paquete. */
  digest: string;
  /** Bytes descargados (verificados por digest). */
  sizeBytes: number;
  installedAtMs: number;
  /** T1.5B — Resultado de la preparación del entorno Python (flujo
   *  continuo). `null` = el motor no declara dependencias `appManaged` de
   *  Python: no había nada que preparar. La instalación SIEMPRE existe: un
   *  fallo de preparación no la deshace (lo declara este campo). */
  preparation: PreparationOutcomeDto | null;
}

/** Resultado de la preparación del entorno Python dentro de una instalación
 *  (T1.5B, flujo continuo; espejo de `PreparationOutcome`). Discriminador
 *  `status`: `ready` (lista para usarse) · `prepared` (entorno Python
 *  preparado, faltan componentes userAction) · `failed` (falló; lleva código
 *  y mensaje) · `cancelled` (cancelada; la instalación sigue existiendo). */
export type PreparationOutcomeDto =
  | { status: "ready"; report: PrepareReportDto }
  | { status: "prepared"; report: PrepareReportDto }
  | { status: "failed"; code: string; message: UiTextDto }
  | { status: "cancelled"; message: UiTextDto };

/** Informe de una desinstalación completada (espejo de `UninstallReport`). */
export interface UninstallReportDto {
  installationId: string;
  engineId: string;
  version: string;
  /** Ruta que se eliminó (validada estructuralmente antes de borrar). */
  installDir: string;
  removedAtMs: number;
}

/** Fase de una instalación en curso (espejo de `InstallPhase`). Desde T1.5B
 *  incluye las fases del flujo continuo de preparación del entorno Python
 *  (`creatingEnvironment`/`installingPackages`/`verifyingEnvironment`): la
 *  preparación es fase más de la MISMA operación. */
export type InstallPhaseDto =
  | "downloading"
  | "extracting"
  | "verifying"
  | "creatingEnvironment"
  | "installingPackages"
  | "verifyingEnvironment";

/** Actualización de progreso de la instalación (espejo de
 *  `InstallProgressDto`): durante la descarga, bytes recibidos/total —
 *  datos REALES del transporte, nunca porcentajes inventados—. En la fase de
 *  paquetes del flujo continuo, el conteo REAL «X de Y» de pip (solo cuando su
 *  salida permite contarlo: `null` = sin dato, jamás se inventa). En el resto
 *  de fases, solo la fase. Viaja por el `Channel` de `engine_install`. */
export interface InstallProgressDto {
  phase: InstallPhaseDto;
  /** Bytes recibidos durante la descarga (`null` en otras fases). */
  receivedBytes: number | null;
  /** Bytes totales del paquete durante la descarga (`null` en otras fases). */
  totalBytes: number | null;
  /** Paquetes directos fijados ya recogidos por pip (`null` = sin dato). */
  packagesCollected: number | null;
  /** Total de paquetes directos fijados en `requirements.txt`
   *  (`null` = sin dato o cero; nunca se inventa). */
  packagesTotal: number | null;
}

/** Estado de la instalación en curso (espejo de `InstallStatusDto`): lo
 *  devuelve `engine_install_status` para recuperar el estado en un
 *  remontaje de la interfaz (qué motor/versión se instala + último
 *  progreso conocido). */
export interface InstallStatusDto {
  inProgress: boolean;
  engineId: string | null;
  version: string | null;
  startedAtMs: number | null;
  progress: InstallProgressDto | null;
}

/** Rechazo de un comando de instalación (espejo de `InstallCommandError`).
 *  El código es estable (camelCase): `invalidVersion`, `unknownEngine`,
 *  `engineNotInstallable`, `releaseNotFound`, `notCompatible`,
 *  `digestMissing`, `digestInvalid`, `sizeMissing`, `insufficientSpace`,
 *  `packageMismatch`, `sourceRejected`, `alreadyInstalled`, `cardNotSeen`,
 *  `installInProgress`, `cancelled`, `entrypointMissing`,
 *  `entrypointCheckFailed`, `outsideScope`, `storageError`,
 *  `installationNotFound`, `inUse`, `internalError`, `ipcRejected` (rechazo
 *  sin forma reconocida), o el código del fallo de descarga/extracción
 *  anidado (p. ej. `sizeExceeded`, `digestMismatch`). */
export interface InstallCommandErrorDto {
  code: string;
  message: UiTextDto;
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

function isUnsignedInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

/** Reconoce el informe de una instalación completada. T1.5B: el campo
 *  `preparation` es ADITIVO — `null` (nada que preparar) o un resultado de
 *  preparación con forma reconocida—. La ausencia de la clave se rechaza (la
 *  serialización REAL de Rust la incluye siempre: un contrato que la omite es
 *  deriva, no «sin preparación»). */
export function isInstallReport(value: unknown): value is InstallReportDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.engineId !== "string" || candidate.engineId === "") return false;
  if (typeof candidate.version !== "string" || candidate.version === "") return false;
  if (typeof candidate.installationId !== "string" || candidate.installationId === "") {
    return false;
  }
  if (typeof candidate.installDir !== "string" || candidate.installDir === "") return false;
  if (typeof candidate.exePath !== "string") return false;
  if (!isUnsignedInteger(candidate.assetId)) return false;
  if (typeof candidate.assetName !== "string" || candidate.assetName === "") return false;
  if (typeof candidate.releaseTag !== "string" || candidate.releaseTag === "") return false;
  if (typeof candidate.digest !== "string" || candidate.digest === "") return false;
  if (!isUnsignedInteger(candidate.sizeBytes)) return false;
  if (!isUnsignedInteger(candidate.installedAtMs)) return false;
  if (!("preparation" in candidate)) return false;
  if (candidate.preparation !== null && !isPreparationOutcome(candidate.preparation)) {
    return false;
  }
  return true;
}

/** Reconoce un resultado de preparación del flujo continuo (T1.5B). */
export function isPreparationOutcome(value: unknown): value is PreparationOutcomeDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  switch (candidate.status) {
    case "ready":
    case "prepared":
      // Llevan el informe de la preparación completada.
      return isPrepareReport(candidate.report);
    case "failed":
      return typeof candidate.code === "string" && isUiText(candidate.message);
    case "cancelled":
      return isUiText(candidate.message);
    default:
      return false;
  }
}

/** Reconoce el informe de una desinstalación completada. */
export function isUninstallReport(value: unknown): value is UninstallReportDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.installationId !== "string" || candidate.installationId === "") {
    return false;
  }
  if (typeof candidate.engineId !== "string" || candidate.engineId === "") return false;
  if (typeof candidate.version !== "string" || candidate.version === "") return false;
  if (typeof candidate.installDir !== "string" || candidate.installDir === "") return false;
  if (!isUnsignedInteger(candidate.removedAtMs)) return false;
  return true;
}

const INSTALL_PHASES: readonly string[] = [
  "downloading",
  "extracting",
  "verifying",
  // T1.5B — fases del flujo continuo de preparación del entorno Python.
  "creatingEnvironment",
  "installingPackages",
  "verifyingEnvironment",
];

/** Reconoce una actualización de progreso del `Channel`. */
export function isInstallProgress(value: unknown): value is InstallProgressDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.phase !== "string" || !INSTALL_PHASES.includes(candidate.phase)) {
    return false;
  }
  // Bytes y conteo de paquetes: o enteros no negativos o `null`/ausentes
  // (fases sin descarga ni conteo contable).
  for (const key of ["receivedBytes", "totalBytes", "packagesCollected", "packagesTotal"]) {
    const raw = candidate[key];
    if (raw !== null && raw !== undefined && !isUnsignedInteger(raw)) return false;
  }
  return true;
}

/** Reconoce el estado de la instalación en curso. */
export function isInstallStatus(value: unknown): value is InstallStatusDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.inProgress !== "boolean") return false;
  for (const key of ["engineId", "version"]) {
    const raw = candidate[key];
    if (raw !== null && typeof raw !== "string") return false;
  }
  if (
    candidate.startedAtMs !== null &&
    candidate.startedAtMs !== undefined &&
    !isUnsignedInteger(candidate.startedAtMs)
  ) {
    return false;
  }
  if (candidate.progress !== null && candidate.progress !== undefined) {
    if (!isInstallProgress(candidate.progress)) return false;
  }
  return true;
}

/** Normaliza una actualización del canal a su forma canónica (los bytes y el
 *  conteo de paquetes ausentes se declaren `null`: la interfaz nunca inventa
 *  cifras). */
function normalizeProgress(value: InstallProgressDto): InstallProgressDto {
  return {
    phase: value.phase,
    receivedBytes: value.receivedBytes ?? null,
    totalBytes: value.totalBytes ?? null,
    packagesCollected: value.packagesCollected ?? null,
    packagesTotal: value.packagesTotal ?? null,
  };
}

/* ─────────────── Error propio del instalador ─────────────── */

/** Error de instalación/desinstalación con código estable del backend.
 *  Los rechazos no estructurados (p. ej. un error interno de Tauri con
 *  cadena suelta) se declaran con el código `ipcRejected`: jamás se
 *  inventa un diagnóstico. */
export class EngineInstallError extends BackendError {
  readonly code: string;
  /** `message` (T3b 4b-3): el texto con código de Rust, o la frase de una
   *  alerta de la app. La interfaz lo pinta con `errorText(error, i18n)`. */
  constructor(code: string, message: BackendMessage) {
    super(message);
    this.name = "EngineInstallError";
    this.code = code;
  }
}

/** Extrae el error estructurado de un rechazo IPC; un rechazo sin forma
 *  reconocida se declara con `ipcRejected` (no se inventa el motivo). */
export function asInstallCommandError(rejection: unknown): EngineInstallError {
  if (rejection instanceof EngineInstallError) return rejection;
  // Rechazo como frase suelta o (T3b 4b-3) como texto con código.
  if (typeof rejection === "string" || isUiText(rejection)) {
    return new EngineInstallError("ipcRejected", rejection);
  }
  if (typeof rejection === "object" && rejection !== null) {
    const candidate = rejection as Record<string, unknown>;
    if (isBackendMessage(candidate.message)) {
      return new EngineInstallError(
        typeof candidate.code === "string" ? candidate.code : "ipcRejected",
        candidate.message,
      );
    }
  }
  return new EngineInstallError(
    "ipcRejected",
    ES.t.contract.rejected,
  );
}

/* ─────────────── Frases llanas (modo Sencillo) ─────────────── */

/** Código estable del backend → motivo llano del rechazo (modo SENCILLO).
 *  T1.5A (corrección del fallo real de validación manual): cuando una
 *  instalación falla, el modo Sencillo muestra UNA frase llana por código
 *  (el mensaje técnico y el código viven en el modo avanzado). Cada código
 *  que el backend puede devolver tiene su frase (espejo de los `code()` de
 *  `src-tauri/src/engines/install.rs`, `download.rs` y `extract.rs`); si
 *  llegara un código desconocido, la frase genérica (el detalle técnico
 *  nunca se pierde: vive en el modo avanzado). */
const SIMPLE_INSTALL_FAILURE_PHRASES: Readonly<Record<string, string>> =
  ES.t.start.installFailure;

/** Frase llana del motivo de un rechazo (modo Sencillo). Un código
 *  desconocido recibe la frase genérica (jamás se inventa un motivo). */
export function simpleInstallFailurePhrase(code: string, i18n: I18n = ES): string {
  const phrases = i18n === ES ? SIMPLE_INSTALL_FAILURE_PHRASES : i18n.t.start.installFailure;
  return phrases[code] ?? i18n.t.start.unexpectedFailure;
}

/** Frase llana completa de un fallo de instalación (modo Sencillo):
 *  «No se pudo instalar {motor} {versión}: {motivo}. No se ha cambiado
 *  nada en tu equipo.» (la versión puede ser desconocida: p. ej. un
 *  rechazo del comando de cancelación). */
export function simpleInstallFailureSentence(
  code: string,
  engineName: string,
  version: string | null,
  i18n: I18n = ES,
): string {
  const target =
    version === null || version === "" ? engineName : `${engineName} ${version}`;
  return i18n.t.start.installFailureSentence(target, simpleInstallFailurePhrase(code, i18n));
}

/* ─────────────── Comandos del instalador ─────────────── */

/**
 * Instala el paquete recomendado para este equipo de una versión del
 * catálogo conservado de un motor. La interfaz solo envía `engineId` +
 * `version`: el resto lo resuelve el backend (URL, asset, digest, archive y
 * ruta de instalación). Nunca se ejecuta nada.
 *
 * T1.5A (corrección): el progreso viaja por un `Channel` de Tauri
 * (≤4 actualizaciones/s de bytes; fases «Descargando»/«Extrayendo»/
 * «Verificando» y, desde T1.5B, las del flujo continuo de preparación del
 * entorno Python —con el conteo REAL «X de Y» de pip cuando su salida lo
 * permite—). `onProgress` es opcional: sin callback, las
 * actualizaciones se descartan (la instalación sigue su curso). Una
 * segunda operación concurrente (instalación o preparación: plaza
 * compartida) se rechaza con `installInProgress` (una sola a la vez).
 *
 * El rechazo se propaga como {@link EngineInstallError} con el código
 * estable del backend (la interfaz diferencia el fallo; la cancelación
 * viaja con `cancelled`).
 */
export async function engineInstall(
  engineId: string,
  version: string,
  onProgress?: (progress: InstallProgressDto) => void,
  /** T6 (1c) — El usuario aceptó instalar aunque su tarjeta gráfica no
   *  llegue. Rust solo perdona eso: lo demás se comprueba igual. */
  acceptIncompatible = false,
  /** T11 — Cambiar el paquete instalado de esa versión por el de la tarjeta de
   *  este equipo, en la misma carpeta. */
  replace = false,
): Promise<InstallReportDto> {
  // Canal de progreso por petición (sin canal global): Rust lo entrega en
  // el argumento `onProgress` del comando. Una actualización de forma
  // inesperada se descarta sin detener la instalación (jamás se inventa
  // una cifra).
  const channel = new Channel<InstallProgressDto>((message) => {
    if (onProgress === undefined) return;
    if (isInstallProgress(message)) onProgress(normalizeProgress(message));
  });
  let response: unknown;
  try {
    response = await invoke("engine_install", {
      engineId,
      version,
      // Solo viaja cuando se aceptó: una instalación normal no cambia.
      ...(acceptIncompatible ? { acceptIncompatible } : {}),
      ...(replace ? { replace } : {}),
      onProgress: channel,
    });
  } catch (rejection) {
    throw asInstallCommandError(rejection);
  }
  if (!isInstallReport(response)) {
    throw new EngineInstallError(
      "ipcRejected",
      contractShapeMessage("installReport"),
    );
  }
  return response;
}

/**
 * Cancela la instalación en curso (T1.5A, corrección). La cancelación es
 * COLABORATIVA: el backend la recoge entre chunks (descarga) y entre
 * entradas (extracción); la preparación se limpia y la plaza se libera.
 * Devuelve `true` si había instalación que cancelar; `false` si no había
 * ninguna en curso.
 */
export async function engineInstallCancel(): Promise<boolean> {
  let response: unknown;
  try {
    response = await invoke("engine_install_cancel");
  } catch (rejection) {
    throw asInstallCommandError(rejection);
  }
  return response === true;
}

/**
 * Estado de la instalación en curso (T1.5A, corrección): la interfaz lo
 * usa en el MONTAJE para recuperar el estado (qué motor y versión se
 * están instalando + último progreso conocido) y para ofrecer la
 * cancelación. Solo lectura.
 */
export async function engineInstallStatus(): Promise<InstallStatusDto> {
  let response: unknown;
  try {
    response = await invoke("engine_install_status");
  } catch (rejection) {
    throw asInstallCommandError(rejection);
  }
  if (!isInstallStatus(response)) {
    throw new EngineInstallError(
      "ipcRejected",
      contractShapeMessage("installStatus"),
    );
  }
  return response;
}

/**
 * Desinstala una instalación hecha por la app (solo las que llevan recibo
 * en la carpeta de datos local de la app; las instalaciones detectadas por
 * otras fuentes no se tocan).
 *
 * T1.5A (corrección — desinstalación segura): el backend rechaza con
 * `inUse` si la instalación está en uso (el supervisor ejecuta un motor de
 * esa carpeta o un perfil guardado apunta a ella; el mensaje reporta
 * cuál(es), sin modificar los perfiles). La instalación se renombra a una
 * papelera antes de borrarse (nunca se borra de golpe) y el borrado no
 * sigue enlaces. El rechazo se propaga como {@link EngineInstallError}.
 */
export async function engineUninstall(
  installationId: string,
): Promise<UninstallReportDto> {
  let response: unknown;
  try {
    response = await invoke("engine_uninstall", { installationId });
  } catch (rejection) {
    throw asInstallCommandError(rejection);
  }
  if (!isUninstallReport(response)) {
    throw new EngineInstallError(
      "ipcRejected",
      contractShapeMessage("uninstallReport"),
    );
  }
  return response;
}

/* ═══════════ Preparación del entorno Python (T1.5B) ═══════════ */

/** Fase de la preparación del entorno Python (espejo de `PreparePhase`);
 *  mismos códigos estables que las fases de preparación del flujo continuo de
 *  instalación (convención única de nombres). T1.7A: `updatingEngine` es la
 *  fase del segundo motor (Strata): su preparación ejecuta el comando
 *  documentado del propio paquete (trae su runtime incluido), no el entorno
 *  Python de Basalt. */
export type PreparePhaseDto =
  | "creatingEnvironment"
  | "installingPackages"
  | "verifyingEnvironment"
  | "updatingEngine";

/** Actualización de progreso de la preparación (espejo de
 *  `PrepareProgressDto`): la fase viaja siempre; el conteo de paquetes
 *  («X de Y») SOLO cuando la salida REAL de pip permite contarlo (requisitos
 *  directos fijados ya reportados «Collecting» por pip): `null` = sin números
 *  (jamás se inventan; la preparación no mueve bytes contables). Viaja por el
 *  `Channel` de `engine_prepare`. */
export interface PrepareProgressDto {
  phase: PreparePhaseDto;
  /** Paquetes directos fijados ya recogidos por pip (`null` = sin dato). */
  packagesCollected: number | null;
  /** Total de paquetes directos fijados en `requirements.txt`
   *  (`null` = sin dato o cero; nunca se inventa). */
  packagesTotal: number | null;
}

/** Informe de una preparación completada (espejo de `PrepareReport`).
 *  «Lista para usarse» (`ready`) exige las tres fases Y todas las
 *  comprobaciones de T1.4C `satisfied`; si faltan componentes `userAction`
 *  (p. ej. las bibliotecas CUDA), se declara cuántos faltan. */
export interface PrepareReportDto {
  installationId: string;
  engineId: string;
  version: string;
  installDir: string;
  /** Fases completadas (en orden). */
  phasesCompleted: PreparePhaseDto[];
  /** Paquetes directos fijados que pip reportó «Collecting» durante la fase
   *  de paquetes (SALIDA REAL: jamás se inventan; `null` = pip no reportó
   *  conteo contable). */
  packagesCollected: number | null;
  /** Total de paquetes directos fijados en `requirements.txt` (`null` = sin
   *  total reconocible: nunca se inventan números). */
  packagesTotal: number | null;
  /** Comprobación de espacio del destino contra la estimación DECLARADA
   *  provisional (2 GiB): texto declarado de lo comprobado; `null` = el hecho
   *  del equipo no declaraba espacio libre (se procedió sin dato y la duda se
   *  declara, nunca se oculta). */
  spaceCheck: UiTextDto | null;
  /** ¿Lista para usarse? */
  ready: boolean;
  /** Repetición de la comprobación de dependencias de T1.4C (la misma forma
   *  que ve la interfaz en «Versiones»). */
  dependencies: InstallationDependencyReportDto;
  finishedAtMs: number;
}

/** Estado de la preparación en curso (espejo de `PrepareStatusDto`): lo
 *  devuelve `engine_prepare_status` para recuperar el estado en un remontaje
 *  (qué instalación se prepara + último progreso conocido). */
export interface PrepareStatusDto {
  inProgress: boolean;
  installationId: string | null;
  startedAtMs: number | null;
  progress: PrepareProgressDto | null;
}

const PREPARE_PHASES: readonly string[] = [
  "creatingEnvironment",
  "installingPackages",
  "verifyingEnvironment",
  // T1.7A — la preparación del segundo motor (Strata): el comando
  // documentado del propio paquete bajo supervisor.
  "updatingEngine",
];

/** Reconoce una actualización de progreso de la preparación. */
export function isPrepareProgress(value: unknown): value is PrepareProgressDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.phase !== "string" || !PREPARE_PHASES.includes(candidate.phase)) {
    return false;
  }
  // Conteo de paquetes: o enteros no negativos o `null`/ausentes (sin dato).
  for (const key of ["packagesCollected", "packagesTotal"]) {
    const raw = candidate[key];
    if (raw !== null && raw !== undefined && !isUnsignedInteger(raw)) return false;
  }
  return true;
}

/** Reconoce una actualización del canal de la preparación a su forma
 *  canónica (el conteo ausente se declara `null`: nunca se inventa). */
function normalizePrepareProgress(value: PrepareProgressDto): PrepareProgressDto {
  return {
    phase: value.phase,
    packagesCollected: value.packagesCollected ?? null,
    packagesTotal: value.packagesTotal ?? null,
  };
}

/** Reconoce el informe de una preparación completada. */
export function isPrepareReport(value: unknown): value is PrepareReportDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.installationId !== "string" || candidate.installationId === "") {
    return false;
  }
  if (typeof candidate.engineId !== "string" || candidate.engineId === "") return false;
  if (typeof candidate.version !== "string" || candidate.version === "") return false;
  if (typeof candidate.installDir !== "string" || candidate.installDir === "") return false;
  if (!Array.isArray(candidate.phasesCompleted)) return false;
  for (const phase of candidate.phasesCompleted) {
    if (typeof phase !== "string" || !PREPARE_PHASES.includes(phase)) return false;
  }
  // Conteo REAL de paquetes (o `null`/ausente: nunca se inventa).
  for (const key of ["packagesCollected", "packagesTotal"]) {
    const raw = candidate[key];
    if (raw !== null && raw !== undefined && !isUnsignedInteger(raw)) return false;
  }
  // Texto declarado de la comprobación de espacio (o `null`/ausente: sin dato).
  if (
    candidate.spaceCheck !== null &&
    candidate.spaceCheck !== undefined &&
    !isUiText(candidate.spaceCheck)
  ) {
    return false;
  }
  if (typeof candidate.ready !== "boolean") return false;
  // `dependencies` se valida con la guarda de T1.4C (misma forma que ve la
  // interfaz en «Versiones»).
  if (!isInstallationDependencyReport(candidate.dependencies)) return false;
  if (!isUnsignedInteger(candidate.finishedAtMs)) return false;
  return true;
}

/** Reconoce el estado de la preparación en curso. */
export function isPrepareStatus(value: unknown): value is PrepareStatusDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.inProgress !== "boolean") return false;
  if (
    candidate.installationId !== null &&
    candidate.installationId !== undefined &&
    typeof candidate.installationId !== "string"
  ) {
    return false;
  }
  if (
    candidate.startedAtMs !== null &&
    candidate.startedAtMs !== undefined &&
    !isUnsignedInteger(candidate.startedAtMs)
  ) {
    return false;
  }
  if (candidate.progress !== null && candidate.progress !== undefined) {
    if (!isPrepareProgress(candidate.progress)) return false;
  }
  return true;
}

/** Código estable de la preparación → motivo llano (modo SENCILLO). Espejo de
 *  los `code()` de `src-tauri/src/engines/prepare.rs` (T1.5B): cada código que
 *  el backend puede devolver tiene su frase llana (sin jerga: nada de «venv»,
 *  «pip» ni «dist-info»). */
const SIMPLE_PREPARE_FAILURE_PHRASES: Readonly<Record<string, string>> =
  ES.t.start.prepareFailure;

/** Frase llana del motivo de un rechazo de preparación (modo SENCILLO). Un
 *  código desconocido recibe la frase genérica (jamás se inventa un motivo). */
export function simplePrepareFailurePhrase(code: string, i18n: I18n = ES): string {
  const phrases = i18n === ES ? SIMPLE_PREPARE_FAILURE_PHRASES : i18n.t.start.prepareFailure;
  return phrases[code] ?? i18n.t.start.unexpectedFailure;
}

/**
 * Prepara el entorno Python de una instalación hecha por la app (T1.5B):
 * crea la `.venv` con el Python base detectado del equipo e instala
 * `requirements.txt`, ejecutando SIEMPRE por la capa de procesos (Job Object
 * kill-on-close, sin shell, plazos acotados). La interfaz solo envía el
 * identificador de instalación.
 *
 * Solo alcanza instalaciones CON recibo de la app (las instalaciones del
 * usuario no se tocan nunca). Rechaza con `pythonBaseMissing` (sin ejecutar
 * nada) si no hay Python base válido, con `inUse` si la instalación está en
 * uso y con `cancelled` si se cancela. UNA sola operación de motor a la vez
 * (instalación o preparación: plaza compartida `operationInProgress`).
 *
 * El progreso viaja por un `Channel` de Tauri (una actualización por fase).
 * El rechazo se propaga como {@link EngineInstallError} con el código
 * estable del backend.
 */
export async function enginePrepare(
  installationId: string,
  onProgress?: (progress: PrepareProgressDto) => void,
): Promise<PrepareReportDto> {
  const channel = new Channel<PrepareProgressDto>((message) => {
    if (onProgress === undefined) return;
    if (isPrepareProgress(message)) onProgress(normalizePrepareProgress(message));
  });
  let response: unknown;
  try {
    response = await invoke("engine_prepare", {
      installationId,
      onProgress: channel,
    });
  } catch (rejection) {
    throw asInstallCommandError(rejection);
  }
  if (!isPrepareReport(response)) {
    throw new EngineInstallError(
      "ipcRejected",
      contractShapeMessage("prepareReport"),
    );
  }
  return response;
}

/**
 * Cancela la preparación en curso (colaborativa: la tarea la recoge entre
 * fases y las tareas de proceso entre sondeos). Devuelve `true` si había
 * preparación que cancelar; `false` si no había ninguna en curso.
 */
export async function enginePrepareCancel(): Promise<boolean> {
  let response: unknown;
  try {
    response = await invoke("engine_prepare_cancel");
  } catch (rejection) {
    throw asInstallCommandError(rejection);
  }
  return response === true;
}

/**
 * Estado de la preparación en curso (remontaje de la interfaz: qué
 * instalación se está preparando + último progreso conocido). Solo lectura.
 */
export async function enginePrepareStatus(): Promise<PrepareStatusDto> {
  let response: unknown;
  try {
    response = await invoke("engine_prepare_status");
  } catch (rejection) {
    throw asInstallCommandError(rejection);
  }
  if (!isPrepareStatus(response)) {
    throw new EngineInstallError(
      "ipcRejected",
      contractShapeMessage("prepareStatus"),
    );
  }
  return response;
}
