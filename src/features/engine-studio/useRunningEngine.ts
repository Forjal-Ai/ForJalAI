/**
 * «Tu motor»: lo que está en marcha AHORA, en lenguaje llano, combinando
 * solo fuentes reales:
 *
 * - el supervisor (`useSupervisorStatus`): estado, generación y perfil;
 * - `strata_service_status`: motor de la ejecución, eventos de ciclo de
 *   vida (modelo) y el subestado `startingDetail` («Cargando el modelo…»
 *   de Strata, observado por la sonda en `/health` con `loaded:false`);
 * - el motor gestionado (`useManagedEngineStatus`): con Basalt ya `ready`,
 *   un modelo de chat `loading` en `/v1/models` es «Cargando el modelo…».
 *
 * Antes de `ready`, Basalt no ofrece evidencia distinguible de la carga del
 * modelo: se muestra «Arrancando…» (no se inventa el subestado).
 *
 * Recuerda el último perfil arrancado (`lastLaunch`) cuando una ejecución
 * activa resuelve su motor, y solo lo ofrece si sigue en su almacén.
 *
 * Nombres llanos (T1.8): el modelo de Strata con la etiqueta del catálogo
 * documentado (local, sin red) y la versión del motor de la instalación a
 * la que apunta el perfil (escaneo de solo lectura). Sin coincidencia se
 * muestra lo que hay, sin adivinar.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { useManagedEngineStatus } from "../../lib/managedEngineStatus";
import { useSupervisorStatus, SUPERVISOR_WATCH_DEADLINE_MS } from "../../lib/supervisorStatus";
import { describeRejection } from "../../lib/profiles";
import { startProfile } from "../../lib/startProfile";
import { strataServiceStatus, type StrataServiceStatusDto } from "../../lib/strataService";
import {
  clearLastLaunch,
  readLastLaunch,
  writeLastLaunch,
  type LastLaunch,
  type LastLaunchEngine,
} from "../../lib/lastLaunch";
import { strataLabelForModelId } from "../../lib/engineDisplay";
import { recordProfileUsage } from "../../lib/profileUsage";
import { SPEED_TEST_RUN_ID, isSpeedTestRun } from "../../lib/speedTest";
import { useKnownProfiles } from "./useKnownProfiles";
import { failureFromRejection, observeRunFailure } from "./guided/useGuidedLaunch";
import type { Failure } from "./guided/labels";
import { useMounted } from "./guided/useMounted";
import { useI18n } from "../../i18n/I18nProvider";
import { ES } from "../../i18n";

/** Sondeo del estado del servicio de Strata mientras arranca. */
export const STRATA_STARTING_POLL_MS = 2_000;

/** Estado llano de la ejecución en marcha. */
export type RunningPlainState = "starting" | "loadingModel" | "checking" | "ready" | "stopping";

/** Etiquetas en español (las de otro idioma: `t.engines.runningState`). */
export const RUNNING_STATE_LABEL: Readonly<Record<RunningPlainState, string>> = ES.t.engines.runningState;

export const RUNNING_STATE_VARIANT: Record<RunningPlainState, "info" | "success" | "neutral"> = {
  // En curso, no un aviso (el ámbar queda para lo que hay que mirar).
  starting: "info",
  loadingModel: "info",
  checking: "neutral",
  ready: "success",
  stopping: "neutral",
};

export type { KnownProfile } from "./useKnownProfiles";

/** Último `modelId` declarado por los eventos de ciclo de vida de Strata. */
function strataModelFromLifecycle(service: StrataServiceStatusDto): string | null {
  const events = service.lifecycle?.events ?? [];
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index]!;
    if ((event.event === "ready" || event.event === "starting") && event.modelId !== null) {
      return event.modelId;
    }
  }
  return null;
}

