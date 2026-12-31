/**
 * Asistente — paso 2 (Strata): confirmación EXPLÍCITA de descarga (tamaño +
 * carpeta destino + tarjetas), progreso VISIBLE medido por el backend,
 * cancelación, error y aviso de fin.
 */

import { CircleAlert, Info, Square } from "lucide-react";
import { Button } from "../../../../components";
import { formatTokens } from "../../../../lib/engine";
import {
  STRATA_DEFAULT_CONTEXT_TOKENS,
  formatStrataGb,
  formatStrataProgress,
  formatStrataRemaining,
  formatStrataSpeed,
  strataDownloadErrorSimpleMessage,
  strataDownloadProvenance,
  strataSilenceNotice,
  strataWaitingDetail,
  type StrataCardsOverride,
} from "../../../../lib/strataGuided";
import { strataDiskActivity, strataStage } from "../../../../lib/installAndStart";
import { uiText } from "../../../../lib/uiText";
import type { StrataDownload } from "./useStrataDownload";
import { useI18n } from "../../../../i18n/I18nProvider";
import { errorText } from "../../../../lib/contractError";

export interface StrataDownloadPanelProps {
  simple: boolean;
  download: StrataDownload;
  /** Carpeta de datos de Strata (destino de la descarga); `null` = no legible. */
  dataFolderPath: string | null;
  cardsOverride: StrataCardsOverride;
  setCardsOverride: (next: StrataCardsOverride) => void;
}

