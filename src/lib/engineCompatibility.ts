/**
 * Manifiestos de motor y evaluación de compatibilidad (T1.4A + ejes T1.4B +
 * dependencias T1.4C).
 *
 * DTOs que viajan desde el backend Rust
 * (`src-tauri/src/engines/requirements.rs` + `dependencies.rs` +
 * `manifest.rs` + `system/`) y wrappers de los comandos IPC
 * `engine_compatibility` y `engine_installation_dependencies` (ambos de solo
 * lectura, SIN red: evalúan el catálogo conservado de T1.3 contra el
 * manifiesto incorporado del motor, los hechos del sistema de este equipo
 * —sonreados bajo demanda por `system_facts_get`— y las dependencias
 * comprobadas con archivos reales —T1.4C: nunca se ejecuta ningún
 * programa—).
 *
 * Reglas del veredicto (espejo de Rust):
 * - Tri-estado + no aplicable + preparable: un requisito solo es `met`/`notMet`
 *   con hechos definitorios de este equipo; sin hecho verificable es `unknown`
 *   (jamás se afirma lo contrario sin evidencia); si el alcance del requisito
 *   apunta a otra plataforma conocida es `notApplicable`; y si la dependencia
 *   que respalda el requisito la prepara la app al instalar
 *   (`provisionable`), el requisito es `preparable` —«se preparará al
 *   instalar», NUNCA «cumplido»: todavía no hay nada que verificar en el
 *   equipo— (T1.5A, corrección).
 * - Dos ejes por paquete (T1.4B): el veredicto de un paquete que casa con
 *   este equipo se compone de `hardware` (plataforma + SO/CPU/RAM/disco +
 *   GPUs sonreadas) y `dependencies` (comprobación de dependencias T1.4C);
 *   el estado global deriva de los ejes y conserva «Unknown nunca es
 *   Compatible».
 * - Dependencias de runtime (T1.4C): cada una se comprueba con archivos
 *   reales y queda `satisfied` (verificada), `provisionable` (la app la
 *   prepara al instalar), `missing` (el usuario debe resolverla) o
 *   `unknown` (no verificable). Las de instalación solo se comprueban
 *   sobre instalaciones existentes; en el contexto de catálogo (paquete
 *   NO instalado) son `provisionable`.
 * - Una release fuera del rango `appliesTo` del manifiesto no se respalda:
 *   sus paquetes son `outOfManifestRange`.
 * - El paquete recomendado solo se ofrece si la release está en rango y el
 *   paquete casa con la plataforma de este equipo; su estado viaja declarado
 *   (`compatible` o `unverified`): se informa, no se promete.
 * - Los hechos del sistema (`facts`) son reales (los sondea el backend bajo
 *   demanda); lo que no pueden afirmar queda `null`/vacío con su motivo,
 *   nunca se rellena con suposiciones.
 */

import { invoke } from "@tauri-apps/api/core";
import { ES, type I18n } from "../i18n";

import { isSystemFacts, type SystemFactsDto } from "./systemFacts";
import { ContractShapeError } from "./contractError";
import { isNullableUiText, isUiText, isUiTextArray, uiText, type UiTextDto } from "./uiText";

// Los tipos y utilidades de los hechos del sistema (T1.4B) viven en
// `./systemFacts` (su contrato propio, consumido también por la tarjeta
// «Este equipo»). Se re-exportan aquí para que el contrato de
// compatibilidad siga exponiéndolos en un único import.
export {
  SYSTEM_OS_LABEL,
  cpuExtensionLabel,
  isGpuFacts,
  isSystemFacts,
  systemFactsLabel,
  type CpuExtensionDto,
  type GpuFactsDto,
  type GpuMemoryKindDto,
  type GpuVendorDto,
  type SystemArchDto,
  type SystemFactsDto,
  type SystemOsDto,
} from "./systemFacts";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Estado de un requisito frente a este equipo; código cerrado.
 *  `preparable`: la dependencia que respalda el requisito la prepara la app
 *  al instalar (nunca se muestra como «cumplido»: todavía no existe nada que
 *  comprobar en el equipo). */
