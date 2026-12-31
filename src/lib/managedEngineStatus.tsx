/**
 * Contexto del motor gestionado (Fase 2.1E.3A; sincronización automática
 * de motor y modelo en la 2.1E.3B.6.5).
 *
 * Garantías de esta capa:
 * - El supervisor es la fuente de verdad del ciclo de vida: cualquier cambio
 *   observable (estado/generación/vida del proceso) invalida el último
 *   resultado y dispara una comprobación fresca de la generación vigente.
 * - Dentro de una MISMA generación `ready`, la carga del modelo también se
 *   vigila: el contexto re-consulta solo `managed_service_status` con cadencia
 *   moderada hasta que el motor afirme un modelo de chat elegible, el motor
 *   cambie, o se agote el plazo máximo. El agotamiento se DECLARA
 *   (`modelWatchExhausted`); nunca se inventa disponibilidad ni se convierte en
 *   fallo del motor.
 * - La vigía la gobierna el **veredicto de la última respuesta fiable**
 *   (`managedModelVerdict`), no la última respuesta a secas (2.1E.3B.6.5.2):
 *   una lectura que no afirma nada sobre los modelos —rechazo IPC, DTO con la
 *   verificación fallida (el backend descarta los datos de red y viaja con
 *   `errorCode`) o forma inválida— deja el veredicto intacto y la cadencia
 *   sigue, porque no es información sobre el modelo sino falta de ella. Solo
 *   un veredicto fiable que niega la carga (`cargado`, `ninguno`, `sin
 *   servicio`), una generación terminada por el propio backend (`runStopped` /
 *   `generationChanged`), el cambio observable del motor o el fin del plazo
 *   cierran el episodio. Así una caída momentánea del HTTP del motor —lo que
 *   ocurre justo mientras carga el modelo— no vuelve a bloquear el AI
 *   Workspace hasta pulsar «Actualizar».
 * - Consultas single-flight: como máximo una `managed_service_status` en
 *   vuelo. Las peticiones redundantes consolidan en la consulta vigente;
 *   si el estado del supervisor cambia con una consulta pendiente, su
 *   respuesta se invalida al instante y la lectura de la generación nueva
 *   se encadena a su fin (jamás dos IPC simultáneos).
 * - Reposo real: sin motor vivo, sin carga en curso o con modelo listo no
 *   hay temporizador ni sondeo alguno.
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

import { isTauriRuntime } from "./engine";
import { useSupervisorStatus } from "./supervisorStatus";
import {
  isChatModelLoading,
  isChatModelReadyNow,
  isManagedEngineStatus,
  managedServiceStatus,
  type ManagedEngineStatusDto,
} from "./supervisor";
import { contractShapeMessage, localizeAppMessage } from "./contractError";
import { useI18n } from "../i18n/I18nProvider";

/** Cadencia de la vigilancia de carga del modelo (2.1E.3B.6.5). */
export const MODEL_WATCH_INTERVAL_MS = 2_500;
/**
 * Plazo máximo de la vigilancia de carga. Alineado con el `ready_timeout`
 * de 300 s del supervisor Rust: el backend tolera arranques de minutos y el
 * frontend no puede dar por terminada la observación antes que él. Es un
 * plazo de OBSERVACIÓN, independiente de cualquier sondeo HTTP.
 */
export const MODEL_WATCH_DEADLINE_MS = 300_000;

/**
 * Veredicto de la última respuesta **fiable** sobre los modelos de la
 * generación vigente (2.1E.3B.6.5.2). Gobierna la vigilancia y distingue los
 * tres casos que el DTO permite, sin inventar ninguno:
 * - `null`: ninguna respuesta fiable aún (verificación pendiente). Es el caso
 *   de la primera comprobación tras `ready` cuando aún no verificó: hay que
 *   seguir comprobando dentro del plazo.
 * - `carga`: el motor afirma un modelo de chat `loading` sin ninguno elegible
 *   → vigilar hasta que afirme el modelo.
 * - Terminales (`cargado`, `ninguno`, `sinServicio`, `ejecucionTerminada`): un
 *   veredicto fiable que niega la carga, o el propio backend declarando que la
 *   generación consultada ya no existe → la vigilancia cesa.
 *
 * Lo que **no** es un veredicto: una respuesta descartada (`serviceVerified ===
 * false`) con un código de descarte propio transitorio o del adaptador HTTP. Esa
 * respuesta no dice nada de los modelos —el backend tiró sus datos de red—, así
 * que mantiene el veredicto anterior.
 */