export function StrataDownloadPanel({
  simple,
  download,
  dataFolderPath,
  cardsOverride,
  setCardsOverride,
}: StrataDownloadPanelProps) {
  const {
    downloadConfirm,
    downloading,
    downloadProgress,
    downloadRecovering,
    downloadError,
    downloadNotice,
    cancellingDownload,
    heading,
    verifying,
    speedBytes,
    remainingMs,
    silenceMs,
    silent,
  } = download;
  const i18n = useI18n();
  const t = i18n.t.guided;
  // Los pasos del instalador que no bajan nada no tienen cifras que enseñar.
  const hasBytes =
    downloadProgress !== null && (downloadProgress.totalBytes > 0 || downloadProgress.doneBytes > 0);

  return (
    <>
      {/* Confirmación EXPLÍCITA de descarga: tamaño + carpeta destino. */}
      {downloadConfirm !== null && (
        <div className="law-guided__download" role="group" aria-label={t.downloadConfirmLabel}>
          <p>
            <strong>{t.downloadQuestion(downloadConfirm.label)}</strong> {t.downloadExplanation}
          </p>
          <ul className="law-guided__simple">
            <li>
              {t.downloadSize(formatStrataGb(downloadConfirm.fit.downloadTotalGb, i18n))}
              {downloadConfirm.extraDownloadGb !== null && (
                <small>
                  {" "}
                  {t.downloadExtras(formatStrataGb(downloadConfirm.extraDownloadGb, i18n))}
                </small>
              )}
            </li>
            <li>{t.downloadFolder(dataFolderPath ?? t.notReadable)}</li>
            <li>{t.downloadContext(formatTokens(STRATA_DEFAULT_CONTEXT_TOKENS, i18n))}</li>
            <li>
              {t.cards}{" "}
              {simple || downloadConfirm.cardPlan.gpuIndex === null ? (
                uiText(downloadConfirm.cardPlan.reason, i18n)
              ) : (
                <>
                  <label className="law-guided__option">
                    <input
                      type="radio"
                      name="strata-download-cards"
                      checked={
                        (cardsOverride ??
                          (downloadConfirm.cardPlan.mode === "single" ? "single" : "all")) ===
                        "single"
                      }
                      onChange={() => setCardsOverride("single")}
                    />
                    <span>
                      {t.oneCard}
                      {downloadConfirm.cardPlan.gpuName !== null
                        ? ` (${downloadConfirm.cardPlan.gpuName})`
                        : ""}{" "}
                      <small>{t.mainCard}</small>
                    </span>
                  </label>
                  <label className="law-guided__option">
                    <input
                      type="radio"
                      name="strata-download-cards"
                      checked={
                        (cardsOverride ??
                          (downloadConfirm.cardPlan.mode === "single" ? "single" : "all")) ===
                        "all"
                      }
                      onChange={() => setCardsOverride("all")}
                    />
                    <span>
                      {t.allCards} <small>{t.installerSplits}</small>
                    </span>
                  </label>
                  <div className="law-engine__hint">{uiText(downloadConfirm.cardPlan.reason, i18n)}</div>
                </>
              )}
            </li>
          </ul>
          <div className="law-guided__buttons">
            <Button
              variant="primary"
              size="sm"
              disabled={downloading}
              onClick={() => void download.startDownload()}
            >
              {t.downloadButton}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              disabled={downloading}
              onClick={() => download.setDownloadConfirm(null)}
            >
              {t.cancel}
            </Button>
          </div>
        </div>
      )}

      {/* Progreso VISIBLE: cabecera llana + estado del medidor del backend
          (actividad normal, tramo final lento, comprobación, espera al
          servidor —derivados de datos REALES—), barra que se MUEVE aunque el
          instalador reporte poco (el backend mide la E/S del job de la
          descarga cada segundo) + velocidad y tiempo restante (estimaciones
          de la media móvil del backend) + silencio SOLO sin actividad
          medida + cancelación. Nunca se inventa una cifra: sin bytes
          reportados se DECLARA. */}
      {downloading && (
        <div className="law-guided__download" role="status" aria-live="polite">
          <p>
            <strong>
              {downloadRecovering ? t.recovered : ""}
              {heading}
            </strong>
            {downloadProgress !== null && downloadProgress.totalBytes > 0 && (
              <>
                {" — "}
                {Math.round(
                  (Math.min(downloadProgress.doneBytes, downloadProgress.totalBytes) /
                    downloadProgress.totalBytes) *
                    100,
                )}
                %
              </>
            )}
            {downloadProgress !== null && downloadProgress.label !== "" && (
              <small> · {downloadProgress.label}</small>
            )}
          </p>
          {downloadProgress !== null && downloadProgress.totalBytes > 0 && (
            <progress
              className="law-engine__install-meter"
              value={Math.min(downloadProgress.doneBytes, downloadProgress.totalBytes)}
              max={downloadProgress.totalBytes}
              aria-label={t.progressLabel2(heading)}
            />
          )}
          <p className="law-engine__install-progress-text">
            {hasBytes
              ? formatStrataProgress(downloadProgress.doneBytes, downloadProgress.totalBytes, i18n)
              : strataStage(downloadProgress) === "downloading"
                ? t.noBytesYet
                : downloadProgress !== null && strataDiskActivity(downloadProgress, i18n)}
            {hasBytes && speedBytes > 0 && (
              <>
                {" · "}
                {formatStrataSpeed(speedBytes, i18n.language)}{" "}
                {verifying ? t.readEstimated : t.estimated}
              </>
            )}
            {hasBytes && remainingMs !== null && <>{t.remaining(formatStrataRemaining(remainingMs))}</>}
            {downloadProgress !== null && downloadProgress.state === "waiting" && (
              <> · {strataWaitingDetail(silenceMs, i18n)}</>
            )}
          </p>
          {silent && (
            <p className="law-engine__hint">
              <Info size={14} aria-hidden="true" /> {strataSilenceNotice(silenceMs, i18n)}{" "}
              {downloadProgress !== null && downloadProgress.lastActivityMs > 0
                ? t.silenceMeasured
                : t.silenceEvents}
            </p>
          )}
          {/* Modo avanzado: procedencia del progreso —bytes del último
              evento REAL de Strata y bytes medidos por el sistema
              (contadores de E/S del job), cada uno con su procedencia—. */}
          {!simple && downloadProgress !== null && (
            <details className="law-guided__detail" open>
              <summary>{t.provenance}</summary>
              <ul>
                {strataDownloadProvenance(downloadProgress, i18n).map((line, index) => (
                  <li key={index}>{line}</li>
                ))}
              </ul>
            </details>
          )}
          <div className="law-guided__buttons">
            <Button
              variant="secondary"
              size="sm"
              disabled={cancellingDownload}
              onClick={() => void download.cancelDownload()}
              icon={<Square size={14} aria-hidden="true" />}
            >
              {cancellingDownload ? t.cancelling : t.cancelDownload}
            </Button>
          </div>
        </div>
      )}

      {downloadError !== null && (
        <div>
          <p className="law-engine__error" role="alert">
            <CircleAlert size={14} aria-hidden="true" />
            {simple
              ? strataDownloadErrorSimpleMessage(downloadError.code, errorText(downloadError, i18n), i18n)
              : t.withCode(errorText(downloadError, i18n), downloadError.code)}
          </p>
          {/* Modo avanzado: detalle REAL de la ejecución fallida (código de
              salida + últimas líneas de stdout/stderr del instalador,
              saneadas y redactadas por el backend); lo que la ejecución no
              produjo no se inventa (sin `detail`, sin bloque). */}
          {!simple && downloadError.detail !== null && (
            <details className="law-guided__detail">
              <summary>{t.installerReport}</summary>
              <ul>
                {uiText(downloadError.detail, i18n)
                  .split("\n")
                  .filter((line) => line.trim() !== "")
                  .map((line, index) => (
                    <li key={index}>{line}</li>
                  ))}
              </ul>
            </details>
          )}
        </div>
      )}
      {downloadNotice !== null && (
        <p className="law-engine__hint" role="status">
          <Info size={14} aria-hidden="true" /> {downloadNotice}
        </p>
      )}
    </>
  );
}