export type RequirementStatusCodeDto =
  | "met"
  | "notMet"
  | "unknown"
  | "notApplicable"
  | "preparable";

/** Tipo de requisito del manifiesto; código cerrado. */
export type RequirementKindDto =
  | "osVersion"
  | "cpuExtension"
  | "runtimeDependency"
  | "memoryMinimum"
  | "diskMinimum";

/** Estado global de un paquete del catálogo frente a este equipo; código
 *  cerrado. */
export type PackageStatusCodeDto =
  | "compatible"
  | "incompatible"
  | "unverified"
  | "otherPlatform"
  | "noPackage"
  | "machineUnknown"
  | "outOfManifestRange";

/** Estado de un eje del veredicto de un paquete (T1.4B); `unverified`
 *  NUNCA es `compatible` (misma regla que los requisitos). */
export type AxisStatusDto = "compatible" | "incompatible" | "unverified";

/** Veredicto de UN eje (hardware o dependencias) de un paquete. */
export interface AxisVerdictDto {
  status: AxisStatusDto;
  /** Descripción legible del eje (español, la genera el backend). */
  detail: UiTextDto;
}

/** Estado de una dependencia comprobada (T1.4C); catálogo cerrado. */
export type DependencyStatusDto =
  | "satisfied"
  | "provisionable"
  | "missing"
  | "unknown";

/** Tipo de comprobación de una dependencia (espejo de Rust); `"none"` = sin
 *  comprobación declarada en el manifiesto. */
export type DependencyCheckTypeDto =
  | "pythonBase"
  | "pythonVenv"
  | "pythonRequirements"
  | "sharedLibrary"
  | "none";

/** Quién resuelve una dependencia si falta (del manifiesto); `null` = no
 *  declara. */
export type ProvisionKindDto = "appManaged" | "userAction";

/** Resultado de comprobar UNA dependencia (T1.4C): estado, dónde se
 *  encontró, evidencia y orientación cuando procede. */
export interface DependencyCheckResultDto {
  requirementId: string;
  /** Nombre de la dependencia tal cual la documenta la fuente. */
  name: UiTextDto;
  checkType: DependencyCheckTypeDto;
  /** Versión mínima de la comprobación; `null` si no aplica. */
  minVersion: string | null;
  status: DependencyStatusDto;
  provision: ProvisionKindDto | null;
  /** Descripción legible del estado (español, la genera el backend). */
  detail: UiTextDto;
  /** Rutas DÓNDE se encontró (evidencia de la comprobación). */
  foundPaths: string[];
  /** Fuente de la evidencia del requisito (del manifiesto); `null` =
   *  supuesto. */
  evidenceSource: UiTextDto | null;
  /** Orientación accionable cuando falta y es `userAction`: SIN enlaces. */
  guidance: UiTextDto | null;
  /** Etiqueta sin jerga para el modo sencillo. */
  simpleLabel: UiTextDto;
}

/** Informe de dependencias de UNA instalación existente (T1.4C). */
export interface InstallationDependencyReportDto {
  /** Ruta del ejecutable evaluado (tal cual se solicitó). */
  exePath: string;
  /** Motor derivado del nombre del ejecutable; `null` = no reconocido o no
   *  evaluable (el motivo viaja en `notes`). */
  engineId: string | null;
  /** Versión INFERIDA del directorio de instalación (T1.5B): el componente
   *  final de su raíz (`…\basalt\0.7.2\bin\basalt.exe` → «0.7.2»); `null` =
   *  no derivable. La versión inferida de un nombre de carpeta es SIEMPRE
   *  candidata (nunca un hecho verificado). */
  version: string | null;
  /** ¿Instalación hecha por la app (T1.5B)? `true` si su raíz lleva el recibo
   *  de instalación: lo que la app prepara es `appManaged` y la app puede
   *  rehacerlo («Preparar»). `false` = instalación detectada: no se toca
   *  nunca. */
  appManaged: boolean;
  /** ¿Lista para usarse? Exige TODAS las comprobaciones `satisfied`. */
  ready: boolean;
  /** Comprobaciones que no están `satisfied`: lo que la UI sencillo anuncia
   *  como «N componentes». */
  pendingCount: number;
  /** Cada dependencia con su estado, ruta donde se encontró y evidencia. */
  checks: DependencyCheckResultDto[];
  /** Avisos PROPIOS de esta instalación (ámbito de su ruta, nombre no
   *  reconocido, manifiesto ausente/inválido, lecturas de su carpeta): nunca
   *  descargan el informe. Los avisos de la búsqueda en el equipo NO van
   *  aquí: viajan en `searchNotes` del resultado completo. */
  notes: UiTextDto[];
}