type ManagedModelVerdict =
  | "carga"
  | "cargado"
  | "ninguno"
  | "sinServicio"
  | "ejecucionTerminada";

/**
 * ¿Qué dice sobre la carga del modelo una respuesta ya validada por el
 * frontend? Devuelve `null` cuando la respuesta no afirma nada (verificación
 * fallida con un código transitorio): conservar el veredicto previo es la única
 * lectura honesta de ese DTO.
 */
function managedModelVerdict(dto: ManagedEngineStatusDto): ManagedModelVerdict | null {
  if (!dto.present) return "sinServicio";
  if (!dto.serviceVerified) {
    // El motor gestionado cambió o se paró durante la consulta: los datos se
    // descartaron y la generación que se vigilaba ya no existe.
    if (dto.errorCode === "generationChanged" || dto.errorCode === "runStopped") {
      return "ejecucionTerminada";
    }
    return null;
  }
  if (dto.models.some(isChatModelReadyNow)) return "cargado";
  if (dto.models.some(isChatModelLoading)) return "carga";
  return "ninguno";
}

/** El veredicto implica que hay una carga de chat que vigilar. */
function verdictDeclaresLoading(verdict: ManagedModelVerdict | null): boolean {
  return verdict === null || verdict === "carga";
}

interface ManagedEngineStatusState {
  supported: boolean;
  /** Última consulta verificada del servicio gestionado (o null si aún no
   * hay resultado o la última consulta descartó el resultado anterior). */
  result: ManagedEngineStatusDto | null;
  /** El servicio gestionado cambió o desapareció mientras se consultaba:
   * el último resultado ya no representa a la generación activa. */
  invalidated: boolean;
  /** Error de la última consulta (fallo IPC o respuesta inválida). */
  error: string | null;
  checking: boolean;
  checkedAtMs: number | null;
  /** Hay un episodio de vigilancia vivo (re-consulta moderada de
   * `managed_service_status` dentro de la generación `ready` vigente). Es
   * `true` solo cuando el veredicto fiable más reciente **declara** un modelo
   * de chat todavía `loading`: una comprobación sin verificar no afirma carga
   * alguna, así que no puede pintar ese aviso (2.1E.3B.6.5.2). */
  modelWatching: boolean;
  /** La vigilancia agotó su plazo sin que ningún modelo quedara elegible.
   * Es una declaración de observación, NO un fallo del motor: la carga puede
   * seguir y «Actualizar» vuelve a vigilar. */
  modelWatchExhausted: boolean;
  refresh: () => Promise<void>;
}

const ManagedEngineStatusContext = createContext<ManagedEngineStatusState | null>(null);

export interface ManagedEngineStatusProviderProps {
  children: ReactNode;
  /**
   * Auto-detección al montar (primera lectura fresca del servicio
   * gestionado). `true` por defecto (comportamiento de producción). La
   * ventana experimental lo pone a `false`: en esa compilación el comando
   * `managed_service_status` ni siquiera está registrado y consultarlo solo
   * produciría un rechazo declarado sin información (T0.I4). `refresh()`
   * sigue disponible igual.
   */
  autoQuery?: boolean;
}

