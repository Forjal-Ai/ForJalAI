/**
 * Lo que la app hace por su cuenta con el motor, se mire la página que se mire
 * (T6, fase 5d). Se monta una vez, en `App`, y no pinta nada:
 *
 * - «Arrancar el motor al abrir» (Ajustes; de fábrica, sí, desde T10, fase 2), con el
 *   último modelo que se usó. Se decide una sola vez, con la primera lectura del supervisor: si hay o ha habido un
 *   motor en marcha, no se toca. Si no puede arrancar, o si el motor no es para la
 *   tarjeta de este equipo (T11), el chat queda como siempre, con el botón para
 *   cargarlo, que explica el motivo.
 * - Recordar cuál fue el último modelo y cuánto tardó en poder usarse.
 * - Avisar de que uno de llama.cpp acaba de arrancar: puede haber pasado a la versión
 *   nueva, y las listas dicen cuál usa cada uno (T16).
 * - Al volver a la ventana, mirar una vez si el motor sigue en marcha: con el
 *   modelo listo nadie lo sondea (en reposo no se gasta nada) y puede haberse
 *   parado solo.
 */
import { useEffect, useRef } from "react";
import { readLastLaunch, writeLastLaunch } from "./lastLaunch";
import { useManagedEngineStatus } from "./managedEngineStatus";
import { usePreferences } from "./preferences";
import { notifyProfilesChanged } from "./profiles";
import { SPEED_TEST_RUN_ID } from "./speedTest";
import { startProfile } from "./startProfile";
import { recordStart } from "./startTimes";
import { isChatModelReadyNow } from "./supervisor";
import { useSupervisorStatus } from "./supervisorStatus";

export function EngineSession(): null {
  const { autoStart } = usePreferences();
  const { status, command, publish, refresh } = useSupervisorStatus();
  const { result } = useManagedEngineStatus();

  const ready = status?.state === "ready";
  useEffect(() => {
    if (!ready) return undefined;
    const look = () => void refresh();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [ready, refresh]);

  const decided = useRef(false);
  useEffect(() => {
    if (status === null || decided.current) return;
    decided.current = true;
    const last = readLastLaunch();
    if (!autoStart || last === null || status.state !== "stopped" || status.generation !== 0) return;
    startProfile(last, { command, publish }, { automatic: true }).catch(() => undefined);
  }, [status, autoStart, command, publish]);

  /** Arranque que se está viendo: solo se mide si se ha visto empezar. */
  const start = useRef<{ generation: number; at: number } | null>(null);
  useEffect(() => {
    if (status?.state !== "starting" || start.current?.generation === status.generation) return;
    start.current = { generation: status.generation, at: Date.now() - (status.uptimeMs ?? 0) };
  }, [status]);

  const generation = result?.generation ?? null;
  const engine = result?.engine ?? null;
  const profileId = result?.profileId === SPEED_TEST_RUN_ID ? null : (result?.profileId ?? null);
  const usable = result?.serviceVerified === true && result.models.some(isChatModelReadyNow);
  useEffect(() => {
    if (engine === null || profileId === null) return;
    writeLastLaunch({ engine, profileId });
    if (!usable || start.current?.generation !== generation) return;
    recordStart(profileId, Date.now() - start.current.at);
    start.current = null;
  }, [engine, profileId, usable, generation]);

  const moved = usable && engine === "llama-cpp";
  useEffect(() => {
    if (moved) notifyProfilesChanged();
  }, [moved, generation]);

  return null;
}