/** Resultado COMPLETO de la comprobación de dependencias de un lote (T1.4C):
 *  un informe por ruta solicitada (en el orden pedido) MÁS los avisos de la
 *  búsqueda de componentes en el EQUIPO (PATH y directorios de bibliotecas).
 *  Esos avisos dependen del PATH del equipo, NO de cada instalación: la
 *  interfaz los muestra UNA sola vez, a nivel de tarjeta y solo en modo
 *  avanzado. */
export interface InstallationDependenciesCheckDto {
  reports: InstallationDependencyReportDto[];
  searchNotes: UiTextDto[];
}

/** Evaluación de un requisito del manifiesto frente a este equipo. */
export interface RequirementEvaluationDto {
  id: string;
  kind: RequirementKindDto;
  status: RequirementStatusCodeDto;
  /** Descripción legible del estado (español, la genera el backend). */
  detail: UiTextDto;
  /** Fuente de la evidencia del requisito; `null` si es supuesto. */
  evidenceSource: UiTextDto | null;
  assumed: boolean;
  /** Aclaración opcional (obligatoria si el requisito es supuesto). */
  note: UiTextDto | null;
}

/** Evaluación de un asset de una release frente a este equipo. */
export interface PackageEvaluationDto {
  assetName: string;
  /** Índice del paquete del manifiesto que casa con el asset; `null` =
   *  ningún paquete declarado casa con este nombre. */
  packageIndex: number | null;
  status: PackageStatusCodeDto;
  detail: UiTextDto;
  /** Eje HARDWARE del veredicto (T1.4B); `null` = eje no evaluado (fuera de
   *  rango, sin paquete declarado, otra plataforma o máquina desconocida). */
  hardware: AxisVerdictDto | null;
  /** Eje DEPENDENCIAS del veredicto (T1.4B, comprobación pendiente hasta
   *  T1.4C); mismas reglas de `null` que `hardware`. */
  dependencies: AxisVerdictDto | null;
}

/** Paquete recomendado para este equipo en una release. */
export interface PackageRecommendationDto {
  assetName: string;
  packageIndex: number;
  /** Archivos que se descargan e instalan con él (las bibliotecas CUDA de
   *  llama.cpp); sin ninguno, Rust omite la clave. */
  companions?: string[];
  /** Estado del recomendado (`compatible` o `unverified`). */
  status: PackageStatusCodeDto;
  detail: UiTextDto;
}

/** Evaluación de UNA release del catálogo frente al manifiesto. */
export interface ReleaseCompatibilityDto {
  releaseId: number;
  tag: string;
  version: string | null;
  versionRecognized: boolean;
  inRange: boolean;
  /** `null` = ninguno (declarado); nunca se recomienda a ciegas. */
  recommended: PackageRecommendationDto | null;
  /** T6 (1c) — Paquete que se puede instalar «de todos modos»: lo ÚNICO que
   *  falla es la tarjeta gráfica. Lo decide Rust; nunca a la vez que
   *  `recommended`. */
  installableAnyway: PackageRecommendationDto | null;
  assets: PackageEvaluationDto[];
}

