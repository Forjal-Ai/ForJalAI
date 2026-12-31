/**
 * Contexto compartido del estado del supervisor (Fase 2.1E.3A.1).
 *
 * Fuente única de verdad de la interfaz sobre `supervisor_status`: es el único
 * consumidor de esa consulta IPC. El panel del supervisor lo muestra y el
 * contexto del motor gestionado reacciona a sus transiciones; ninguno de los
 * dos mantiene copias privadas del estado.
 *
 * Garantías de esta capa:
 * - Sondeo acotado de transiciones (`starting`/`stopping`), de un solo vuelo:
 *   nunca se solapan dos vigías ni se sondea en segundo plano indefinidamente.
 * - La vigía vive en el contexto (montado en la raíz): si el usuario navega
 *   fuera del panel a mitad de un arranque, la transición se sigue vigilando
 *   y el motor gestionado se autodetecta igual.
 * - Solo el backend afirma `ready`; aquí nunca se deduce.
 * - Ciclo de vida seguro bajo StrictMode: el desmontaje marca, el remontaje
 *   reactiva; ninguna respuesta válida se descarta por un doble montaje.
 * - La primera lectura automática se puede desactivar (`autoQuery={false}`,
 *   T0.I4): la ventana experimental no consulta este comando porque en esa
 *   compilación ni siquiera está registrado.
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
import { describeRejection } from "./profiles";
import {
  isSupervisorStatus,
  isTransitionState,
  supervisorRestart,
  supervisorStart,
  supervisorStatus,
  supervisorStop,
  supervisorSupported,
  type SupervisorAction,
  type SupervisorStatusDto,
} from "./supervisor";
import { contractShapeMessage, localizeAppMessage } from "./contractError";
import { useI18n } from "../i18n/I18nProvider";

/**
 * Primera cadencia de lecturas mientras hay una transición en marcha. Crece
 * de forma progresiva (duplicándose) hasta `SUPERVISOR_WATCH_MAX_INTERVAL_MS`
 * para no castigar al backend en arranques largos.
 */
export const SUPERVISOR_POLL_INTERVAL_MS = 400;
/** Techo de la cadencia: lecturas más espaciadas, pero nunca ausentes. */
export const SUPERVISOR_WATCH_MAX_INTERVAL_MS = 2_000;
/** Durante el primer minuto, en el que está listo casi cualquier modelo, el
 *  techo es menor (T6, fase 5d): hasta la siguiente lectura nadie sabe que ya
 *  se puede escribir, y con 2 s eso era un segundo de espera de media. */
export const SUPERVISOR_WATCH_EAGER_INTERVAL_MS = 500;
export const SUPERVISOR_WATCH_EAGER_MS = 60_000;
/**
 * Plazo máximo de la vigía, medido en reloj real. Alineado con el
 * `ready_timeout` de 300 s del supervisor en Rust (`supervisor.rs`): el
 * frontend nunca abandona la observación antes que el propio backend. El
 * contrato anterior (40 lecturas × 400 ms = 16 s) cortaba la vigilancia
 * mientras el arranque seguía vivo, y el motor quedaba «empezando» hasta
 * pulsar «Actualizar» (causa del atasco observado con arranques reales).
 */
export const SUPERVISOR_WATCH_DEADLINE_MS = 300_000;

export interface SupervisorStatusState {
  /** `true` fuera del runtime de escritorio: no hay backend que consultar. */
  supported: boolean;
  /** Complemento cómodo de `supported` para la interfaz. */
  unsupported: boolean;
  status: SupervisorStatusDto | null;
  /** Error real de la última consulta (rechazo IPC); `null` si fue OK. */
  error: string | null;
  loading: boolean;
  /** Momento de la última consulta terminada (epoch ms); `null` si ninguna. */
  checkedAtMs: number | null;
  /** La última transición vigilada no se cerró dentro del límite acotado. */
  pollExhausted: boolean;
  /** Lee el estado real una vez. */
  refresh: () => Promise<SupervisorStatusDto | null>;
  /** Publica la respuesta de una orden de control y vigila su transición. */
  publish: (answer: unknown) => void;
  /** Lanza una orden de control (`start`/`stop`/`restart`) y publica su respuesta. */
  command: (kind: SupervisorAction, profileId: string) => Promise<void>;
  /** Devuelve la vigía en curso, o lanza una si el estado está en transición. */
  watchTransition: () => Promise<void>;
}

const SupervisorStatusContext = createContext<SupervisorStatusState | null>(null);

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export interface SupervisorStatusProviderProps {
  children: ReactNode;
  /**
   * Primera lectura automática al montar. `true` por defecto (comportamiento
   * de producción). La ventana experimental lo pone a `false`: en esa
   * compilación el comando `supervisor_status` ni siquiera está registrado y
   * consultarlo solo produciría un rechazo declarado sin información (T0.I4).
   * Las órdenes de control y `refresh()` siguen disponibles igual.
   */
  autoQuery?: boolean;
}