export function ManagedEngineStatusProvider({
  children,
  autoQuery = true,
}: ManagedEngineStatusProviderProps) {
  const i18n = useI18n();
  const supported = isTauriRuntime();
  const supervisor = useSupervisorStatus();
  const [result, setResult] = useState<ManagedEngineStatusDto | null>(null);
  const [invalidated, setInvalidated] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkedAtMs, setCheckedAtMs] = useState<number | null>(null);
  const [modelWatchExhausted, setModelWatchExhausted] = useState(false);
  /**
   * Veredicto de la última respuesta fiable de la generación vigente (`null` =
   * ninguna aún). Es lo que hace a la vigilancia tolerante a las lecturas que
   * no afirman nada: una comprobación descartada no lo toca y el episodio
   * sigue su curso con su propio plazo (2.1E.3B.6.5.2). Se reinicia con cada
   * generación nueva, y lo único que lo reabre desde `null` es una transición
   * observable del supervisor.
   */
  const [modelVerdict, setModelVerdict] = useState<ManagedModelVerdict | null>(null);
  /**
   * Época de la vigilancia: cada petición de lectura fresca (botón
   * «Actualizar»/«Refrescar», transición del supervisor) la sube y obliga al
   * efecto vigía a cerrar SU temporizador y rearmar uno desde cero con el
   * plazo reiniciado. Sin este token, una pulsación con la vigilancia ya
   * activa dejaba `watchStartRef` nulo sin cambiar ninguna dependencia del
   * efecto: el siguiente `schedule()` encontraba el inicio nulo y retornaba
   * sin rearmar, y la vigilancia moría mientras `modelWatching` seguía
   * afirmando `true` (defecto corregido en 2.1E.3B.6.5.1).
   */
  const [watchEpoch, setWatchEpoch] = useState(0);
  /** Secuencia defensiva: descarta respuestas de consultas caducadas para
   * que un reinicio/parada no quede nunca representado por datos viejos. */
  const sequenceRef = useRef(0);
  /** La consulta cuyo IPC aún no ha vuelto (single-flight). */
  const inFlightRef = useRef<{ request: number; promise: Promise<void> } | null>(null);
  /** Momento de inicio del episodio actual de vigilancia (epoch ms);
   * `null` = sin episodio (el plazo se mide desde el primer tick). */
  const watchStartRef = useRef<number | null>(null);
  const mountedRef = useRef(true);
  const autoCheckedRef = useRef(false);
  /** Clave del último estado del supervisor observado (estado:generación:viva). */
  const observedSupKeyRef = useRef<string | null>(null);

  // Ciclo de vida simétrico: el desmontaje marca y el remontaje reactiva.
  // Bajo StrictMode el doble montaje dejaba el flag en false para siempre y
  // todas las respuestas se descartaban (defecto de la fase 2.1E.3A.1). La
  // secuencia no se incrementa al desmontar: tras el remontaje la consulta en
  // vuelo vuelve a ser válida y su respuesta debe publicarse.
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  /**
   * Única vía que lanza `managed_service_status` (single-flight estricto):
   * - si hay una consulta en vuelo y sigue vigente (su secuencia es la
   *   actual), la petición se CONSOLIDA en ella: ningún IPC redundante;
   * - si la consulta en vuelo ya no representa al estado actual (su
   *   secuencia fue invalidada al cambiar el supervisor), su respuesta está
   *   sentenciada al descarte y la lectura nueva se ENCADENA a su fin:
   *   nunca dos IPC simultáneos, y ninguna generación se queda sin lectura;
   * - si el canal está libre, se despacha una lectura nueva.
   */
  const requestManaged = useCallback((): Promise<void> => {
    const flight = inFlightRef.current;
    if (flight !== null) {
      if (flight.request === sequenceRef.current) return flight.promise;
      return flight.promise.then(() => {
        if (!mountedRef.current) return;
        return requestManaged();
      });
    }
    const request = ++sequenceRef.current;
    setChecking(true);
    setError(null);
    const promise = managedServiceStatus()
      .then(
        (snapshot) => {
          if (inFlightRef.current?.request === request) inFlightRef.current = null;
          // Respuesta de consulta invalidada (el supervisor cambió o el IPC
          // caducó) o proveedor desmontado: jamás pinta estado.
          if (sequenceRef.current !== request || !mountedRef.current) return;
          const valid = isManagedEngineStatus(snapshot);
          if (valid) {
            setResult(snapshot);
            setInvalidated(false);
            // El veredicto solo se mueve si la respuesta afirma algo: una
            // comprobación descartada (transitoria) conserva el anterior y la
            // vigilancia no muere por un HTTP momentáneo del motor.
            const verdict = managedModelVerdict(snapshot);
            if (verdict !== null) setModelVerdict(verdict);
          } else {
            setResult(null);
            setInvalidated(true);
            setError(contractShapeMessage("managedStatus"));
          }
          setCheckedAtMs(Date.now());
        },
        (err: unknown) => {
          if (inFlightRef.current?.request === request) inFlightRef.current = null;
          if (sequenceRef.current !== request || !mountedRef.current) return;
          setError(err instanceof Error ? err.message : String(err));
          setCheckedAtMs(Date.now());
        },
      )
      .finally(() => {
        if (sequenceRef.current === request && mountedRef.current) setChecking(false);
      });
    inFlightRef.current = { request, promise };
    return promise;
  }, []);

  /**
   * Petición de lectura fresca a nivel de usuario/provider: reabre el plazo
   * de vigilancia (si el motor sigue declarando carga) y delega en el
   * single-flight. El botón «Actualizar» y cada transición del supervisor
   * pasan por aquí; la vigilancia interna no (no reinicia su propio plazo).
   *
   * Subir `watchEpoch` es lo que hace real el reinicio: el efecto vigía se
   * re-ejecuta, su limpieza cierra el temporizador anterior y el nuevo cuerpo
   * arma uno solo con el plazo desde cero. Nunca quedan dos temporizadores, y
   * si ya hay una lectura en vuelo la petición se consolida en ella.
   */
  const refresh = useCallback((): Promise<void> => {
    setModelWatchExhausted(false);
    watchStartRef.current = null;
    setWatchEpoch((epoch) => epoch + 1);
    return requestManaged();
  }, [requestManaged]);

  // Auto-detección al montar: la conexión con el motor propio es automática,
  // sin necesidad de un puerto escrito por el usuario. Desactivable con
  // `autoQuery={false}` (ventana experimental, T0.I4).
  useEffect(() => {
    if (!autoQuery) return;
    if (!supported || autoCheckedRef.current) return;
    autoCheckedRef.current = true;
    void refresh();
  }, [autoQuery, supported, refresh]);

  // El supervisor es la fuente de verdad de la ejecución gestionada: cualquier
  // cambio observable en su estado (transición, generación nueva, proceso vivo
  // o muerto) invalida de inmediato el último resultado verificado, que ya no
  // representa a la generación activa. La invalidación sube la secuencia
  // ANTES de pedir la lectura, de modo que una respuesta en vuelo queda
  // sentenciada al descarte al instante y la consulta nueva (de la
  // generación más reciente) se encadena a su fin sin solaparse.
  useEffect(() => {
    const status = supervisor.status;
    if (status === null) return;
    const key = `${status.state}:${status.generation}:${status.active ? "viva" : "muerta"}`;
    if (observedSupKeyRef.current === null) {
      observedSupKeyRef.current = key;
      return;
    }
    if (observedSupKeyRef.current === key) return;
    observedSupKeyRef.current = key;
    sequenceRef.current += 1; // invalida la respuesta en vuelo sin solapar IPC
    setResult(null);
    setInvalidated(true);
    // Generación o vida nuevas: el veredicto anterior describe otra ejecución,
    // así que la comprobación empieza de cero (plazo desde cero también, que
    // es lo que hace `refresh()`).
    setModelVerdict(null);
    if (supported) void refresh();
  }, [supervisor.status, supported, refresh]);

  /**
   * Vigilancia de la carga del modelo (2.1E.3B.6.5, tolerancia a lecturas poco
   * fiables en 2.1E.3B.6.5.2): el supervisor afirma `ready` y el veredicto de
   * la última respuesta fiable no ha negado todavía la carga de un modelo
   * **elegible para el chat**. La elegibilidad es la misma del AI Workspace
   * (`isChatModelReadyNow`: compatible con texto según lo declarado + cargado
   * y despierto ahora), así que un modelo ya cargado pero incompatible (solo
   * visión o embeddings) ni abre ni cierra la vigilancia del conversacional: no
   * dice nada de él (defecto corregido en 2.1E.3B.6.5.1). Con un modelo de chat
   * elegible el chat ya está desbloqueado y no hay nada que vigilar; con cero
   * modelos el motor no declara ninguna carga (la pelota está en el perfil, no
   * en la carga). La derivación es del DTO, sin inventar estados.
   *
   * Incluye deliberadamente el veredicto `null` (ninguna respuesta fiable aún):
   * la primera comprobación tras `ready` puede no verificar todavía (el motor
   * está ocupado o el puerto aún no es posesión demostrable) y eso es una
   * verificación pendiente, no una respuesta negativa.
   */
  const runReady = supported && supervisor.status?.state === "ready";
  const modelWatchArmed = runReady && verdictDeclaresLoading(modelVerdict);
  /** Aviso honesto para la interfaz: hay carga **declarada** por el motor. */
  const modelWatching = modelWatchArmed && modelVerdict === "carga" && !modelWatchExhausted;

  // Temporalizador único de la vigilancia: un solo temporizador vivo (el
  // efecto lo limpia al desmontar, al terminar el episodio, antes de cada
  // rearme y al reiniciar el plazo por una lectura fresca), cadencia moderada,
  // plazo máximo absoluto y cese inmediato si el motor deja de declarar carga,
  // termina la generación, cambia o se para. Las lecturas poco fiables NO
  // reabren el plazo: el episodio corre desde que se armó. Bajo StrictMode el
  // doble montaje rearma el mismo episodio sin duplicar temporizadores.
  useEffect(() => {
    if (!modelWatchArmed) {
      // Sin verificación pendiente ni carga que vigilar: el episodio se cierra
      // y el agotamiento declarado pierde todo sentido.
      watchStartRef.current = null;
      setModelWatchExhausted(false);
      return;
    }
    if (modelWatchExhausted) return; // plazo agotado: se declara, no se sondea
    if (watchStartRef.current === null) watchStartRef.current = Date.now();
    let timer: number | undefined;
    // Ventana que queda del plazo del episodio, medida siempre contra el inicio
    // del episodio: ni las lecturas poco fiables ni los rearmes del efecto la
    // estiran. `null` es otra cosa: un reinicio (`refresh()`) que aún no llegó
    // al efecto. No es agotamiento y hay que declararlo tal cual —devolver `0`
    // pintaría un «agotado» falso—; tampoco hay que rearmar aquí, porque la
    // misma llamada que vació el inicio subió `watchEpoch` y el efecto se
    // re-ejecuta con un temporizador nuevo y el plazo desde cero.
    const deadlineLeft = (): number | null => {
      const startedAt = watchStartRef.current;
      if (startedAt === null) return null;
      return MODEL_WATCH_DEADLINE_MS - (Date.now() - startedAt);
    };
    const schedule = (): void => {
      const remaining = deadlineLeft();
      if (remaining === null) return; // reinicio en vuelo: hay rearme
      if (remaining <= 0) {
        // Agotamiento declarado: ni disponibilidad inventada ni fallo del
        // motor. «Actualizar» vuelve a abrir la observación.
        setModelWatchExhausted(true);
        return;
      }
      timer = window.setTimeout(tick, Math.min(MODEL_WATCH_INTERVAL_MS, remaining));
    };
    const tick = (): void => {
      if (!mountedRef.current) return;
      // El temporizador puede vencer muy fuera del plazo (suspensión de
      // Windows: el reloj real avanza mientras el temporizador no corre). Fuera
      // de la ventana de observación ya no se lanza ninguna lectura: se declara
      // el agotamiento, que es lo que el contrato temporal promete.
      const remaining = deadlineLeft();
      if (remaining === null) return; // reinicio en vuelo: hay rearme
      if (remaining <= 0) {
        setModelWatchExhausted(true);
        return;
      }
      // Dentro de la ventana: solo pide la lectura (single-flight) y rearma.
      void requestManaged();
      schedule();
    };
    schedule();
    return () => {
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [modelWatchArmed, modelWatchExhausted, watchEpoch, requestManaged]);

  // Las alertas de la app (respuesta con forma inesperada) se publican en el
  // idioma de la interfaz; los mensajes de Rust, tal cual.
  const shownError = error === null ? null : localizeAppMessage(error, i18n);
  const value = useMemo<ManagedEngineStatusState>(
    () => ({
      supported,
      result,
      invalidated,
      error: shownError,
      checking,
      checkedAtMs,
      modelWatching,
      modelWatchExhausted,
      refresh,
    }),
    [
      supported,
      result,
      invalidated,
      shownError,
      checking,
      checkedAtMs,
      modelWatching,
      modelWatchExhausted,
      refresh,
    ],
  );

  return (
    <ManagedEngineStatusContext.Provider value={value}>
      {children}
    </ManagedEngineStatusContext.Provider>
  );
}

export function useManagedEngineStatus(): ManagedEngineStatusState {
  const context = useContext(ManagedEngineStatusContext);
  if (!context) {
    throw new Error("useManagedEngineStatus debe usarse dentro de ManagedEngineStatusProvider");
  }
  return context;
}