/** Panorama de compatibilidad de un motor con este equipo. */
export interface CompatibilityOverviewDto {
  engineId: string;
  schemaVersion: number;
  appliesToMin: string | null;
  appliesToMax: string | null;
  facts: SystemFactsDto;
  requirements: RequirementEvaluationDto[];
  /** Estado de cada dependencia de runtime del manifiesto frente a este
   *  equipo (T1.4C): contexto de catálogo (paquete NO instalado) —las
   *  dependencias del equipo se evalúan de verdad y las de instalación son
   *  `provisionable`. Las de alcance ajeno a este equipo NO están aquí
   *  (son `notApplicable` en `requirements`). */
  dependencies: DependencyCheckResultDto[];
  /** Avisos de la comprobación de dependencias (T1.4C): directorios de
   *  búsqueda omitidos o ilegibles, límites. Nunca descargan el informe. */
  dependencyNotes: UiTextDto[];
  releases: ReleaseCompatibilityDto[];
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const REQUIREMENT_STATUSES: readonly string[] = [
  "met",
  "notMet",
  "unknown",
  "notApplicable",
  "preparable",
];
const REQUIREMENT_KINDS: readonly string[] = [
  "osVersion",
  "cpuExtension",
  "runtimeDependency",
  "memoryMinimum",
  "diskMinimum",
];
const PACKAGE_STATUSES: readonly string[] = [
  "compatible",
  "incompatible",
  "unverified",
  "otherPlatform",
  "noPackage",
  "machineUnknown",
  "outOfManifestRange",
];
const AXIS_STATUSES: readonly string[] = [
  "compatible",
  "incompatible",
  "unverified",
];
const DEPENDENCY_STATUSES: readonly string[] = [
  "satisfied",
  "provisionable",
  "missing",
  "unknown",
];
const DEPENDENCY_CHECK_TYPES: readonly string[] = [
  "pythonBase",
  "pythonVenv",
  "pythonRequirements",
  "sharedLibrary",
  "none",
];
const PROVISION_KINDS: readonly string[] = ["appManaged", "userAction"];

function isNullableString(value: unknown): boolean {
  return value === null || typeof value === "string";
}

function isNonNegativeInteger(value: unknown): boolean {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

function isNullableNonNegativeInteger(value: unknown): boolean {
  return value === null || isNonNegativeInteger(value);
}

/** Reconoce una evaluación de requisito bien formada. */
export function isRequirementEvaluation(
  value: unknown,
): value is RequirementEvaluationDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.id !== "string" || candidate.id === "") return false;
  if (typeof candidate.kind !== "string") return false;
  if (!REQUIREMENT_KINDS.includes(candidate.kind)) return false;
  if (typeof candidate.status !== "string") return false;
  if (!REQUIREMENT_STATUSES.includes(candidate.status)) return false;
  if (!isUiText(candidate.detail)) return false;
  if (!isNullableUiText(candidate.evidenceSource)) return false;
  if (typeof candidate.assumed !== "boolean") return false;
  if (!isNullableUiText(candidate.note)) return false;
  return true;
}

/** Reconoce un veredicto de eje bien formado (T1.4B). */
export function isAxisVerdict(value: unknown): value is AxisVerdictDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.status !== "string") return false;
  if (!AXIS_STATUSES.includes(candidate.status)) return false;
  return isUiText(candidate.detail);
}

/** Reconoce una comprobación de dependencia bien formada (T1.4C). */
export function isDependencyCheckResult(
  value: unknown,
): value is DependencyCheckResultDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.requirementId !== "string" || candidate.requirementId === "") {
    return false;
  }
  if (!isUiText(candidate.name)) return false;
  if (
    typeof candidate.checkType !== "string" ||
    !DEPENDENCY_CHECK_TYPES.includes(candidate.checkType)
  ) {
    return false;
  }
  if (!isNullableString(candidate.minVersion)) return false;
  if (
    typeof candidate.status !== "string" ||
    !DEPENDENCY_STATUSES.includes(candidate.status)
  ) {
    return false;
  }
  if (
    candidate.provision !== null &&
    (typeof candidate.provision !== "string" ||
      !PROVISION_KINDS.includes(candidate.provision))
  ) {
    return false;
  }
  if (!isUiText(candidate.detail)) return false;
  if (!Array.isArray(candidate.foundPaths)) return false;
  if (!candidate.foundPaths.every((path) => typeof path === "string")) {
    return false;
  }
  if (!isNullableUiText(candidate.evidenceSource)) return false;
  if (!isNullableUiText(candidate.guidance)) return false;
  return isUiText(candidate.simpleLabel);
}

