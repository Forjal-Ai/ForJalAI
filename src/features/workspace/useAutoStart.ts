/**
 * El motor arranca solo (T10, fase 2). Al abrir ForJalAI lo hace `EngineSession` con el último
 * modelo que se usó; esto es para quien ha preparado uno y todavía no lo ha arrancado nunca:
 * al entrar en el Chat o en Programar, si es el único, se carga.
 *
 * Una vez, y solo si en esta sesión no ha habido ninguno: el que se para a mano se queda
 * parado.
 */
import { useEffect, useRef } from "react";
import { readLastLaunch } from "../../lib/lastLaunch";
import { usePreferences } from "../../lib/preferences";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { choiceOf, type ModelSwitch } from "./useModelSwitch";

export function useAutoStart(models: ModelSwitch, canLoad: boolean): void {
  const { autoStart } = usePreferences();
  const { status } = useSupervisorStatus();
  const tried = useRef(false);
  const { suggested, use, settled } = models;
  const fresh = status !== null && status.state === "stopped" && status.generation === 0;
  useEffect(() => {
    if (!autoStart || !fresh || !canLoad || !settled || suggested === null || tried.current) return;
    // Del último que se usó se encarga `EngineSession`.
    if (readLastLaunch() !== null) return;
    tried.current = true;
    void use(choiceOf(suggested), { automatic: true });
  }, [autoStart, fresh, canLoad, settled, suggested, use]);
}