export function SupervisorStatusProvider({
  children,
  autoQuery = true,
}: SupervisorStatusProviderProps) {
  const i18n = useI18n();
  const [status, setStatus] = useState<SupervisorStatusDto | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [checkedAtMs, setCheckedAtMs] = useState<number | null>(null);
  const [pollExhausted, setPollExhausted] = useState(false);

  // Secuencia única: gobierna consultas y publica respuestas. Si dos lecturas
  // se solapan, solo gana la última: lo mostrado nunca pertenece a una
  // petición obsoleta. El desmontaje NO incrementa la secuencia a propósito:
  // bajo StrictMode el remontaje restaura `mounted` y la respuesta en vuelo
  // vuelve a ser válida; descartarla dejaría la interfaz sin datos nunca.
  const sequence = useRef(0);
  // Desmontaje: corta escrituras fuera de la vida del provider. El remontaje
  // la reactiva (patrón simétrico; el bug original era justo no reactivarla).
  const mounted = useRef(true);
  // Vigía de transición en curso: un único vuelo compartido por todos los
  // consumidores. Sobrevive a la navegación porque vive en el provider raíz.
  const watchRef = useRef<Promise<void> | null>(null);
  // Carga automática una sola vez: evita duplicar la primera lectura bajo
  // StrictMode (su respuesta sigue siendo válida tras el remontaje).
  const autoLoaded = useRef(false);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const fetchStatus = useCallback(async (): Promise<SupervisorStatusDto | null> => {
    if (!supervisorSupported()) return null;
    // Proveedor fuera de la vida del árbol: ni una lectura más. La vigía
    // comprueba el montaje antes de cada espera, pero la espera pendiente puede
    // vencer tras un desmontaje; sin esta guarda se disparaba una consulta IPC
    // huérfana cuyo rechazo nadie leía (2.1E.3B.6.5.1).
    if (!mounted.current) return null;
    const request = ++sequence.current;
    setLoading(true);
    try {
      const answer = await supervisorStatus();
      if (request !== sequence.current || !mounted.current) return null;
      if (!isSupervisorStatus(answer)) {
        // Forma inesperada: se declara el error, no se inventa un estado.
        setStatus(null);
        setError(contractShapeMessage("supervisorReply"));
        setCheckedAtMs(Date.now());
        setLoading(false);
        return null;
      }
      setStatus(answer);
      setError(null);
      setCheckedAtMs(Date.now());
      setLoading(false);
      return answer;
    } catch (rejection) {
      if (request !== sequence.current || !mounted.current) return null;
      setStatus(null);
      setError(describeRejection(rejection));
      setCheckedAtMs(Date.now());
      setLoading(false);
      return null;
    }
  }, []);

  /**
   * Vigía de la transición: un solo vuelo, cadencia progresiva (desde
   * `SUPERVISOR_POLL_INTERVAL_MS` hasta el techo) y plazo máximo en reloj
   * real (`SUPERVISOR_WATCH_DEADLINE_MS`, igual al `ready_timeout` del
   * backend). Al agotarse se DECLARA (`pollExhausted`) y se invita a
   * reintentar: nunca se inventa el cierre de la transición.
   */
  const runWatch = useCallback(async (): Promise<void> => {
    const startedAt = Date.now();
    let interval = SUPERVISOR_POLL_INTERVAL_MS;
    for (;;) {
      const remaining = SUPERVISOR_WATCH_DEADLINE_MS - (Date.now() - startedAt);
      if (remaining <= 0) {
        if (mounted.current) setPollExhausted(true);
        return;
      }
      if (!mounted.current) return;
      await wait(Math.min(interval, remaining));
      // La espera puede vencer muy fuera del plazo (suspensión de Windows: el
      // reloj real avanza mientras el temporizador no corre). Fuera de la
      // ventana declarada ya no se lanza ninguna lectura: se declara el
      // agotamiento, que es lo que el contrato temporal promete.
      if (SUPERVISOR_WATCH_DEADLINE_MS - (Date.now() - startedAt) <= 0) {
        if (mounted.current) setPollExhausted(true);
        return;
      }
      const answer = await fetchStatus();
      if (answer === null) return; // obsoleta o ya mostrada como error
      if (!isTransitionState(answer.state)) {
        if (mounted.current) setPollExhausted(false);
        return;
      }
      interval = Math.min(
        interval * 2,
        Date.now() - startedAt < SUPERVISOR_WATCH_EAGER_MS
          ? SUPERVISOR_WATCH_EAGER_INTERVAL_MS
          : SUPERVISOR_WATCH_MAX_INTERVAL_MS,
      );
    }
  }, [fetchStatus]);

  const startWatch = useCallback((): Promise<void> => {
    if (watchRef.current !== null) return watchRef.current;
    const promise = runWatch().finally(() => {
      if (watchRef.current === promise) watchRef.current = null;
    });
    watchRef.current = promise;
    return promise;
  }, [runWatch]);

  /**
   * Publica la respuesta de una orden de control (`supervisor_start`/`stop`/
   * `restart`) como el estado real más reciente. La respuesta se valida: una
   * forma inesperada se declara como error, nunca se inventa un estado. La
   * vigilancia de la transición la asume el efecto vigía al cambiar el estado.
   */
  const publish = useCallback((answer: unknown): void => {
    if (!mounted.current) return;
    sequence.current += 1; // invalida lecturas en vuelo
    if (!isSupervisorStatus(answer)) {
      setStatus(null);
      setError(contractShapeMessage("supervisorReply"));
      setCheckedAtMs(Date.now());
      setLoading(false);
      return;
    }
    setPollExhausted(false);
    setStatus(answer);
    setError(null);
    setCheckedAtMs(Date.now());
    setLoading(false);
  }, []);

  const refresh = useCallback((): Promise<SupervisorStatusDto | null> => {
    setPollExhausted(false);
    return fetchStatus();
  }, [fetchStatus]);

  /**
   * Ejecuta una orden de control sobre el supervisor y publica su respuesta
   * como estado real. Los rechazos se propagan al llamante (el panel los
   * muestra como errores de orden con su código); el estado pudo cambiar
   * aunque la orden fuera rechazada, así que se vuelve a consultar.
   */
  const command = useCallback(
    async (kind: SupervisorAction, profileId: string): Promise<void> => {
      try {
        const answer =
          kind === "start"
            ? await supervisorStart(profileId)
            : kind === "stop"
              ? await supervisorStop()
              : await supervisorRestart(profileId);
        publish(answer);
      } catch (rejection) {
        // El estado real pudo cambiar aunque la orden fuera rechazada: se
        // vuelve a consultar con `refresh()`, que además baja `pollExhausted`
        // (con el plazo declarado, la vigía nueva quedaría vetada para siempre).
        if (supervisorSupported()) void refresh();
        throw rejection;
      }
    },
    [publish, refresh],
  );

  const watchTransition = useCallback((): Promise<void> => startWatch(), [startWatch]);

  // Efecto vigía: cualquier estado en transición —leído, publicado o recibido
  // por una orden— activa la vigía acotada de un solo vuelo. Vive en el
  // provider raíz, así que sobrevive a la navegación y a los remontajes.
  useEffect(() => {
    // Un plazo ya declarado NO se reabre solo: como cada lectura devuelve un
    // objeto nuevo, este efecto se re-ejecuta en cada sondeo y, sin el veto,
    // al terminar la vigía agotada arrancaba otra de 300 s en secreto y seguía
    // consultando tras haber declarado «pulsa Actualizar» (2.1E.3B.6.5.1).
    // Solo `refresh()` o una orden de control bajan el flag y reabren.
    if (status !== null && isTransitionState(status.state) && !pollExhausted) {
      void startWatch();
    }
  }, [status, startWatch, pollExhausted]);

  useEffect(() => {
    if (!autoQuery) return;
    if (autoLoaded.current) return;
    autoLoaded.current = true;
    void fetchStatus();
  }, [autoQuery, fetchStatus]);

  // Las alertas de la app (respuesta con forma inesperada) se publican en el
  // idioma de la interfaz; los mensajes de Rust, tal cual.
  const shownError = error === null ? null : localizeAppMessage(error, i18n);
  const value = useMemo<SupervisorStatusState>(
    () => ({
      supported: supervisorSupported(),
      unsupported: !supervisorSupported(),
      status,
      error: shownError,
      loading,
      checkedAtMs,
      pollExhausted,
      refresh,
      publish,
      command,
      watchTransition,
    }),
    [
      status,
      shownError,
      loading,
      checkedAtMs,
      pollExhausted,
      refresh,
      publish,
      command,
      watchTransition,
    ],
  );

  return (
    <SupervisorStatusContext.Provider value={value}>
      {children}
    </SupervisorStatusContext.Provider>
  );
}

export function useSupervisorStatus(): SupervisorStatusState {
  const context = useContext(SupervisorStatusContext);
  if (!context) {
    throw new Error("useSupervisorStatus debe usarse dentro de SupervisorStatusProvider");
  }
  return context;
}
