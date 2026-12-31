/**
 * Asistente — rama Basalt: modelo del paso 2 (descubrimiento de solo
 * lectura o archivo elegido con el diálogo seguro) y sugerencia del paso 3
 * (`guided_setup_suggest`) con su borrador editable (modo avanzado).
 */

import { useCallback, useEffect, useRef, useState } from "react";
import {
  asGuidedSetupError,
  guidedModelsScan,
  guidedSetupSuggest,
  type GuidedModelDto,
  type GuidedSetupFailure,
  type GuidedSuggestionDto,
} from "../../../../lib/guidedSetup";
import { describeRejection, type EngineProfileDto } from "../../../../lib/profiles";
import { pickModelDirectories, pickPath } from "../../../../lib/filePicker";
import { uiText, type UiTextDto } from "../../../../lib/uiText";
import type { GuidedEngineId } from "../../../../lib/strataGuided";
import { modelInventory, type InventoryModelDto } from "../../../../lib/modelInventory";
import { useMounted } from "../useMounted";
import { samePath } from "../useSavedSetups";
import { useI18n } from "../../../../i18n/I18nProvider";

export interface BasaltSetupInput {
  /** El asistente está en la fase de pasos (runtime disponible, visible). */
  stepsActive: boolean;
  step: number;
  engineId: GuidedEngineId | null;
  exePath: string | null;
  /** Clave de la elección de Strata: al cambiar, la propuesta se descarta. */
  strataKey: string | null;
}