/** Reconoce el informe de dependencias de una instalación (T1.4C). */
export function isInstallationDependencyReport(
  value: unknown,
): value is InstallationDependencyReportDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.exePath !== "string" || candidate.exePath === "") {
    return false;
  }
  if (!isNullableString(candidate.engineId)) return false;
  // T1.5B (fix 3): versión inferida del directorio (o `null`) + presencia del
  // recibo de la app.
  if (!isNullableString(candidate.version)) return false;
  if (typeof candidate.appManaged !== "boolean") return false;
  if (typeof candidate.ready !== "boolean") return false;
  if (!isNonNegativeInteger(candidate.pendingCount)) return false;
  if (!Array.isArray(candidate.checks)) return false;
  if (!candidate.checks.every(isDependencyCheckResult)) return false;
  return isUiTextArray(candidate.notes);
}

/** Reconoce el resultado completo de la comprobación de dependencias de un
 *  lote (T1.4C). */
export function isInstallationDependenciesCheck(
  value: unknown,
): value is InstallationDependenciesCheckDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (!Array.isArray(candidate.reports)) return false;
  if (!candidate.reports.every(isInstallationDependencyReport)) return false;
  return isUiTextArray(candidate.searchNotes);
}

/** Reconoce una evaluación de paquete bien formada. */
export function isPackageEvaluation(value: unknown): value is PackageEvaluationDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.assetName !== "string" || candidate.assetName === "") {
    return false;
  }
  if (!isNullableNonNegativeInteger(candidate.packageIndex)) return false;
  if (typeof candidate.status !== "string") return false;
  if (!PACKAGE_STATUSES.includes(candidate.status)) return false;
  if (!isUiText(candidate.detail)) return false;
  // Ejes del veredicto (T1.4B): objeto o `null` (eje no evaluado).
  for (const axis of [candidate.hardware, candidate.dependencies]) {
    if (axis !== null && !isAxisVerdict(axis)) return false;
  }
  return true;
}

/** Reconoce un paquete recomendado bien formado. */
export function isPackageRecommendation(
  value: unknown,
): value is PackageRecommendationDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.assetName !== "string" || candidate.assetName === "") {
    return false;
  }
  if (!isNonNegativeInteger(candidate.packageIndex)) return false;
  if (
    candidate.companions !== undefined &&
    !(
      Array.isArray(candidate.companions) &&
      candidate.companions.every((name) => typeof name === "string" && name !== "")
    )
  ) {
    return false;
  }
  if (typeof candidate.status !== "string") return false;
  if (!PACKAGE_STATUSES.includes(candidate.status)) return false;
  if (!isUiText(candidate.detail)) return false;
  return true;
}

/** Reconoce la evaluación de una release bien formada. */
export function isReleaseCompatibility(
  value: unknown,
): value is ReleaseCompatibilityDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (!isNonNegativeInteger(candidate.releaseId)) return false;
  if (typeof candidate.tag !== "string" || candidate.tag === "") return false;
  if (!isNullableString(candidate.version)) return false;
  if (typeof candidate.versionRecognized !== "boolean") return false;
  if (typeof candidate.inRange !== "boolean") return false;
  if (
    candidate.recommended !== null &&
    !isPackageRecommendation(candidate.recommended)
  ) {
    return false;
  }
  if (
    candidate.installableAnyway !== null &&
    !isPackageRecommendation(candidate.installableAnyway)
  ) {
    return false;
  }
  if (!Array.isArray(candidate.assets)) return false;
  return candidate.assets.every(isPackageEvaluation);
}

