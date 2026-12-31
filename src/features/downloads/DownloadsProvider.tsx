/**
 * Estado GLOBAL de las descargas de modelos y de «Instalar y empezar» (T5,
 * fase 4). Vive por encima de las páginas: cambiar de una a otra no lo toca, y
 * al recargar la interfaz se reengancha a lo que diga el backend
 * (`model_downloads_status`), que es la fuente de verdad.
 *
 * - Nada de aquí cancela una descarga salvo `cancelActive` (el botón).
 * - Se consulta una vez al montar y 1/s solo mientras haya una descarga.
 */

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { basaltModelDownloadCancel } from "../../lib/basaltModels";
import { downloadRequestsRunning, onDownloadRequestsChanged } from "../../lib/downloadSignal";
import { isTauriRuntime } from "../../lib/engine";
import {
  installFlowClear,
  installFlowSet,
  modelDownloadsDismiss,
  modelDownloadsStatus,
  type ActiveDownloadDto,
  type FinishedDownloadDto,
  type ModelDownloadsDto,
} from "../../lib/modelDownloads";
import { modelCatalog } from "../../lib/modelInventory";
import { currentAnswers, isCandidate, type CandidateDto } from "../../lib/recommender";
import { strataModelDownloadCancel } from "../../lib/strataModels";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { useInstallAndStart, type InstallAndStart } from "../start/useInstallAndStart";

const POLL_MS = 1_000;

/** Cómo acabó pedir que se siga con un modelo de la tabla: en marcha, o por
 *  qué no (no está en la lista, la app no lo ofrece aquí, hay otro en curso). */
export type StartOutcome = "started" | "notListed" | "notOffered" | "anotherRunning";

/** Pestañas de Modelos que otra página puede pedir. */
export type ModelsTab = "mine" | "catalog" | "downloads";

export interface Downloads {
  /** Descarga en curso según el backend (de cualquier motor). */
  active: ActiveDownloadDto | null;
  /** Última descarga terminada que nadie ha recogido ni descartado. */
  last: FinishedDownloadDto | null;
  /** ¿La página visible ya enseña esa descarga por su cuenta? */
  shownByPage: boolean;
  cancelling: boolean;
  /** Candidato del recorrido abierto (`null` = ninguno). */
  candidate: CandidateDto | null;
  flow: InstallAndStart;
  /** Abre y arranca el recorrido. `false` = ya hay otro en marcha. */
  start: (candidate: CandidateDto) => boolean;
  /** Cierra el recorrido que no está en marcha. No cancela descargas. */
  close: () => void;
  /** Cancela la descarga en curso: lo único que la detiene. */
  cancelActive: () => Promise<void>;
  /** Sigue con la configuración del modelo recién descargado. */
  continueLast: () => Promise<StartOutcome>;
  /** Abre el recorrido con una variante de la tabla (sigue una descarga a
   *  medias). */
  startVariant: (variantId: string) => Promise<StartOutcome>;
  dismissLast: () => void;
  /** Pestaña de Modelos que se pidió ver (`null` = ninguna). */
  tabRequested: ModelsTab | null;
  requestTab: (tab: ModelsTab) => void;
  tabOpened: () => void;
}

const DownloadsContext = createContext<Downloads | null>(null);
/** Páginas que enseñan la descarga por su cuenta: piden y sueltan el turno. */
const OwnDownloadContext = createContext<{
  claim: () => () => void;
  dismissLast: () => void;
} | null>(null);

export interface DownloadsProviderProps {
  children: ReactNode;
  /** ¿Está abierta la página del chat? (recoge el aviso de «listo»). */
  chatOpen?: boolean;
}

