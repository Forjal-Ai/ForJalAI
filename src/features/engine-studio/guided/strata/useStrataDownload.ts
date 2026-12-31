/**
 * Asistente — rama Strata: descarga de un modelo del catálogo documentado
 * (confirmación EXPLÍCITA, progreso REAL medido por el backend,
 * recuperación tras un remontaje, reloj de silencio y cancelación).
 */

import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import type { EngineInstallationDto } from "../../../../lib/engineInstallations";
import {
  asStrataCommandError,
  strataModelDownload,
  strataModelDownloadCancel,
  strataModelDownloadStatus,
  strataModelsScan,
  type StrataCatalogRowDto,
  type StrataCommandError,
  type StrataDownloadProgressDto,
  type StrataModelsScanReportDto,
} from "../../../../lib/strataModels";
import {
  STRATA_DEFAULT_CONTEXT_TOKENS,
  STRATA_DOWNLOAD_SILENCE_MS,
  strataDownloadHeading,
  strataEffectiveGpuIndex,
  strataRemainingMs,
  type GuidedEngineId,
  type StrataCardsOverride,
} from "../../../../lib/strataGuided";
import type { StrataModelChoice } from "../labels";
import { useMounted } from "../useMounted";
import { useOwnDownload } from "../../../downloads/DownloadsProvider";
import { useI18n } from "../../../../i18n/I18nProvider";

export interface StrataDownloadInput {
  stepsActive: boolean;
  step: number;
  engineId: GuidedEngineId | null;
  strataInstallation: EngineInstallationDto | null;
  downloadAvailable: boolean;
  cardsOverride: StrataCardsOverride;
  setCardsOverride: Dispatch<SetStateAction<StrataCardsOverride>>;
  setStrataChoice: Dispatch<SetStateAction<StrataModelChoice | null>>;
  setStrataScan: Dispatch<SetStateAction<StrataModelsScanReportDto | null>>;
}