export function useRunningEngine() {
  const mounted = useMounted();
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  const { status, unsupported, command, publish, pollExhausted } = useSupervisorStatus();
  const managed = useManagedEngineStatus();

  // ── Perfiles de los almacenes (para el motor, el nombre y el modelo
  //    de la ejecución, y para validar el último perfil recordado) ───────
  const {
    profiles,
    unreadable,
    loaded: profilesLoaded,
    settled: profilesSettled,
    strataRows,
    reload: loadProfiles,
  } = useKnownProfiles(!unsupported);

  // Un perfil en ejecución que no está en las listas (recién creado por el
  // asistente de Strata, que no notifica): se relee una vez por perfil.
  // Una prueba de velocidad no es un perfil: ni se recuerda ni se reintenta.
  const runProfileId = status?.profileId === SPEED_TEST_RUN_ID ? null : (status?.profileId ?? null);
  const reloadedFor = useRef<string | null>(null);
  useEffect(() => {
    if (runProfileId === null || !profilesSettled) return;
    if (profiles.some((profile) => profile.id === runProfileId)) return;
    if (reloadedFor.current === runProfileId) return;
    reloadedFor.current = runProfileId;
    void loadProfiles();
  }, [runProfileId, profilesSettled, profiles, loadProfiles]);

  // ── Estado del servicio de Strata (motor, modelo, subestado) ──────────
  const [service, setService] = useState<StrataServiceStatusDto | null>(null);
  const generation = status?.generation ?? 0;
  const state = status?.state ?? "stopped";
  const active = status?.active === true;
  const serviceKey = `${generation}:${state}:${runProfileId ?? ""}`;
  useEffect(() => {
    if (unsupported || status === null) return;
    if (!status.active && status.state !== "error") return;
    let alive = true;
    void (async () => {
      try {
        const answer = await strataServiceStatus();
        if (alive && mounted.current) setService(answer);
      } catch {
        // Sin estado del servicio: el motor se resuelve por los perfiles.
      }
    })();
    return () => {
      alive = false;
    };
    // `serviceKey` resume lo que cambia la respuesta (generación, estado y
    // perfil): una consulta por cambio.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [serviceKey, unsupported]);

  const serviceMatches = service !== null && status !== null && service.generation === generation;
  const runProfile = profiles.find((profile) => profile.id === runProfileId) ?? null;
  const engine: LastLaunchEngine | null =
    serviceMatches && service.engine !== null ? service.engine : (runProfile?.engine ?? null);

  // Mientras Strata arranca, el subestado («Cargando el modelo…») solo se
  // conoce consultando: sondeo de 2 s acotado por el mismo plazo de la
  // vigía del supervisor (nunca indefinido).
  const startingStrata = active && state === "starting" && engine === "strata";
  useEffect(() => {
    if (!startingStrata) return;
    const startedAt = Date.now();
    const timer = window.setInterval(() => {
      if (Date.now() - startedAt > SUPERVISOR_WATCH_DEADLINE_MS) {
        window.clearInterval(timer);
        return;
      }
      void (async () => {
        try {
          const answer = await strataServiceStatus();
          if (mounted.current) setService(answer);
        } catch {
          // Se conserva el último estado conocido.
        }
      })();
    }, STRATA_STARTING_POLL_MS);
    return () => window.clearInterval(timer);
  }, [startingStrata, generation, mounted]);

  // ── Último perfil arrancado ──────────────────────────────────────────
  const [lastLaunch, setLastLaunch] = useState<LastLaunch | null>(() => readLastLaunch());
  useEffect(() => {
    if (!active || runProfileId === null || engine === null) return;
    setLastLaunch((current) => {
      if (current !== null && current.engine === engine && current.profileId === runProfileId) {
        return current;
      }
      const next = { engine, profileId: runProfileId };
      writeLastLaunch(next);
      return next;
    });
  }, [active, runProfileId, engine]);

  // «Última vez usado» (ajuste 12): una anotación por ejecución observada
  // (generación) de cada perfil.
  useEffect(() => {
    if (!active || runProfileId === null || engine === null) return;
    recordProfileUsage(engine, runProfileId, Date.now());
  }, [active, runProfileId, engine, generation]);

  /** El último perfil SOLO si sigue en su almacén (con la lista de su motor
   *  leída); si ya no existe, el recuerdo se descarta — pero solo con el
   *  motor PARADO y su estado conocido: durante una ejecución, el perfil que
   *  corre puede no estar todavía en las listas (el asistente de Strata no
   *  avisa al crear) y olvidarlo ahí perdería «Arrancar de nuevo». Uno que no
   *  se puede leer sigue existiendo: tampoco se olvida. */
  const lastLoaded = lastLaunch !== null && profilesLoaded[lastLaunch.engine];
  const lastProfile =
    lastLaunch === null || !lastLoaded
      ? null
      : (profiles.find(
          (profile) => profile.engine === lastLaunch.engine && profile.id === lastLaunch.profileId,
        ) ?? null);
  const lastUnreadable = unreadable.some(
    (profile) => profile.engine === lastLaunch?.engine && profile.id === lastLaunch.profileId,
  );
  useEffect(() => {
    if (status === null || active) return;
    if (lastLaunch !== null && lastLoaded && lastProfile === null && !lastUnreadable) {
      clearLastLaunch();
      setLastLaunch(null);
    }
  }, [status, active, lastLaunch, lastLoaded, lastProfile, lastUnreadable]);

  // ── Estado llano de la ejecución en marcha ───────────────────────────
  let plainState: RunningPlainState | null = null;
  if (active) {
    if (state === "starting") {
      plainState =
        engine === "strata" && serviceMatches && service.startingDetail === "loadingModel"
          ? "loadingModel"
          : "starting";
    } else if (state === "ready") {
      if (engine === "strata" || engine === "llama-cpp") {
        // Su `ready` exige `/health` con el modelo cargado.
        plainState = "ready";
      } else if (engine === "basalt") {
        plainState = managed.modelWatching
          ? "loadingModel"
          : managed.result !== null && managed.result.present && managed.result.serviceVerified
            ? "ready"
            : "checking";
      } else {
        plainState = "checking";
      }
    } else if (state === "stopping") {
      plainState = "stopping";
    }
  }

  // Modelo, de lo más legible a lo más crudo: etiqueta del catálogo del
  // perfil en marcha; la del `modelId` que declara Strata en su ciclo de
  // vida; ese `modelId` tal cual; el modelo del perfil.
  const strataModelId =
    serviceMatches && engine === "strata" ? strataModelFromLifecycle(service) : null;
  const modelLabel =
    runProfile?.catalogLabel ??
    (strataModelId !== null
      ? (strataLabelForModelId(strataRows, strataModelId) ?? strataModelId)
      : null) ??
    runProfile?.model ??
    null;

  // ── Fallos: el observado (ejecución que terminó en error) y el de una
  //    orden de arranque rechazada desde esta tarjeta ─────────────────────
  const [observedFailure, setObservedFailure] = useState<Failure | null>(null);
  const [startFailure, setStartFailure] = useState<Failure | null>(null);
  const errored = status !== null && status.state === "error" && status.profileId !== null;
  useEffect(() => {
    if (!errored || status === null) {
      setObservedFailure(null);
      return;
    }
    let alive = true;
    void (async () => {
      const observed = await observeRunFailure(status, engine, i18nRef.current);
      if (alive && mounted.current) setObservedFailure(observed);
    })();
    return () => {
      alive = false;
    };
    // Una lectura por ejecución fallida (generación); el motor puede
    // resolverse después y enriquecer la frase de Strata.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [errored, generation, engine]);

  // ── Órdenes ──────────────────────────────────────────────────────────
  const [starting, setStarting] = useState(false);
  const [stopError, setStopError] = useState<string | null>(null);

  const start = useCallback(
    async (target: LastLaunch) => {
      setStarting(true);
      setStartFailure(null);
      setStopError(null);
      try {
        await startProfile(target, { command, publish });
      } catch (rejection) {
        const captured = await failureFromRejection(rejection, i18nRef.current);
        if (mounted.current) setStartFailure(captured);
      } finally {
        if (mounted.current) setStarting(false);
      }
    },
    [command, publish, mounted],
  );

  /** «Reintentar»: el perfil de la ejecución fallida (o el último). */
  const retryTarget: LastLaunch | null =
    runProfileId !== null && engine !== null
      ? { engine, profileId: runProfileId }
      : lastProfile !== null
        ? { engine: lastProfile.engine, profileId: lastProfile.id }
        : null;

  // «Detener» siempre disponible: la parada del supervisor es idempotente
  // (sirve igual para todos los motores: el supervisor es el mismo).
  const stop = useCallback(async () => {
    setStopError(null);
    try {
      await command("stop", runProfileId ?? "");
      if (mounted.current) setStartFailure(null);
    } catch (rejection) {
      if (mounted.current) setStopError(describeRejection(rejection, i18nRef.current));
    }
  }, [command, runProfileId, mounted]);

  const dismissFailure = useCallback(() => {
    setStartFailure(null);
    setObservedFailure(null);
  }, []);

  return {
    supported: !unsupported,
    /** ¿Ya se sabe si hay un último perfil que ofrecer? (sin recuerdo, o
     *  con la primera lectura de los almacenes terminada). */
    lastProfileResolved: lastLaunch === null || profilesSettled,
    active,
    /** Lo que hay en marcha es una prueba de velocidad, no un perfil. */
    testing: isSpeedTestRun(status),
    state,
    engine,
    profileName: runProfile?.name ?? null,
    /** Versión del motor en marcha (de la instalación del perfil). */
    engineVersion: runProfile?.engineVersion ?? null,
    modelLabel,
    plainState,
    pollExhausted,
    failure: startFailure ?? observedFailure,
    lastProfile,
    unreadable,
    runningId: active ? runProfileId : null,
    retryTarget,
    starting,
    stopError,
    start,
    stop,
    dismissFailure,
  };
}

export type RunningEngine = ReturnType<typeof useRunningEngine>;
