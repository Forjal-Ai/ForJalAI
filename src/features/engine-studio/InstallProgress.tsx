/**
 * Instalación de un motor en curso y su resultado: las mismas piezas para la
 * pestaña «Resumen» del motor y para la tabla de «Versiones» (la instalación es una
 * sola: la lleva `useEngineOffers`).
 */

import { CircleAlert } from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { ES, type I18n } from "../../i18n";
import { formatCatalogSize } from "../../lib/engineCatalog";
import { errorText } from "../../lib/contractError";
import { uiText } from "../../lib/uiText";
import { usePreferences } from "../../lib/preferences";
import {
  simpleInstallFailureSentence,
  simplePrepareFailurePhrase,
  type InstallPhaseDto,
  type InstallProgressDto,
  type PreparationOutcomeDto,
  type PrepareProgressDto,
} from "../../lib/engineInstaller";
import type { InstallJobView } from "./hooks/useEngineInstall";
import type { PrepareJobView } from "./hooks/useEnginePrepare";
import type { EngineOffersState } from "./useEngineOffers";

/* ── Progreso de la instalación en curso (T1.5A, corrección) ── */

const MIB = 1024 * 1024;

/** «Descargando… 45 de 76 MB»: SOLO bytes reales del transporte del
 *  backend (MiB redondeados). Sin bytes reportados todavía:
 *  «Descargando…» (jamás se inventa una cifra). */
function downloadLabel(progress: InstallProgressDto | null, i18n: I18n = ES): string {
  if (
    progress === null ||
    progress.receivedBytes === null ||
    progress.totalBytes === null
  ) {
    return i18n.t.catalog.downloading;
  }
  const received = Math.max(0, Math.round(progress.receivedBytes / MIB));
  const total = Math.max(1, Math.round(progress.totalBytes / MIB));
  return i18n.t.catalog.downloadingMb(received, total);
}

/** Etiqueta de una fase de la instalación/preparación en curso (modo
 *  sencillo: comprensible, sin jerga). T1.5B: las fases de preparación del
 *  entorno Python usan el lenguaje de T1.4C («el entorno Python del motor»,
 *  «las bibliotecas Python del motor»), nunca «venv», «pip» ni «dist-info».
 *  En la fase de paquetes, el conteo «X de Y» SOLO con los números REALES de
 *  la salida de pip (sin conteo contable: solo la fase, nunca se inventa). */
function installPhaseLabel(
  phase: InstallPhaseDto,
  progress: InstallProgressDto | null,
  i18n: I18n = ES,
): string {
  const phases = i18n.t.installations.phase;
  switch (phase) {
    case "extracting":
      return i18n.t.catalog.extracting;
    case "verifying":
      return i18n.t.catalog.verifying;
    case "creatingEnvironment":
      return phases.creatingEnvironment;
    case "installingPackages": {
      const collected = progress?.packagesCollected;
      const total = progress?.packagesTotal;
      const count =
        collected !== null &&
        collected !== undefined &&
        total !== null &&
        total !== undefined &&
        total > 0
          ? phases.packagesCount(collected, total)
          : "";
      return phases.installingPackages(count);
    }
    case "verifyingEnvironment":
      return phases.verifyingEnvironment;
    case "downloading":
    default:
      return downloadLabel(progress, i18n);
  }
}

/** Frase sencilla del resultado de la preparación (modo SENCILLO, tras una
 *  instalación completada): qué estado queda la instalación. La preparación
 *  es fase más de la MISMA operación (T1.5B); la instalación SIEMPRE existe. */
function preparationSimpleSentence(outcome: PreparationOutcomeDto, i18n: I18n = ES): string {
  const t = i18n.t.catalog;
  switch (outcome.status) {
    case "ready":
      return t.prepReady;
    case "prepared":
      return t.prepPending(outcome.report.dependencies.pendingCount);
    case "failed":
      return t.prepFailed(simplePrepareFailurePhrase(outcome.code, i18n));
    case "cancelled":
      return t.prepCancelled;
  }
}

/** T1.7B-1 (punto 1b): los textos del catálogo dependen del MOTOR. Basalt
 *  prepara el entorno Python del equipo (Python del equipo + pip bajo
 *  control de la app); Strata usa su runtime propio (`strata update`: el
 *  paquete trae su intérprete; no se ejecuta el Python del equipo). */
export function isStrataEngine(engineId: string | null | undefined): boolean {
  return engineId === "strata";
}

/** Detalle avanzado del resultado de la preparación (hechos verificados).
 *  HONESTIDAD: la instalación en sí (descarga + extracción) no ejecuta nada,
 *  pero la preparación SÍ ejecuta programas bajo control de la app (Job
 *  Object kill-on-close, sin shell). El detalle declara SOLO datos reales
 *  del informe: conteo de paquetes de la salida de pip (si lo hubo), texto
 *  declarado de la comprobación de espacio y —en el fallo— su código
 *  estable con la salida acotada de la ejecución. T1.7B-1 (punto 1b): el
 *  texto de QUÉ se ejecutó depende del motor (Basalt: Python del equipo +
 *  pip; Strata: su runtime propio). */