export function useStrataDownload({
  stepsActive,
  step,
  engineId,
  strataInstallation,
  downloadAvailable,
  cardsOverride,
  setCardsOverride,
  setStrataChoice,
  setStrataScan,
}: StrataDownloadInput) {
  const mounted = useMounted();
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  /** Fila del catálogo en confirmación de descarga (diálogo explícito). */
  const [downloadConfirm, setDownloadConfirm] = useState<StrataCatalogRowDto | null>(null);
  const [downloading, setDownloading] = useState(false);
  useOwnDownload(downloading);
  const [downloadProgress, setDownloadProgress] = useState<StrataDownloadProgressDto | null>(null);
  /** Descarga recuperada de un remontaje (el estado vive en el backend). */
  const [downloadRecovering, setDownloadRecovering] = useState(false);
  const [downloadError, setDownloadError] = useState<StrataCommandError | null>(null);
  const [downloadNotice, setDownloadNotice] = useState<string | null>(null);
  const [cancellingDownload, setCancellingDownload] = useState(false);
  // La velocidad y el progreso estimado los MIDE el backend (media móvil de
  // ~5 s de los contadores de E/S del job de la descarga, sondeados por
  // segundo); la interfaz los muestra etiquetados como estimación.
  /** Reloj de la interfaz (1/s mientras hay descarga): reevalúa el silencio
   *  del descargador contra el tiempo AUNQUE no llegue ningún evento. */
  const [downloadNowMs, setDownloadNowMs] = useState<number | null>(null);
  const downloadStartedAtRef = useRef<number | null>(null);

  /** Limpia la confirmación y los mensajes (cambio de elección). */
  const clearMessages = useCallback(() => {
    setDownloadConfirm(null);
    setDownloadError(null);
    setDownloadNotice(null);
  }, []);

  /** Reinicia el estado visible (cambio de instalación). */
  const resetForInstallation = useCallback(() => {
    setDownloadConfirm(null);
    setDownloadProgress(null);
    setDownloadError(null);
    setDownloadNotice(null);
  }, []);

  /** Registra una instantánea de progreso REAL (canal o remontaje). La
   *  velocidad NO se calcula en la interfaz: la mide el backend y la
   *  publica cada segundo mientras hay descarga. */
  const recordDownloadProgress = useCallback((progress: StrataDownloadProgressDto) => {
    setDownloadProgress(progress);
  }, []);

  // Recuperación de una descarga en curso (remontaje): el estado vive en el
  // backend (`strata_model_download_status`); la interfaz se readjunta
  // (progreso + cancelación) y vigila su fin con sondeo de un solo vuelo.
  // La guarda de reentrada es una REF (no `downloading`): fijar
  // `downloading` dentro del efecto re-ejecutaría el efecto y mataría su
  // propio sondeo.
  const recoveryActiveRef = useRef(false);
  useEffect(() => {
    if (!stepsActive || step !== 2) return;
    if (engineId !== "strata" || downloading || recoveryActiveRef.current) return;
    let active = true;
    recoveryActiveRef.current = true;
    void (async () => {
      try {
        const status = await strataModelDownloadStatus();
        if (!active || !mounted.current) return;
        if (!status.inProgress) {
          recoveryActiveRef.current = false;
          return;
        }
        setDownloadRecovering(true);
        setDownloading(true);
        downloadStartedAtRef.current = Date.now();
        if (status.progress !== null) recordDownloadProgress(status.progress);
        setDownloadNotice(null);
        // Sondeo 1/s mientras haya descarga en curso (el backend tiene su
        // propio plazo de inactividad: el sondeo nunca se queda colgado).
        for (;;) {
          await new Promise((resolve) => setTimeout(resolve, 1_000));
          if (!active || !mounted.current) return;
          const next = await strataModelDownloadStatus();
          if (!active || !mounted.current) return;
          if (!next.inProgress) {
            recoveryActiveRef.current = false;
            setDownloading(false);
            setDownloadRecovering(false);
            setDownloadProgress(null);
            setDownloadNotice(i18nRef.current.t.guided.finishedListed);
            // El escaneo se refresca: el modelo descargado ya está.
            try {
              const report = await strataModelsScan();
              if (active && mounted.current) setStrataScan(report);
            } catch {
              // El refresco es comodidad: su fallo no rompe el paso.
            }
            return;
          }
          if (next.progress !== null) recordDownloadProgress(next.progress);
        }
      } catch {
        // La recuperación es comodidad: un rechazo no rompe el paso.
        if (active) recoveryActiveRef.current = false;
      }
    })();
    return () => {
      active = false;
      // Si el usuario abandona el paso mientras el sondeo de recuperación
      // corre, el estado de descarga recuperada se reinicia: al volver, la
      // consulta de estado readjunta la descarga si sigue en curso (nunca
      // queda un «Descargando…» huérfano). El sondeo de una descarga VIVA
      // (promesa en curso de este montaje) no lo es: su continuación
      // resuelve el estado al terminar.
      if (recoveryActiveRef.current) {
        recoveryActiveRef.current = false;
        setDownloading(false);
        setDownloadRecovering(false);
        setDownloadProgress(null);
      }
    };
    // `downloading` NO va en dependencias: fijarla dentro del efecto
    // re-ejecutaría el efecto y su limpieza mataría el sondeo (la guarda se
    // lee del cierre: el valor del render en que el efecto corre).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stepsActive, step, engineId, recordDownloadProgress, setStrataScan, mounted]);

  // Reloj de 1 s mientras hay descarga en curso: la interfaz REEVALÚA el
  // silencio del descargador con el paso del tiempo (aunque no llegue
  // ningún evento) y puede declararlo en vez de quedarse congelada.
  useEffect(() => {
    if (!downloading) {
      setDownloadNowMs(null);
      return;
    }
    setDownloadNowMs(Date.now());
    const timer = window.setInterval(() => setDownloadNowMs(Date.now()), 1_000);
    return () => window.clearInterval(timer);
  }, [downloading]);

  /** Abre la confirmación EXPLÍCITA de descarga (tamaño + carpeta destino).
   *  Sin espacio documentado NO se ofrece. La elección de tarjetas vuelve a
   *  la recomendación del plan: un modelo nuevo merece su propia
   *  recomendación. */
  const askDownload = useCallback(
    (row: StrataCatalogRowDto) => {
      if (!downloadAvailable || downloading) return;
      setDownloadError(null);
      setDownloadNotice(null);
      setCardsOverride(null);
      setDownloadConfirm(row);
    },
    [downloadAvailable, downloading, setCardsOverride],
  );

  /** Lanza la descarga confirmada (contrato: `confirmed` explícito). El
   *  progreso son bytes REALES del instalador; al terminar el modelo queda
   *  elegido (la descarga informa la ruta del archivo que lo describe). La
   *  descarga usa UNA tarjeta cuando el plan del modelo la propone o la
   *  elección avanzada la pide; sin ella, el instalador aplica su política
   *  documentada. */
  const startDownload = useCallback(async () => {
    if (downloadConfirm === null || strataInstallation === null || downloading) return;
    const row = downloadConfirm;
    setDownloading(true);
    setDownloadError(null);
    setDownloadNotice(null);
    setDownloadProgress(null);
    downloadStartedAtRef.current = Date.now();
    setDownloadConfirm(null);
    try {
      const report = await strataModelDownload({
        installationId: strataInstallation.id,
        family: row.family,
        model: row.model,
        contextTokens: STRATA_DEFAULT_CONTEXT_TOKENS,
        gpuIndex: strataEffectiveGpuIndex(row.cardPlan, cardsOverride),
        confirmed: true,
        onProgress: (progress) => {
          if (mounted.current) recordDownloadProgress(progress);
        },
      });
      if (!mounted.current) return;
      setDownloadProgress(null);
      if (report.runConfig !== null) {
        // El modelo queda elegido con la ruta que informó el instalador.
        setStrataChoice({ origin: "downloaded", row, runConfigPath: report.runConfig });
        setDownloadNotice(i18nRef.current.t.guided.finishedChosen);
      } else {
        // El instalador no informó la ruta: se DECLARA (nunca se adivina).
        setDownloadNotice(i18nRef.current.t.guided.finishedNoFile);
      }
      // El escaneo se refresca: la run config nueva (con sus tarjetas) ya
      // está y el paso 3 compara contra ella.
      try {
        const rescan = await strataModelsScan();
        if (mounted.current) setStrataScan(rescan);
      } catch {
        // El refresco es comodidad: su fallo no rompe el paso.
      }
    } catch (rejection) {
      const error = asStrataCommandError(rejection);
      if (!mounted.current) return;
      setDownloadProgress(null);
      if (error.code === "cancelled") {
        // Cancelación pedida por el usuario: se declara, no es un fallo.
        setDownloadNotice(i18nRef.current.t.guided.downloadCancelled);
      } else {
        setDownloadError(error);
      }
    } finally {
      if (mounted.current) setDownloading(false);
    }
  }, [
    downloadConfirm,
    strataInstallation,
    downloading,
    cardsOverride,
    recordDownloadProgress,
    setStrataChoice,
    setStrataScan,
    mounted,
  ]);

  /** Cancela la descarga en curso (colaborativa: la capa de procesos la
   *  recoge entre sondeos). */
  const cancelDownload = useCallback(async () => {
    setCancellingDownload(true);
    try {
      await strataModelDownloadCancel();
    } catch (rejection) {
      if (mounted.current) {
        setDownloadError(asStrataCommandError(rejection));
      }
    } finally {
      if (mounted.current) setCancellingDownload(false);
    }
  }, [mounted]);

  // Derivados del progreso visible: fase + estado del medidor (etiquetas
  // llanas que deriva el backend de datos reales), velocidad MEDIDA por el
  // backend (estimación etiquetada), tiempo restante y silencio del
  // descargador contra la actividad MEDIDA (`lastActivityMs`: si los
  // contadores avanzan, NUNCA «sin noticias»).
  const phaseLabel =
    downloadProgress !== null
      ? i18n.t.start.strataPhase[downloadProgress.phase]
      : downloadRecovering
        ? i18n.t.guided.recovering
        : i18n.t.guided.preparing;
  const heading = strataDownloadHeading(downloadProgress?.state ?? null, phaseLabel, i18n);
  // En «comprobando el archivo» Strata LEE (SHA-256), no escribe: la
  // actividad se muestra con la velocidad de LECTURA.
  const verifying = downloadProgress?.state === "verifying";
  const speedBytes =
    downloadProgress !== null
      ? verifying
        ? downloadProgress.readSpeedBytesPerSec
        : downloadProgress.writeSpeedBytesPerSec
      : 0;
  // Tiempo restante: solo en descarga (en comprobación/espera la velocidad
  // medida no es el ritmo de la descarga; sin velocidad no se inventa).
  const remainingMs =
    downloadProgress !== null && !verifying && downloadProgress.state !== "waiting"
      ? strataRemainingMs(
          downloadProgress.writeSpeedBytesPerSec,
          downloadProgress.doneBytes,
          downloadProgress.totalBytes,
        )
      : null;
  // Referencia del silencio: con medición disponible, la actividad MEDIDA;
  // sin medición, el último momento observado (declarado).
  const silenceReferenceMs =
    downloadProgress !== null && downloadProgress.lastActivityMs > 0
      ? downloadProgress.lastActivityMs
      : (downloadProgress?.observedAtMs ?? downloadStartedAtRef.current);
  const silenceMs =
    downloadNowMs !== null && silenceReferenceMs !== null
      ? Math.max(0, downloadNowMs - silenceReferenceMs)
      : 0;
  const silent = silenceMs >= STRATA_DOWNLOAD_SILENCE_MS;

  return {
    downloadConfirm,
    setDownloadConfirm,
    downloading,
    downloadProgress,
    downloadRecovering,
    downloadError,
    downloadNotice,
    cancellingDownload,
    clearMessages,
    resetForInstallation,
    askDownload,
    startDownload,
    cancelDownload,
    heading,
    verifying,
    speedBytes,
    remainingMs,
    silenceMs,
    silent,
  };
}

export type StrataDownload = ReturnType<typeof useStrataDownload>;