export function useBasaltSetup({ stepsActive, step, engineId, exePath, strataKey }: BasaltSetupInput) {
  const mounted = useMounted();
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;

  // Paso 2 — modelo.
  const [models, setModels] = useState<GuidedModelDto[] | null>(null);
  /** Lo que Modelos sabe de esos archivos: nombre y si caben. */
  const [inventory, setInventory] = useState<InventoryModelDto[]>([]);
  // Error del descubrimiento: una frase ya escrita, o los avisos parciales
  // con código, que se redactan al pintar (siguen el cambio de idioma).
  const [modelsProblem, setModelsError] = useState<string | UiTextDto[] | null>(null);
  const modelsError = Array.isArray(modelsProblem)
    ? modelsProblem.map((warning) => uiText(warning, i18n)).join(" ")
    : modelsProblem;
  const [modelPath, setModelPath] = useState<string | null>(null);

  // Paso 3 — sugerencia + borrador editable (modo avanzado).
  const [suggesting, setSuggesting] = useState(false);
  const [suggestion, setSuggestion] = useState<GuidedSuggestionDto | null>(null);
  const [suggestError, setSuggestError] = useState<GuidedSetupFailure | null>(null);
  const [draft, setDraft] = useState<EngineProfileDto | null>(null);

  /** Limpia la rama (al elegir una instalación de Strata no se mezcla un
   *  ejecutable de Basalt con su modelo). */
  const clearModels = useCallback(() => {
    setModels(null);
    setModelsError(null);
    setModelPath(null);
  }, []);

  // Paso 2: modelos descubiertos (solo lectura, mismo ámbito que el
  // descubrimiento de instalaciones).
  const scanModels = useCallback(
    async (folders: string[] | null) => {
      setModelsError(null);
      try {
        const report = await guidedModelsScan(folders);
        if (!mounted.current) return;
        setModels(report.models);
        // Con uno solo no hay nada que elegir.
        if (report.models.length === 1) setModelPath((now) => now ?? report.models[0]!.path);
        // Es comodidad: sin ello salen el nombre del archivo y el tamaño.
        void modelInventory().then(
          (all) => mounted.current && setInventory(all.models),
          () => undefined,
        );
        if (report.warnings.length > 0) {
          // Los avisos parciales se declaran (nunca descartan lo encontrado).
          setModelsError(report.warnings.map((warning) => warning.message));
        }
      } catch (rejection) {
        if (!mounted.current) return;
        setModels([]);
        setModelsError(describeRejection(rejection, i18nRef.current));
      }
    },
    [mounted],
  );

  useEffect(() => {
    if (!stepsActive || step !== 2) return;
    if (engineId !== "basalt") return; // la rama Strata tiene su propia carga
    if (models === null && modelsError === null) {
      void scanModels(null);
    }
  }, [stepsActive, step, engineId, models, modelsError, scanModels]);

  // Paso 3: la sugerencia se pide cuando hay instalación y modelo elegidos.
  // Secuencia de petición (ref): cada pedido nuevo invalida a los anteriores
  // SIN que la limpieza del efecto invalide su propia respuesta (el
  // «Consultando» propio re-disparaba el efecto y colgaba la promesa).
  const suggestSeq = useRef(0);
  useEffect(() => {
    if (!stepsActive || step !== 3) return;
    if (engineId !== "basalt") return;
    if (exePath === null || modelPath === null) return;
    if (suggestion !== null || suggestError !== null) return;
    const seq = ++suggestSeq.current;
    setSuggesting(true);
    setSuggestError(null);
    guidedSetupSuggest(exePath, modelPath)
      .then((result) => {
        if (seq !== suggestSeq.current || !mounted.current) return;
        setSuggestion(result);
        setDraft(result.profile);
      })
      .catch((rejection: unknown) => {
        if (seq !== suggestSeq.current || !mounted.current) return;
        const error = asGuidedSetupError(rejection);
        setSuggestError(
          error ?? {
            code: "internalError",
            message: describeRejection(rejection, i18nRef.current),
          },
        );
      })
      .finally(() => {
        if (seq === suggestSeq.current && mounted.current) setSuggesting(false);
      });
  }, [stepsActive, step, engineId, exePath, modelPath, suggestion, suggestError, mounted]);

  // Al cambiar la instalación o el modelo, la sugerencia anterior deja de
  // corresponder: se descarta y se volverá a pedir.
  useEffect(() => {
    setSuggestion(null);
    setSuggestError(null);
    setDraft(null);
  }, [exePath, modelPath, engineId, strataKey]);

  const pickModelManually = useCallback(async () => {
    try {
      const picked = await pickPath("basaltModel", modelPath ?? undefined, i18nRef.current);
      if (picked !== null && mounted.current) setModelPath(picked);
    } catch {
      if (mounted.current) {
        setModelsError(i18nRef.current.t.guided.pickerFailedModel);
      }
    }
  }, [modelPath, mounted]);

  const scanModelFolders = useCallback(async () => {
    try {
      const folders = await pickModelDirectories(i18nRef.current);
      if (folders === null || !mounted.current) return;
      setModels(null);
      await scanModels(folders);
    } catch {
      if (mounted.current) {
        setModelsError(i18nRef.current.t.guided.pickerFailedFolders);
      }
    }
  }, [mounted, scanModels]);

  /** Recién descargado en el paso 2: queda elegido y se vuelve a buscar. */
  const modelDownloaded = useCallback(
    (path: string) => {
      setModelPath(path);
      void scanModels(null);
    },
    [scanModels],
  );

  const known = (path: string) =>
    inventory.find((item) => item.engine === "basalt" && samePath(item.path, path)) ?? null;

  /** Edición del borrador (solo modo avanzado). */
  const updateDraft = useCallback((patch: Partial<EngineProfileDto>) => {
    setDraft((current) => (current === null ? current : { ...current, ...patch }));
  }, []);

  return {
    models,
    known,
    inventory,
    modelsError,
    modelPath,
    setModelPath,
    clearModels,
    pickModelManually,
    scanModelFolders,
    modelDownloaded,
    suggesting,
    suggestion,
    suggestError,
    setSuggestError,
    draft,
    updateDraft,
    /** ¿El veredicto dice CLARAMENTE que no cabe? (el veredicto del plan es
     *  la autoridad única del encaje; `fit.fits` se alinea con él). */
    doesNotFit: suggestion !== null && !suggestion.fit.fits,
  };
}

export type BasaltSetup = ReturnType<typeof useBasaltSetup>;