function preparationAdvancedDetail(
  outcome: PreparationOutcomeDto | null,
  engineId: string | null,
  i18n: I18n = ES,
): string {
  const t = i18n.t.catalog;
  if (outcome === null) {
    return t.advNoPrep;
  }
  switch (outcome.status) {
    case "ready":
    case "prepared": {
      const report = outcome.report;
      const parts = [
        t.advVerified,
        isStrataEngine(engineId) ? t.advStrataRuntime : t.advBasaltPython,
      ];
      if (report.packagesCollected !== null && report.packagesTotal !== null) {
        parts.push(t.advPackages(report.packagesCollected, report.packagesTotal));
      }
      if (report.spaceCheck !== null) {
        parts.push(uiText(report.spaceCheck, i18n));
      }
      parts.push(t.advWillAppear);
      return parts.join(" ");
    }
    case "failed":
      return t.advFailed(outcome.code, uiText(outcome.message, i18n));
    case "cancelled":
      return t.advCancelled;
  }
}

/** Celda de la instalación en curso: texto de fase con datos REALES
 *  (bytes durante la descarga; fase en el resto) + medidor de bytes +
 *  botón «Cancelar» (cancelación colaborativa del backend). */
export function InstallProgressCell({
  job,
  onCancel,
}: {
  readonly job: InstallJobView;
  readonly onCancel: () => void;
}) {
  const i18n = useI18n();
  const progress = job.progress;
  const phase = progress?.phase ?? "downloading";
  const label = installPhaseLabel(phase, progress, i18n);
  // Medidor SOLO con bytes reales (descarga); las otras fases son texto.
  const meter =
    phase === "downloading" &&
    progress !== null &&
    progress.receivedBytes !== null &&
    progress.totalBytes !== null &&
    progress.totalBytes > 0
      ? {
          value: Math.min(progress.receivedBytes, progress.totalBytes),
          max: progress.totalBytes,
        }
      : null;
  return (
    <span className="law-engine__install-progress">
      <span className="law-engine__install-progress-text" role="status" aria-live="polite">
        {label}
      </span>
      {meter !== null && (
        <progress
          className="law-engine__install-meter"
          value={meter.value}
          max={meter.max}
          aria-label={i18n.t.catalog.bytesDownloaded}
        />
      )}
      <Button variant="secondary" size="sm" onClick={onCancel}>
        {i18n.t.common.cancel}
      </Button>
    </span>
  );
}

/** Etiqueta de una fase de la preparación del entorno Python (modo
 *  sencillo: comprensible, sin jerga —nunca «venv», «pip» ni «dist-info»—).
 *  T1.5B: los nombres de fase son los mismos que en la instalación (convención
 *  única) y el conteo REAL «X de Y» de la salida de pip se añade SOLO cuando
 *  es contable (nunca se inventa: sin conteo, solo la fase).
 *  T1.7A: `updatingEngine` es la fase del segundo motor (Strata): su
 *  preparación ejecuta el comando documentado del propio paquete; la frase
 *  sigue siendo llana (nada de «Terminal», «feed» ni «SHA»). */
function preparePhaseLabel(progress: PrepareProgressDto | null, i18n: I18n = ES): string {
  const t = i18n.t.installations.phase;
  if (progress === null) return t.preparing;
  switch (progress.phase) {
    case "creatingEnvironment":
      return t.creatingEnvironment;
    case "installingPackages": {
      const collected = progress.packagesCollected;
      const total = progress.packagesTotal;
      const count =
        collected !== null &&
        collected !== undefined &&
        total !== null &&
        total !== undefined &&
        total > 0
          ? t.packagesCount(collected, total)
          : "";
      return t.installingPackages(count);
    }
    case "verifyingEnvironment":
      return t.verifyingEnvironment;
    case "updatingEngine":
      return t.updatingEngine;
  }
}

/** Preparación en curso: fase y «Cancelar». */
export function PrepareProgress({ job, onCancel }: { job: PrepareJobView; onCancel: () => void }) {
  const i18n = useI18n();
  return (
    <span className="law-engine__install-progress">
      <span className="law-engine__install-progress-text" role="status" aria-live="polite">
        {preparePhaseLabel(job.progress, i18n)}
      </span>
      <Button variant="secondary" size="sm" onClick={onCancel}>
        {i18n.t.common.cancel}
      </Button>
    </span>
  );
}

/** Resultado de la última instalación. Sencillo: en qué estado queda.
 *  Avanzado: además, los hechos verificados (SHA-256, qué se ejecutó) y, en
 *  un fallo, el mensaje técnico con su código. Cancelar no es un fallo. */
export function InstallOutcome({ offers }: { offers: EngineOffersState }) {
  const i18n = useI18n();
  const t = i18n.t.engines;
  const advanced = usePreferences().userMode === "advanced";
  const { installReport, installError, installCancelled, attemptedEngineId } = offers;
  return (
    <>
      {installReport !== null && (
        <p className="law-engine__hint" role="status">
          {t.installed(offers.displayName(installReport.engineId), installReport.version)}
          {installReport.preparation !== null &&
            preparationSimpleSentence(installReport.preparation, i18n)}
          {advanced && (
            <span className="law-engine__warning-detail">
              {preparationAdvancedDetail(installReport.preparation, installReport.engineId, i18n)}{" "}
              {installReport.installationId} · {installReport.assetName} ·{" "}
              {formatCatalogSize(installReport.sizeBytes, i18n)} · {installReport.digest}
            </span>
          )}
        </p>
      )}
      {installError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          <span>
            {simpleInstallFailureSentence(
              installError.code,
              attemptedEngineId === null ? "" : offers.displayName(attemptedEngineId),
              offers.installErrorVersion,
              i18n,
            )}
            {advanced && (
              <span className="law-engine__warning-detail">
                {errorText(installError, i18n)} · {installError.code}
              </span>
            )}
          </span>
        </p>
      )}
      {installCancelled && (
        <p className="law-engine__hint" role="status">
          {i18n.t.catalog.installCancelled}
        </p>
      )}
    </>
  );
}
