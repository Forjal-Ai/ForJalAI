/**
 * Asistente — paso 3: las configuraciones ya guardadas para el modelo y la
 * instalación elegidos, de cualquiera de los tres motores. Se parte de la más
 * reciente: puede llevar ajustes que la propuesta no tiene.
 */

import { useCallback, useEffect, useState } from "react";
import { llamaProfilesList } from "../../../lib/llamaService";
import { onProfilesChanged, profilesList } from "../../../lib/profiles";
import type { GuidedEngineId } from "../../../lib/strataGuided";
import { strataProfilesList } from "../../../lib/strataService";
import { useMounted } from "./useMounted";

export interface SavedSetup {
  id: string;
  name: string;
  /** `null` = lo decide el motor. */
  contextTokens: number | null;
}

interface Stored extends SavedSetup {
  /** Ejecutable (Basalt y llama.cpp) o carpeta de la instalación (Strata). */
  engineAt: string;
  /** Archivo del modelo, o el que lo describe (Strata). */
  modelAt: string;
  updatedAtMs: number;
}

export const samePath = (a: string, b: string): boolean =>
  a.replace(/\//g, "\\").toLowerCase() === b.replace(/\//g, "\\").toLowerCase();

async function storedSetups(engine: GuidedEngineId): Promise<Stored[]> {
  if (engine === "strata") {
    return (await strataProfilesList()).map(({ profile, updatedAtMs }) => ({
      ...profile,
      engineAt: profile.installRoot,
      modelAt: profile.runConfig,
      updatedAtMs,
    }));
  }
  if (engine === "llama-cpp") {
    return (await llamaProfilesList()).map(({ profile, updatedAtMs }) => {
      const context = profile.tuning?.maxContext;
      return {
        id: profile.id,
        name: profile.name,
        contextTokens: typeof context === "number" ? context : null,
        engineAt: profile.exePath,
        modelAt: profile.modelPath,
        updatedAtMs,
      };
    });
  }
  return (await profilesList()).map(({ profile, updatedAtMs }) => ({
    id: profile.id,
    name: profile.name,
    contextTokens: profile.maxContext,
    engineAt: profile.exePath,
    modelAt: profile.modelPath,
    updatedAtMs,
  }));
}

export interface SavedSetupsInput {
  /** El asistente está en el paso 2 o 3. */
  active: boolean;
  engineId: GuidedEngineId | null;
  engineAt: string | null;
  modelAt: string | null;
  /** ¿Hay una propuesta de ForJalAI para este modelo? */
  canPropose: boolean;
}

export function useSavedSetups({ active, engineId, engineAt, modelAt, canPropose }: SavedSetupsInput) {
  const mounted = useMounted();
  const [stored, setStored] = useState<{ engine: GuidedEngineId; setups: Stored[] } | null>(null);
  /** `undefined` = sin elegir (la más reciente); `null` = la propuesta. */
  const [picked, setPicked] = useState<string | null | undefined>(undefined);

  const load = useCallback(
    async (engine: GuidedEngineId) => {
      let setups: Stored[] = [];
      try {
        setups = await storedSetups(engine);
      } catch {
        // Sin la lista se puede seguir: se ofrece la propuesta.
      }
      if (mounted.current) setStored({ engine, setups });
    },
    [mounted],
  );
  useEffect(() => {
    if (!active || engineId === null) return;
    void load(engineId);
    return onProfilesChanged(() => void load(engineId));
  }, [active, engineId, load]);

  useEffect(() => setPicked(undefined), [engineId, engineAt, modelAt]);

  const setups: SavedSetup[] =
    stored === null || stored.engine !== engineId || engineAt === null || modelAt === null
      ? []
      : stored.setups
          .filter((item) => samePath(item.engineAt, engineAt) && samePath(item.modelAt, modelAt))
          .sort((a, b) => b.updatedAtMs - a.updatedAtMs);
  const saved =
    picked === null && canPropose ? null : (setups.find((item) => item.id === picked) ?? setups[0] ?? null);

  return { setups, saved, canPropose, pick: setPicked };
}

export type SavedSetups = ReturnType<typeof useSavedSetups>;