export function DownloadsProvider({ children, chatOpen = false }: DownloadsProviderProps) {
  const [status, setStatus] = useState<ModelDownloadsDto | null>(null);
  const [candidate, setCandidate] = useState<CandidateDto | null>(null);
  const [requesting, setRequesting] = useState(downloadRequestsRunning);
  const [claims, setClaims] = useState(0);
  const [cancelling, setCancelling] = useState(false);
  const [tabRequested, setTabRequested] = useState<ModelsTab | null>(null);
  const flow = useInstallAndStart(candidate);
  const { run, phase, steps } = flow;
  const { status: supervisor } = useSupervisorStatus();
  const candidateRef = useRef<CandidateDto | null>(null);
  candidateRef.current = candidate;
  /** Cómo arrancar el candidato recién puesto (`null` = esperar al usuario). */
  const pendingRun = useRef<"fresh" | "reattach" | null>(null);
  const restored = useRef(false);
  const reading = useRef(false);

  const open = useCallback((next: CandidateDto, mode: "fresh" | "reattach" | null) => {
    pendingRun.current = mode;
    // Copia: el mismo candidato dos veces es un recorrido nuevo.
    setCandidate({ ...next });
  }, []);

  const refresh = useCallback(async () => {
    if (!isTauriRuntime() || reading.current) return;
    reading.current = true;
    try {
      const now = await modelDownloadsStatus();
      setStatus(now);
      if (!restored.current) {
        restored.current = true;
        // Recorrido que quedó abierto antes de recargar la interfaz.
        if (now.flow !== null && candidateRef.current === null) {
          if (isCandidate(now.flow.candidate)) {
            open(now.flow.candidate, now.flow.paused ? null : "reattach");
          } else {
            void installFlowClear().catch(() => {});
          }
        }
      }
    } catch {
      // Un fallo suelto no borra lo que ya se sabía: se vuelve a consultar.
    } finally {
      reading.current = false;
    }
  }, [open]);

  useEffect(() => {
    void refresh();
    return onDownloadRequestsChanged(() => {
      setRequesting(downloadRequestsRunning());
      void refresh();
    });
  }, [refresh]);

  const downloading = requesting || (status !== null && status.active !== null);
  useEffect(() => {
    if (!downloading) return;
    const timer = window.setInterval(() => void refresh(), POLL_MS);
    return () => window.clearInterval(timer);
  }, [downloading, refresh]);

  const active = status?.active ?? null;
  useEffect(() => {
    if (active === null) setCancelling(false);
  }, [active]);

  // Arranca el recorrido en cuanto el candidato está en su sitio.
  useEffect(() => {
    if (candidate === null || phase !== "idle" || steps.length === 0) return;
    const mode = pendingRun.current;
    if (mode === null) return;
    pendingRun.current = null;
    void run({ reattach: mode === "reattach" });
  }, [candidate, phase, steps, run]);

  const dismissLast = useCallback(() => {
    setStatus((current) => (current === null ? null : { ...current, last: null }));
    void modelDownloadsDismiss().catch(() => {});
  }, []);

  // El backend recuerda el recorrido mientras no termine. Es una ayuda para
  // la recarga: si no se pudo guardar, el recorrido sigue igual.
  useEffect(() => {
    if (candidate === null) return;
    if (phase === "running") void installFlowSet(candidate, false).catch(() => {});
    if (phase === "failed") void installFlowSet(candidate, true).catch(() => {});
    if (phase === "ready") {
      void installFlowClear().catch(() => {});
      dismissLast();
    }
  }, [candidate, phase, dismissLast]);

  const start = useCallback(
    (next: CandidateDto) => {
      if (candidateRef.current !== null && phase === "running") return false;
      open(next, "fresh");
      return true;
    },
    [phase, open],
  );

  const close = useCallback(() => {
    if (phase === "running") return;
    pendingRun.current = null;
    setCandidate(null);
    void installFlowClear().catch(() => {});
    dismissLast();
  }, [phase, dismissLast]);

  // «Listo» se recoge al entrar en el chat, y deja de ser verdad si el motor
  // se detiene.
  const engineStopped = supervisor !== null && !supervisor.active;
  useEffect(() => {
    if (candidate !== null && phase === "ready" && (chatOpen || engineStopped)) close();
  }, [candidate, phase, chatOpen, engineStopped, close]);

  const cancelActive = useCallback(async () => {
    if (active === null) return;
    setCancelling(true);
    try {
      if (active.target.engineId === "strata") await strataModelDownloadCancel();
      else await basaltModelDownloadCancel();
    } catch {
      // Sigue en curso: el usuario puede volver a pulsar.
      setCancelling(false);
    }
  }, [active]);

  // El recorrido ya cuenta cómo acabó SU descarga: no se avisa dos veces.
  const lastSeen = status?.last ?? null;
  const last =
    lastSeen !== null && candidate !== null && lastSeen.target.variantId === candidate.variantId
      ? null
      : lastSeen;

  const startVariant = useCallback(
    async (variantId: string): Promise<StartOutcome> => {
      const catalog = await modelCatalog(currentAnswers());
      const row = catalog.rows.find((r) => r.candidate.variantId === variantId);
      if (row === undefined) return "notListed";
      if (row.start === null) return "notOffered";
      return start(row.candidate) ? "started" : "anotherRunning";
    },
    [start],
  );

  const continueLast = useCallback(async (): Promise<StartOutcome> => {
    const variantId = last?.target.variantId ?? null;
    return variantId === null ? "notListed" : startVariant(variantId);
  }, [last, startVariant]);

  const requestTab = useCallback((tab: ModelsTab) => setTabRequested(tab), []);
  const tabOpened = useCallback(() => setTabRequested(null), []);
  const claim = useCallback(() => {
    setClaims((count) => count + 1);
    return () => setClaims((count) => count - 1);
  }, []);
  const own = useMemo(() => ({ claim, dismissLast }), [claim, dismissLast]);

  const value: Downloads = {
    active,
    last,
    shownByPage: claims > 0,
    cancelling,
    candidate,
    flow,
    start,
    close,
    cancelActive,
    continueLast,
    startVariant,
    dismissLast,
    tabRequested,
    requestTab,
    tabOpened,
  };
  return (
    <OwnDownloadContext.Provider value={own}>
      <DownloadsContext.Provider value={value}>{children}</DownloadsContext.Provider>
    </OwnDownloadContext.Provider>
  );
}

/** Estado global de descargas (páginas que abren el recorrido). */
export function useDownloads(): Downloads {
  const value = useContext(DownloadsContext);
  if (value === null) throw new Error("useDownloads necesita DownloadsProvider");
  return value;
}

/** Igual, para piezas que pueden vivir sin él (no enseñan nada). */
export function useOptionalDownloads(): Downloads | null {
  return useContext(DownloadsContext);
}

/**
 * Una página enseña ella misma la descarga (`showing`): el aviso global no se
 * repite y, si la ve terminar, recoge el resultado. Salir de la página solo
 * suelta el turno.
 */
export function useOwnDownload(showing: boolean): void {
  const own = useContext(OwnDownloadContext);
  const before = useRef(false);
  useEffect(() => {
    if (own === null) return;
    if (showing) {
      before.current = true;
      return own.claim();
    }
    if (before.current) {
      before.current = false;
      own.dismissLast();
    }
  }, [own, showing]);
}
