/**
 * Cambiar de modelo desde el chat (T6, fase 5d): las configuraciones guardadas
 * y el paso de una a otra.
 *
 * El orden importa. Primero se mira que la elegida siga teniendo sus archivos
 * y solo entonces se para la que hay: un cambio que no puede salir bien no deja
 * sin modelo. Que quepa en la memoria lo comprueba Rust al arrancarla (decisión
 * 106), con la anterior ya fuera.
 *
 * El cambio vive en `keptState`: sigue adelante, y su fallo espera, aunque se
 * vaya a otra sección.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useI18n } from "../../i18n/I18nProvider";
import { useKeptState } from "../../lib/keptState";
import { readLastLaunch, type LastLaunch } from "../../lib/lastLaunch";
import type { StartOptions } from "../../lib/llamaService";
import { describeRejection } from "../../lib/profiles";
import { isSpeedTestRun } from "../../lib/speedTest";
import { shortageOf } from "../../lib/room";
import { SLOW_START, acceptedSlowStart, slowStartOf, type SlowStart } from "../../lib/slowStart";
import { startProfile } from "../../lib/startProfile";
import { asStrataCommandError } from "../../lib/strataModels";
import type { ManagedEngineKindDto } from "../../lib/supervisor";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { uiText } from "../../lib/uiText";
import { observeRunFailure } from "../engine-studio/guided/useGuidedLaunch";
import { profileIssues } from "../engine-studio/profileIssues";
import { useKnownProfiles, type KnownProfile } from "../engine-studio/useKnownProfiles";

/** Una configuración a la que cambiar, con el nombre de su modelo. */
export interface ModelChoice extends LastLaunch {
  readonly model: string;
}

/** El arranque ya está aceptado y su estado, sin pintar todavía: `keptState`
 *  avisa antes que React. Pasado este margen, lo de «parado» es verdad. */
const PUBLISH_GAP_MS = 1_000;

/** El supervisor lo dio por disponible antes de que terminara. */
const ENDED_WHILE_READY = "supervisor.last.endedReady";

interface Attempt {
  readonly choice: ModelChoice;
  /** Se cargaba para que viera imágenes (T13). */
  readonly images: boolean;
  /** Qué arranque es, según el supervisor; `null` = ninguno, o no se sabe. */
  readonly run: number | null;
  /** Lo que se paró para cambiar; `null` si no había nada o sigue en marcha. */
  readonly stopped: ModelChoice | null;
  readonly phase: "working" | "started" | "failed";
  readonly message: string | null;
  /** Memoria que faltaba, en bytes; `null` = falló por otra cosa (T12). */
  readonly shortage: number | null;
  /** No es un fallo: va a ir muy despacio y falta decir que sí (decisión 199). */
  readonly slow: SlowStart | null;
  /** Había otro en marcha al pedirlo: es un cambio, no una primera carga. */
  readonly replaces: boolean;
  /** Falló sin llegar a parar lo que había. */
  readonly untouched: boolean;
  /** Cuándo se aceptó el arranque (epoch ms). */
  readonly startedAt: number;
}

export interface ModelFailure {
  readonly choice: ModelChoice;
  readonly message: string;
  /** Memoria que faltaba, en bytes; `null` = falló por otra cosa (T12). */
  readonly shortage: number | null;
  /** No es un fallo: va a ir muy despacio y falta decir que sí (decisión 199). */
  readonly slow: SlowStart | null;
  /** Ya funcionaba y se ha parado solo: se puede volver a cargar tal cual. */
  readonly died: boolean;
  /** El modelo que se paró para probar este: se puede volver a él. */
  readonly previous: ModelChoice | null;
}

export interface UseOptions extends StartOptions {
  /** No arranca y ya se está diciendo por qué: lo que lo esperaba tiene que dejar de
   *  esperarlo. */
  readonly onExplained?: () => void;
}

