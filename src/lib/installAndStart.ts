/**
 * «Instalar y empezar» (T2, fase 4): piezas PURAS del recorrido de un
 * botón —pasos, decisión sobre el motor y frases de progreso—. El
 * secuenciador (`features/start/useInstallAndStart.ts`) las usa; aquí no
 * hay IPC ni estado.
 *
 * Cada paso COMPRUEBA antes de actuar (motor ya instalado y listo → se
 * salta; modelo ya descargado → se salta; perfil equivalente → se
 * reutiliza), así que «Reintentar» o «Continuar» nunca repite lo hecho.
 */

import type { CandidateDto } from "./recommender";
import { formatDownloadGb } from "./recommender";
import type { EngineInstallationDto } from "./engineInstallations";
import { primaryInstallation } from "./engineOverview";
import type { InstallProgressDto, PrepareProgressDto } from "./engineInstaller";
import type { BasaltDownloadProgressDto } from "./basaltModels";
import type { StrataDownloadProgressDto } from "./strataModels";
import {
  formatStrataProgress,
  formatStrataRemaining,
  formatStrataSpeed,
} from "./strataGuided";
import { ES, type I18n, type Language } from "../i18n";
import { formatInteger } from "../i18n/format";
import { formatDecimal } from "./format";

/* ─────────────── Pasos ─────────────── */

export type StepId = "engine" | "model" | "configure" | "start";

export const STEP_ORDER: readonly StepId[] = ["engine", "model", "configure", "start"];

/** `skipped` = ya estaba hecho (comprobado, no repetido). */
export type StepStatus = "pending" | "running" | "done" | "skipped" | "failed";

export interface StepView {
  id: StepId;
  title: string;
  status: StepStatus;
  /** Frase de progreso o de resultado (llana); `null` = nada que decir. */
  detail: string | null;
}

/** Tamaño de la descarga. Con archivos adicionales se desglosa: la cifra del
 *  modelo es la misma que enseña su progreso. */
export function downloadSizeText(candidate: CandidateDto, i18n: I18n = ES): string {
  const { downloadBytes, extraDownloadBytes } = candidate;
  if (downloadBytes === null || extraDownloadBytes === null || extraDownloadBytes === 0) {
    return formatDownloadGb(downloadBytes, i18n);
  }
  return i18n.t.start.downloadSizes(
    formatDownloadGb(downloadBytes - extraDownloadBytes, i18n),
    formatDownloadGb(extraDownloadBytes, i18n),
  );
}

/** Títulos llanos de los pasos para un candidato. */
export function stepTitle(id: StepId, candidate: CandidateDto, i18n: I18n = ES): string {
  const t = i18n.t.start;
  switch (id) {
    case "engine":
      return candidate.engineInstalled
        ? t.stepCheck(candidate.engineName)
        : t.stepInstall(candidate.engineName);
    case "model":
      if (!candidate.present) {
        return t.stepDownload(candidate.modelName, downloadSizeText(candidate, i18n));
      }
      // El modelo está; lo que le hace ver las imágenes, puede que no (T16).
      return candidate.action.kind === "ggufModel" && candidate.action.visionPackId !== null
        ? t.stepDownload(
            i18n.t.downloads.visionName(candidate.modelName),
            formatDownloadGb(candidate.extraDownloadBytes, i18n),
          )
        : t.stepUse(candidate.modelName);
    case "configure":
      return t.stepConfigure;
    case "start":
      return t.stepStart;
  }
}

export function initialSteps(candidate: CandidateDto, i18n: I18n = ES): StepView[] {
  return STEP_ORDER.map((id) => ({
    id,
    title: stepTitle(id, candidate, i18n),
    status: "pending",
    detail: null,
  }));
}

/** Índice del primer paso que hay que (re)hacer: el fallido, o el primero
 *  sin terminar. `null` = todo hecho. */
export function resumeIndex(steps: readonly StepView[]): number | null {
  const failed = steps.findIndex((step) => step.status === "failed");
  if (failed >= 0) return failed;
  const pending = steps.findIndex(
    (step) => step.status === "pending" || step.status === "running",
  );
  return pending >= 0 ? pending : null;
}

/* ─────────────── Decisión sobre el motor ─────────────── */

export type EngineDecision =
  | { kind: "use"; installation: EngineInstallationDto }
  | { kind: "prepare"; installation: EngineInstallationDto }
  | { kind: "install"; version: string }
  | { kind: "blocked"; reason: string };

export interface EngineDecisionInput {
  engineName: string;
  /** Instalación de la app con su ejecutable presente (la de versión más
   *  alta); `null` = ninguna. */
  installation: EngineInstallationDto | null;
  /** ¿Sus componentes están listos? `null` = no se pudo comprobar. */
  dependenciesReady: boolean | null;
  /** Versión recomendada para este equipo; `null` = sin dato. */
  recommendedVersion: string | null;
}

/**
 * Qué hacer con el motor. Solo cuentan las instalaciones hechas por la app
 * (como en «Configurar y arrancar» del modo Sencillo). Sin comprobación de
 * componentes no se afirma que falte preparar (se usa tal cual; el arranque
 * lo revalida).
 */
export function decideEngine(input: EngineDecisionInput, i18n: I18n = ES): EngineDecision {
  if (input.installation !== null) {
    return input.dependenciesReady === false
      ? { kind: "prepare", installation: input.installation }
      : { kind: "use", installation: input.installation };
  }
  if (input.recommendedVersion === null) {
    return {
      kind: "blocked",
      reason: i18n.t.start.blockedVersion(input.engineName),
    };
  }
  return { kind: "install", version: input.recommendedVersion };
}

