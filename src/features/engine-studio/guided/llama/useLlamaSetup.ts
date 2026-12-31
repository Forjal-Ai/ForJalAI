/**
 * Asistente — rama llama.cpp (T6, fase 5b): los GGUF del equipo (paso 2) y la
 * configuración que propone ForJalAI para el elegido, con el candidato que da
 * Rust para el archivo (paso 3).
 */

import { useCallback, useEffect, useState } from "react";
import type { EngineInstallationDto } from "../../../../lib/engineInstallations";
import { LLAMA_DEFAULT_PORT } from "../../../../lib/llamaService";
import { modelInventory, type InventoryModelDto } from "../../../../lib/modelInventory";
import type { LlamaProfileValues } from "../../../../lib/profileEquivalence";
import type { GuidedEngineId } from "../../../../lib/strataGuided";
import { useMounted } from "../useMounted";
import { samePath } from "../useSavedSetups";

export interface LlamaSetupInput {
  stepsActive: boolean;
  step: number;
  engineId: GuidedEngineId | null;
  installation: EngineInstallationDto | null;
}

/** Perfil nuevo con la propuesta. */
export interface LlamaDraft {
  name: string;
  values: LlamaProfileValues;
}

export function useLlamaSetup({ stepsActive, step, engineId, installation }: LlamaSetupInput) {
  const mounted = useMounted();
  const mine = engineId === "llama-cpp";

  const [models, setModels] = useState<InventoryModelDto[] | null>(null);
  const [modelsError, setModelsError] = useState<unknown>(null);
  const [modelPath, setModelPath] = useState<string | null>(null);
  const [profileName, setProfileName] = useState<string | null>(null);
  const [context, setContextTokens] = useState<number | null>(null);
  const [port, setPort] = useState(LLAMA_DEFAULT_PORT);

  const load = useCallback(async () => {
    setModelsError(null);
    try {
      const inventory = await modelInventory();
      if (!mounted.current) return;
      setModels(inventory.models.filter((item) => item.engine === "llama-cpp" && !item.hidden));
    } catch (reason) {
      if (!mounted.current) return;
      setModels([]);
      setModelsError(reason);
    }
  }, [mounted]);

  useEffect(() => {
    if (stepsActive && step === 2 && mine && models === null) void load();
  }, [stepsActive, step, mine, models, load]);

  // Con uno solo no hay nada que elegir (como la instalación del paso 1).
  const only = models?.length === 1 ? models[0]! : null;
  const model =
    modelPath === null ? only : (models?.find((item) => samePath(item.path, modelPath)) ?? null);

  const exePath = installation?.exePath ?? null;
  /** Al cambiar, lo elegido en el paso 3 deja de corresponder. */
  const key = mine ? `${exePath}|${model?.path ?? ""}` : null;
  useEffect(() => {
    setProfileName(null);
    setContextTokens(null);
    setPort(LLAMA_DEFAULT_PORT);
  }, [key]);

  const candidate = model?.candidate ?? null;
  const contextTokens = context ?? candidate?.contextTokens ?? null;
  const version = installation?.version ?? null;
  const name =
    profileName ??
    (candidate === null
      ? ""
      : [candidate.engineName, ...(version === null ? [] : [version]), "·", candidate.label].join(" "));

  const draft: LlamaDraft | null =
    model === null || exePath === null || candidate === null
      ? null
      : {
          name,
          values: {
            exePath,
            modelPath: model.path,
            port,
            ...(contextTokens === null ? {} : { tuning: { maxContext: contextTokens } }),
          },
        };

  /** Recién descargado en el paso 2: queda elegido y se vuelve a buscar. */
  const modelDownloaded = useCallback(
    (path: string) => {
      setModelPath(path);
      void load();
    },
    [load],
  );

  return {
    models,
    modelsError,
    model,
    setModelPath,
    modelDownloaded,
    key,
    name,
    setProfileName,
    contextTokens,
    setContextTokens,
    port,
    setPort,
    draft,
    doesNotFit: model?.fit?.verdict === "doesNotFit",
    fitUnverified: model !== null && (model.fit === null || model.fit.verdict === "unverified"),
  };
}

export type LlamaSetup = ReturnType<typeof useLlamaSetup>;