export const choiceOf = ({ engine, id, model }: KnownProfile): ModelChoice => ({
  engine,
  profileId: id,
  model,
});

export function useModelSwitch({
  enabled,
  eager,
  engine,
}: {
  /** `false` en la ventana experimental y fuera del escritorio. */
  enabled: boolean;
  /** Leer las configuraciones ya, sin esperar a que haga falta la lista. */
  eager: boolean;
  /** Motor de la ejecución, según el servicio. */
  engine: ManagedEngineKindDto | null;
}) {
  const i18n = useI18n();
  const { status, command, publish } = useSupervisorStatus();
  const latest = useRef({ status, i18n, offered: null as string | null });

  // Con un modelo ya cargado, la lista no hace falta hasta abrir el menú.
  const [asked, setAsked] = useState(false);
  const unloaded = status !== null && status.state !== "ready";
  const { profiles, settled } = useKnownProfiles(enabled && (eager || asked || unloaded));

  const active = status?.active === true;
  const testing = isSpeedTestRun(status);
  const current = profiles.find((profile) => profile.id === status?.profileId) ?? null;
  const remembered = useMemo(() => (active ? null : readLastLaunch()), [active]);
  // Con una sola configuración no hay nada que elegir.
  const suggested =
    profiles.find((profile) => profile.id === remembered?.profileId) ??
    (profiles.length === 1 ? profiles[0]! : null);
  latest.current = { status, i18n, offered: suggested?.id ?? null };

  const [attempt, setAttempt] = useKeptState<Attempt | null>("chat.modelSwitch", null);

  const use = useCallback(
    async (
      choice: ModelChoice,
      { automatic = false, images = false, onExplained }: UseOptions = {},
    ): Promise<void> => {
      const running = profiles.find((profile) => profile.id === latest.current.status?.profileId);
      const replaces = latest.current.status?.active === true;
      let taken = false;
      setAttempt((other) => {
        taken = other?.phase !== "working";
        return taken
          ? {
              choice,
              images,
              run: null,
              stopped: null,
              phase: "working",
              message: null,
              shortage: null,
              slow: null,
              replaces,
              untouched: false,
              startedAt: 0,
            }
          : other;
      });
      if (!taken) return;
      const fail = (
        message: string,
        stopped: ModelChoice | null,
        untouched: boolean,
        { shortage = null, slow = null }: Partial<Pick<Attempt, "shortage" | "slow">> = {},
      ): void =>
        setAttempt({
          choice,
          images,
          run: null,
          stopped,
          phase: "failed",
          message,
          shortage,
          slow,
          replaces,
          untouched,
          startedAt: 0,
        });

      const profile = profiles.find((item) => item.id === choice.profileId);
      // Si no se puede comprobar, no se afirma nada: lo dirá el arranque.
      const issues = profile === undefined ? [] : await profileIssues(profile).catch(() => []);
      const { i18n: language } = latest.current;
      const blocking = issues.find((issue) => issue.severity === "error");
      if (blocking !== undefined) {
        fail(uiText(blocking.message, language), null, latest.current.status?.active === true);
        return;
      }
      // Si se va a leer del disco, se pregunta antes de parar el que hay.
      const warning = issues.find(({ code }) => code === SLOW_START);
      if (warning !== undefined && warning.message.code !== acceptedSlowStart(choice.profileId)) {
        fail(uiText(warning.message, language), null, latest.current.status?.active === true, {
          slow: { profileId: choice.profileId, warning: warning.message.code },
        });
        return;
      }
      let stopped: ModelChoice | null = null;
      try {
        if (latest.current.status?.active === true) {
          await command("stop", "");
          if (running !== undefined) stopped = choiceOf(running);
        }
        const run = await startProfile(choice, { command, publish }, { automatic, images });
        setAttempt({
          choice,
          images,
          run,
          stopped,
          phase: "started",
          message: null,
          shortage: null,
          slow: null,
          replaces,
          untouched: false,
          startedAt: Date.now(),
        });
      } catch (rejection) {
        // El motor no es para la tarjeta de este equipo. Si es el de «Tu motor», ahí ya está el
        // porqué y el botón que lo arregla: un fallo encima lo taparía (T11).
        const explained = automatic || (!replaces && choice.profileId === latest.current.offered);
        if (explained && asStrataCommandError(rejection).code === "wrongCard") {
          // Antes de soltarlo: si no, se volvería a pedir enseguida.
          onExplained?.();
          setAttempt(null);
          return;
        }
        fail(describeRejection(rejection, language), stopped, false, {
          shortage: shortageOf(rejection),
          slow: slowStartOf(rejection, choice.profileId),
        });
      }
    },
    [profiles, setAttempt, command, publish],
  );

  // Aceptar el arranque no es arrancar: si el motor se cae después, se lee por
  // qué (una vez por ejecución).
  const [observed, setObserved] = useState<string | null>(null);
  const errored = enabled && status?.state === "error" && status.profileId !== null && !testing;
  const generation = status?.generation ?? 0;
  useEffect(() => {
    setObserved(null);
    const seen = latest.current;
    if (!errored || seen.status === null) return;
    let alive = true;
    void observeRunFailure(seen.status, engine, seen.i18n).then((failure) => {
      if (alive) setObserved(failure.message);
    });
    return () => {
      alive = false;
    };
  }, [errored, generation, engine]);

  const working =
    attempt?.phase === "working" ||
    (attempt?.phase === "started" &&
      status?.state === "stopped" &&
      Date.now() - attempt.startedAt < PUBLISH_GAP_MS);

  const died = errored && status.lastError?.code === ENDED_WHILE_READY;
  // Con otro intento en marcha, el fallo anterior ya no cuenta. Tampoco el de un
  // cambio que no llegó a tocar lo que había, si eso se ha parado después.
  let failure: ModelFailure | null = null;
  if (attempt?.phase === "failed" && (attempt.untouched ? !died : !active)) {
    failure = {
      choice: attempt.choice,
      message: attempt.message ?? "",
      shortage: attempt.shortage,
      slow: attempt.slow,
      died: false,
      previous: attempt.stopped,
    };
  } else if (!working && errored && current !== null) {
    const own = attempt?.phase === "started" && attempt.choice.profileId === current.id;
    const message = died && status.lastError !== null ? uiText(status.lastError, i18n) : observed;
    if (message !== null) {
      failure = {
        choice: choiceOf(current),
        message,
        shortage: null,
        slow: null,
        died,
        previous: own && !died ? attempt.stopped : null,
      };
    }
  }

  // Reiniciado desde otro sitio, el que hay en marcha ya no es el que se cargó para ver.
  const isOther = attempt?.phase === "started" && active && status.generation !== attempt.run;
  return {
    profiles,
    /** Ya se sabe qué configuraciones hay. */
    settled,
    current,
    /** La que se ofrece con el motor parado: la última que se usó o la única. */
    suggested: active ? null : suggested,
    testing,
    /** Lo que se está poniendo en marcha por orden del chat. */
    pending: working && attempt !== null ? attempt.choice : null,
    /** Lo que se está poniendo en marcha sustituye a otro. */
    replacing: working && attempt?.replaces === true,
    /** El último que se ha cargado para que viera imágenes (T13), y si aún está en ello. */
    forImages:
      attempt?.images === true && !isOther
        ? { profileId: attempt.choice.profileId, working }
        : null,
    failure,
    use,
    /** Hace falta la lista: se va a enseñar. */
    ask: useCallback(() => setAsked(true), []),
    dismiss: useCallback(() => {
      setAttempt(null);
      setObserved(null);
    }, [setAttempt]),
  };
}

export type ModelSwitch = ReturnType<typeof useModelSwitch>;