/** La instalación de la app de un motor con la versión más alta. */
export function appInstallationOf(
  installations: readonly EngineInstallationDto[],
  engineId: string,
): EngineInstallationDto | null {
  return primaryInstallation(
    installations.filter(
      (installation) =>
        installation.engineId === engineId &&
        installation.source === "appInstallation" &&
        installation.verification === "exeExists",
    ),
  );
}

/* ─────────────── Qué hace el motor mientras «descarga» ─────────────── */

/** Lo que se dice en una palabra de una descarga en curso. */
export type DownloadStage = "downloading" | "installing" | "configuring";

/** El instalador de Strata hace más que descargar: lo dice su fase. */
export function strataStage(progress: StrataDownloadProgressDto | null): DownloadStage {
  switch (progress?.phase) {
    case "installing":
    case "verifying":
      return "installing";
    case "preparing":
    case "configuring":
      return "configuring";
    default:
      return "downloading";
  }
}

export function basaltStage(progress: BasaltDownloadProgressDto | null): DownloadStage {
  return progress?.phase === "finalStretch" || progress?.phase === "done"
    ? "installing"
    : "downloading";
}

/* ─────────────── Frases de progreso (llanas) ─────────────── */

/** Lo descargado y el total, en la misma unidad. Un motor para equipos sin tarjeta ocupa pocos MB: en
 *  GB no se vería avanzar. */
function sizes(done: number, total: number, language: Language): [string, string] {
  const size =
    total < 1_000_000_000
      ? (bytes: number) => `${formatInteger(Math.round(bytes / 1_000_000), language)} MB`
      : (bytes: number) => `${formatDecimal(bytes / 1_000_000_000, 1, language)} GB`;
  return [size(done), size(total)];
}

export function installProgressLine(progress: InstallProgressDto | null, i18n: I18n = ES): string {
  const t = i18n.t.start;
  if (progress === null) return t.progressStarting;
  switch (progress.phase) {
    case "downloading":
      return progress.receivedBytes !== null && progress.totalBytes !== null
        ? t.downloadingEngine(...sizes(progress.receivedBytes, progress.totalBytes, i18n.language))
        : t.downloadingEngineNoSize;
    case "verifying":
      return t.verifyingDownload;
    case "extracting":
      return t.extracting;
    case "creatingEnvironment":
    case "installingPackages":
    case "verifyingEnvironment":
      return progress.packagesCollected !== null && progress.packagesTotal !== null
        ? t.components(progress.packagesCollected, progress.packagesTotal)
        : t.componentsNoCount;
  }
}

export function prepareProgressLine(progress: PrepareProgressDto | null, i18n: I18n = ES): string {
  const t = i18n.t.start;
  if (progress === null) return t.componentsNoCount;
  return progress.packagesCollected !== null && progress.packagesTotal !== null
    ? t.components(progress.packagesCollected, progress.packagesTotal)
    : t.componentsNoCount;
}

/** Velocidad y tiempo restante: ESTIMACIONES (se dice). */
function speedTail(bytesPerSecond: number, remainingMs: number | null, i18n: I18n): string {
  if (bytesPerSecond <= 0) return "";
  const speed = ` · ${formatStrataSpeed(bytesPerSecond, i18n.language)}`;
  return remainingMs === null
    ? speed
    : `${speed}${i18n.t.start.remaining(formatStrataRemaining(remainingMs))}`;
}

export function basaltProgressLine(
  progress: BasaltDownloadProgressDto | null,
  i18n: I18n = ES,
): string {
  const t = i18n.t.start;
  if (progress === null) return t.downloadStarting;
  const label = t.basaltPhase[progress.phase];
  if (progress.phase === "downloading" || progress.phase === "verifyingPartial") {
    const remaining = progress.etaSeconds === null ? null : progress.etaSeconds * 1000;
    return `${label}: ${t.progressOf(
      ...sizes(progress.doneBytes, progress.totalBytes, i18n.language),
    )}${
      progress.phase === "downloading" ? speedTail(progress.speedBytesPerSec, remaining, i18n) : ""
    }`;
  }
  return `${label}…`;
}

export function strataProgressLine(
  progress: StrataDownloadProgressDto | null,
  i18n: I18n = ES,
): string {
  const t = i18n.t.start;
  if (progress === null) return t.downloadStarting;
  // Modelos en varios archivos: los bytes son los de la parte en curso.
  const part = /-(\d+)-of-(\d+)\.|\(part (\d+) of (\d+)\)/i.exec(progress.label);
  const phase = t.strataPhase[progress.phase];
  const label =
    part === null ? phase : t.filePart(phase, Number(part[1] ?? part[3]), Number(part[2] ?? part[4]));
  if (progress.totalBytes > 0 || progress.doneBytes > 0) {
    return `${label}: ${formatStrataProgress(progress.doneBytes, progress.totalBytes, i18n)}`;
  }
  const activity = strataDiskActivity(progress, i18n);
  return activity === null ? `${label}…` : `${label}… · ${activity}`;
}

/** Los pasos que no bajan nada pueden escribir muchos GB en el disco sin dar
 *  cifras: su velocidad MEDIDA dice que no se han parado. Es para pasos sin
 *  bytes propios. `null` = sin actividad apreciable. */
export function strataDiskActivity(
  progress: StrataDownloadProgressDto,
  i18n: I18n = ES,
): string | null {
  const speed = progress.writeSpeedBytesPerSec;
  if (strataStage(progress) === "downloading" || speed < 1_000_000) return null;
  return i18n.t.start.diskActivity(formatStrataSpeed(speed, i18n.language));
}