/** Reconoce el panorama completo de compatibilidad. */
export function isCompatibilityOverview(
  value: unknown,
): value is CompatibilityOverviewDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.engineId !== "string" || candidate.engineId === "") {
    return false;
  }
  if (!isNonNegativeInteger(candidate.schemaVersion)) return false;
  if (!isNullableString(candidate.appliesToMin)) return false;
  if (!isNullableString(candidate.appliesToMax)) return false;
  if (!isSystemFacts(candidate.facts)) return false;
  if (!Array.isArray(candidate.requirements)) return false;
  if (!candidate.requirements.every(isRequirementEvaluation)) return false;
  if (!Array.isArray(candidate.dependencies)) return false;
  if (!candidate.dependencies.every(isDependencyCheckResult)) return false;
  if (!isUiTextArray(candidate.dependencyNotes)) return false;
  if (!Array.isArray(candidate.releases)) return false;
  return candidate.releases.every(isReleaseCompatibility);
}

/* ─────────────── Consulta de compatibilidad ─────────────── */

/**
 * Compatibilidad del catálogo conservado de un motor con este equipo (solo
 * lectura, SIN red: el backend evalúa lo conservado por el catálogo T1.3
 * contra el manifiesto incorporado del motor y los hechos del sistema).
 *
 * Si el backend rechaza el comando (motor desconocido o sin manifiesto), el
 * rechazo se propaga: la interfaz muestra el error real, jamás una
 * compatibilidad inventada.
 */
export async function engineCompatibility(
  engineId: string,
): Promise<CompatibilityOverviewDto> {
  const response = await invoke("engine_compatibility", { engineId });
  if (!isCompatibilityOverview(response)) {
    throw new ContractShapeError("compatibility");
  }
  return response;
}

/**
 * Comprobación de dependencias de instalaciones EXISTENTES (T1.4C): solo
 * lectura de archivos y del entorno de cada carpeta (la `.venv`, sus
 * requisitos fijados y las bibliotecas presentes). No se ejecuta ningún
 * programa: todo son hechos de archivo.
 *
 * Si el backend rechaza el comando, el rechazo se propaga: la interfaz
 * muestra el error real, jamás un informe de dependencias inventado.
 */
export async function engineInstallationDependencies(
  exePaths: string[],
): Promise<InstallationDependenciesCheckDto> {
  const response = await invoke("engine_installation_dependencies", {
    exePaths,
  });
  if (!isInstallationDependenciesCheck(response)) {
    throw new ContractShapeError("dependencies");
  }
  return response;
}

/* ─────────────── Etiquetas y formato para la interfaz ─────────────── */

/** Estado de un requisito, en lenguaje del usuario. `preparable`: la app lo
 *  preparará al instalar (NO es «cumplido»: todavía no hay nada que verificar
 *  en el equipo —p. ej. el entorno Python de la instalación—). */
export const REQUIREMENT_STATUS_LABEL: Readonly<Record<RequirementStatusCodeDto, string>> =
  ES.t.catalog.requirementStatus;

/** Variante de insignia por estado de requisito. */
export const REQUIREMENT_STATUS_VARIANT: Record<
  RequirementStatusCodeDto,
  "success" | "danger" | "neutral" | "warning" | "info"
> = {
  met: "success",
  notMet: "danger",
  unknown: "neutral",
  notApplicable: "warning",
  preparable: "info",
};

/** Estado de un paquete, en lenguaje del usuario. */
export const PACKAGE_STATUS_LABEL: Readonly<Record<PackageStatusCodeDto, string>> =
  ES.t.catalog.packageStatus;

/** Variante de insignia por estado de paquete. */
export const PACKAGE_STATUS_VARIANT: Record<
  PackageStatusCodeDto,
  "success" | "danger" | "neutral" | "warning" | "info"
> = {
  compatible: "success",
  incompatible: "danger",
  unverified: "warning",
  otherPlatform: "neutral",
  noPackage: "neutral",
  machineUnknown: "info",
  outOfManifestRange: "neutral",
};

/** Estado de un eje del veredicto (T1.4B), en lenguaje del usuario. */
export const AXIS_STATUS_LABEL: Readonly<Record<AxisStatusDto, string>> =
  ES.t.catalog.axisStatus;

/** Variante de insignia por estado de eje. */
export const AXIS_STATUS_VARIANT: Record<
  AxisStatusDto,
  "success" | "danger" | "warning"
