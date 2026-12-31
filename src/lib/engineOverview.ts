/**
 * Engine Studio: estado llano de cada motor a partir de datos
 * reales (instalaciones detectadas, comprobación de dependencias y
 * evaluación de compatibilidad del catálogo conservado). Funciones puras:
 * la interfaz solo las muestra.
 */

import type { EngineInstallationDto } from "./engineInstallations";
import type { UiTextDto } from "./uiText";
import type { DependencyCheckResultDto } from "./engineCompatibility";
import { ES, type I18n } from "../i18n";
import {
  compareReleaseVersions,
  newestRecommendedRelease,
  type CompatibilityOverviewDto,
  type InstallationDependencyReportDto,
  type RequirementKindDto,
} from "./engineCompatibility";

/** Estado llano de un motor. */
export type EngineRowState = "ready" | "needsPrepare" | "notInstalled" | "updateAvailable";

export const ENGINE_ROW_STATE_LABEL: Readonly<Record<EngineRowState, string>> = ES.t.engines.rowState;

/** Una versión nueva es información, no un error: color informativo (el
 *  acento de la app es rojo y se leía como fallo). */
export const ENGINE_ROW_STATE_VARIANT: Record<EngineRowState, "success" | "warning" | "neutral" | "info"> = {
  ready: "success",
  needsPrepare: "warning",
  notInstalled: "neutral",
  updateAvailable: "info",
};

/** Requisitos del equipo con frase llana propia (`t.engines.unmet`). */
const UNMET_REQUIREMENT_KINDS: readonly RequirementKindDto[] = [
  "osVersion",
  "cpuExtension",
  "memoryMinimum",
  "diskMinimum",
];

/** Motivo de incompatibilidad, sin idioma: la frase la pone
 *  [`incompatibilityText`] (T3b, fase 4a-2). */
export type EngineIncompatibility =
  | { kind: "requirements"; kinds: RequirementKindDto[] }
  | { kind: "needsNvidia" }
  | { kind: "unsupportedGpu"; names: string[] };

/** Frase llana del motivo de incompatibilidad, en el idioma dado. */
export function incompatibilityText(reason: EngineIncompatibility, i18n: I18n = ES): string {
  const t = i18n.t.engines;
  switch (reason.kind) {
    case "requirements":
      return reason.kinds.map((kind) => t.unmet[kind] ?? kind).join("; ");
    case "needsNvidia":
      return t.needsNvidia;
    case "unsupportedGpu":
      return reason.names.length > 0 ? t.unsupportedGpuNamed(reason.names.join(", ")) : t.unsupportedGpu;
  }
}

/**
 * Motivo llano por el que un motor NO es compatible con este equipo, o
 * `null` si no hay evidencia de incompatibilidad (compatible, o sin
 * verificar: entonces no se afirma nada).
 *
 * Se deriva SOLO de la evaluación existente: hace falta que ninguna versión
 * en rango tenga paquete recomendado y que algún paquete de este equipo
 * tenga el eje de hardware `incompatible`. El motivo sale de los requisitos
 * del equipo que no se cumplen (`notMet`); si ninguno lo explica, el eje de
 * hardware solo puede deberse a la tarjeta gráfica (único requisito de
 * hardware del paquete fuera de la lista de requisitos), y se nombra con lo
 * que el sondeo del equipo detectó.
 */
export function engineIncompatibilityReason(
  overview: CompatibilityOverviewDto,
  i18n: I18n = ES,
): string | null {
  const reason = engineIncompatibility(overview);
  return reason === null ? null : incompatibilityText(reason, i18n);
}

/** Motivo estructurado de [`engineIncompatibilityReason`]. */
export function engineIncompatibility(overview: CompatibilityOverviewDto): EngineIncompatibility | null {
  if (newestRecommendedRelease(overview.releases) !== null) return null;
  // Si a algún paquete solo le falta un componente, el equipo sí sirve: qué
  // instalar lo dice `missingComponentGuidance`.
  const onlyComponents = overview.releases.some(
    (release) =>
      release.inRange &&
      release.assets.some(
        (asset) =>
          asset.hardware !== null &&
          asset.hardware.status !== "incompatible" &&
          asset.dependencies?.status === "incompatible",
      ),
  );
  if (onlyComponents) return null;
  const hardwareIncompatible = overview.releases.some(
    (release) =>
      release.inRange &&
      release.assets.some((asset) => asset.hardware?.status === "incompatible"),
  );
  if (!hardwareIncompatible) return null;

  const kinds: RequirementKindDto[] = [];
  for (const requirement of overview.requirements) {
    if (requirement.status !== "notMet") continue;
    if (UNMET_REQUIREMENT_KINDS.includes(requirement.kind) && !kinds.includes(requirement.kind)) {
      kinds.push(requirement.kind);
    }
  }
  if (kinds.length > 0) return { kind: "requirements", kinds };

  const nvidia = overview.facts.gpus.filter((gpu) => gpu.vendor === "nvidia");
  if (nvidia.length === 0) {
    return overview.facts.nvidiaDetectionConclusive ? { kind: "needsNvidia" } : null;
  }
  const names = nvidia
    .map((gpu) => gpu.name)
    .filter((name): name is string => name !== null);
  return { kind: "unsupportedGpu", names };
}

/** Qué debe instalar el usuario cuando falta algo que la app no pone: la
 *  orientación del primer componente que falta (`null` = nada). */
export function missingComponentGuidance(
  checks: readonly DependencyCheckResultDto[],
): UiTextDto | null {
  return (
    checks.find((check) => check.status === "missing" && check.guidance !== null)?.guidance ?? null
  );
}

/** Instalación representativa de un motor: la hecha por la app con la
 *  versión más alta; si no hay, la primera detectada. */
export function primaryInstallation(
  installations: readonly EngineInstallationDto[],
): EngineInstallationDto | null {
  const appMade = installations.filter((installation) => installation.source === "appInstallation");
  const pool = appMade.length > 0 ? appMade : installations;
  let best: EngineInstallationDto | null = null;
  for (const installation of pool) {
    if (
      best === null ||
      (installation.version !== null &&
        (best.version === null || compareReleaseVersions(installation.version, best.version) > 0))
    ) {
      best = installation;
    }
  }
  return best;
}

export interface EngineRowInput {
  installation: EngineInstallationDto | null;
  /** Comprobación de dependencias de esa instalación; `null` = sin datos. */
  dependencies: InstallationDependencyReportDto | null;
  /** Versión recomendada para este equipo; `null` = ninguna o sin datos. */
  recommendedVersion: string | null;
  /** Versiones ya instaladas por la app (no se ofrece reinstalarlas). */
  appInstalledVersions: readonly string[];
}

/** Estado llano de un motor (sin afirmar lo que no se sabe: sin datos de
 *  dependencias, una instalación no se declara «Falta preparar»). */
export function engineRowState(input: EngineRowInput): EngineRowState {
  const { installation, dependencies, recommendedVersion, appInstalledVersions } = input;
  if (installation === null) return "notInstalled";
  if (dependencies !== null && !dependencies.ready) return "needsPrepare";
  if (
    recommendedVersion !== null &&
    installation.version !== null &&
    !appInstalledVersions.includes(recommendedVersion) &&
    compareReleaseVersions(recommendedVersion, installation.version) > 0
  ) {
    return "updateAvailable";
  }
  return "ready";
}