> = {
  compatible: "success",
  incompatible: "danger",
  unverified: "warning",
};

/** Estado de una dependencia comprobada (T1.4C), en lenguaje del usuario. */
export const DEPENDENCY_STATUS_LABEL: Readonly<Record<DependencyStatusDto, string>> =
  ES.t.installations.dependencyStatus;

/** Variante de insignia por estado de dependencia. */
export const DEPENDENCY_STATUS_VARIANT: Record<
  DependencyStatusDto,
  "success" | "danger" | "neutral" | "warning"
> = {
  satisfied: "success",
  provisionable: "neutral",
  missing: "danger",
  unknown: "warning",
};

/** Tipo de requisito, en lenguaje del usuario. */
export const REQUIREMENT_KIND_LABEL: Readonly<Record<RequirementKindDto, string>> =
  ES.t.catalog.requirementKind;

/** Etiquetas legibles de los SO del catálogo cerrado y utilidades de
 *  hechos del sistema: viven en `./systemFacts` (se re-exportan arriba). */

/* ─────────────── Selección de la versión recomendada ─────────────── */

/** Núcleo numérico de una versión (`0.7.1` → `[0, 7, 1]`); `null` si no es
 *  analizable. El prefijo `v`/`V` se descarta (no forma parte de la versión). */
function versionCore(version: string): number[] | null {
  const trimmed = version.trim().replace(/^[vV]/, "");
  const corePart = trimmed.split("-")[0];
  if (corePart === "") return null;
  const core: number[] = [];
  for (const segment of corePart.split(".")) {
    if (!/^\d+$/.test(segment)) return null;
    core.push(Number(segment));
  }
  return core;
}

/** ¿La versión lleva sufijo de prerelease (`0.8.0-rc1`)? */
function hasPrerelease(version: string): boolean {
  const trimmed = version.trim().replace(/^[vV]/, "");
  const coreLength = trimmed.split("-")[0].length;
  return trimmed.length > coreLength && trimmed[coreLength] === "-";
}

/**
 * Compara dos versiones de release con precedencia estilo semver (espejo
 * del comportamiento del backend): núcleos NUMÉRICOS segmento a segmento
 * (`0.10.0` > `0.9.0`; jamás lexicográfica), y con núcleos iguales la
 * estable precede a la de prerelease. Versiones no analizables se tratan
 * como iguales (orden estable: no se afirma superioridad sobre lo
 * irreconocible).
 */
export function compareReleaseVersions(a: string, b: string): number {
  const aCore = versionCore(a);
  const bCore = versionCore(b);
  if (aCore === null || bCore === null) return 0;
  const length = Math.max(aCore.length, bCore.length);
  for (let index = 0; index < length; index += 1) {
    const left = aCore[index] ?? 0;
    const right = bCore[index] ?? 0;
    if (left !== right) return left < right ? -1 : 1;
  }
  const aPre = hasPrerelease(a);
  const bPre = hasPrerelease(b);
  if (aPre === bPre) return 0;
  return aPre ? -1 : 1;
}

/**
 * La release MÁS RECIENTE en rango del manifiesto con paquete recomendado
 * para este equipo (la que la frase de modo sencillo anuncia). `null` si no
 * hay ninguna: no se recomienda a ciegas ni por orden de catálogo (la
 * selección es por versión, numérica y determinista).
 */
export function newestRecommendedRelease(
  releases: readonly ReleaseCompatibilityDto[],
): ReleaseCompatibilityDto | null {
  return newestRelease(releases, (release) => release.recommended !== null);
}

/** T6 (1c) — La versión más nueva que el usuario puede instalar «de todos
 *  modos» aunque su tarjeta gráfica no llegue (`null` = ninguna). */
export function newestInstallableAnyway(
  releases: readonly ReleaseCompatibilityDto[],
): ReleaseCompatibilityDto | null {
  return newestRelease(releases, (release) => release.installableAnyway !== null);
}

function newestRelease(
  releases: readonly ReleaseCompatibilityDto[],
  accepts: (release: ReleaseCompatibilityDto) => boolean,
): ReleaseCompatibilityDto | null {
  let newest: ReleaseCompatibilityDto | null = null;
  for (const release of releases) {
    if (!release.inRange || release.version === null || !accepts(release)) {
      continue;
    }
    if (
      newest === null ||
      newest.version === null ||
      compareReleaseVersions(release.version, newest.version) > 0
    ) {
      newest = release;
    }
  }
  return newest;
}

/**
 * Frase de modo SENCILLO para la versión recomendada: una sola frase, sin
 * jerga (nada de «manifiesto», «acelerador», «compute capability»,
 * «runtime», identificadores de requisito) y sin listas. El detalle completo
 * (hechos del equipo, requisitos, versiones) vive SOLO en modo avanzado.
 *
 * Honestidad (espejo de Rust): los dos ejes del veredicto se dicen en
 * lenguaje llano —hardware («tu equipo es compatible» / «aún no podemos
 * comprobar tu tarjeta gráfica») y dependencias (T1.4C: «la app preparará
 * N componentes al instalar» / «falta X»)—. Lo que no se puede comprobar se
 * declara, nunca se afirma como funcionará.
 *
 * Las oraciones se unen CON ESPACIO entre ellas (T1.5A: la concatenación
 * directa producía «…en tu equipo.Al instalarlo…» — defecto «equipo.Al»—).
 */
function joinSentences(sentences: string[]): string {
  return sentences.filter((sentence) => sentence !== "").join(" ");
}

export function simpleRecommendationSentence(
  compatibility: CompatibilityOverviewDto,
  engineName: string,
  i18n: I18n = ES,
): string {
  const t = i18n.t.catalog.simple;
  const newest = newestRecommendedRelease(compatibility.releases);
  if (newest === null || newest.version === null) {
    return t.noVersion;
  }
  const subject = engineName === "" ? t.theVersion(newest.version) : engineName;
  // Componentes que la app preparará al instalar (dependencias del paquete
  // NO instalado: provisionables). Lo que falta por resolver (missing) o no
  // se pudo comprobar (unknown) cuenta como pendiente de decir.
  const prepared = compatibility.dependencies.filter(
    (dependency) => dependency.status === "provisionable",
  ).length;
  const missingLabels = compatibility.dependencies
    .filter((dependency) => dependency.status === "missing")
    .map((dependency) => uiText(dependency.simpleLabel, i18n));
  const unknownCount = compatibility.dependencies.filter(
    (dependency) => dependency.status === "unknown",
  ).length;
  const preparedClause = prepared === 0 ? "" : t.prepared(prepared);
  // Lo que falta por resolver (missing) o no se pudo comprobar (unknown):
  // se dice, sin afirmar lo no verificado.
  const missingClause = missingLabels.length === 0 ? "" : t.missing(missingLabels);
  const unknownClause = unknownCount === 0 ? "" : t.unknown(unknownCount);
  // La evaluación del asset recomendado lleva los ejes del veredicto (misma
  // plataforma). Si faltan (forma defensiva), la frase no afirma ejes.
  const evaluation = newest.assets.find(
    (asset) => asset.assetName === newest.recommended?.assetName,
  );
  switch (newest.recommended?.status) {
    case "compatible":
      return joinSentences([
        t.willWork(subject),
        preparedClause,
        missingClause,
        unknownClause,
      ]);
    case "unverified": {
      const hardwareOk =
        evaluation?.hardware?.status === "compatible" &&
        evaluation?.dependencies?.status !== "incompatible";
      if (hardwareOk) {
        // Hardware verificado y cumplido; lo pendiente son componentes.
        return joinSentences([
          t.compatibleWith(subject),
          preparedClause,
          missingClause,
          unknownClause,
        ]);
      }
      return joinSentences([
        t.cannotCheckGpu,
        missingClause,
        unknownClause,
      ]);
    }
    default:
      // Estados que el evaluador no emite como recomendado (defensivo: la
      // frase jamás afirma más de lo declarado).
      return t.noMore;
  }
}
