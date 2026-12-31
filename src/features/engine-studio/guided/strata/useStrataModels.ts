/**
 * Asistente — rama Strata, paso 2: modelos YA presentes (escaneo de solo
 * lectura `strata_models_scan`) + catálogo documentado con encaje, y la
 * elección del modelo (presente o recién descargado).
 */

import { useCallback, useEffect, useRef, useState } from "react";
import type { EngineInstallationDto } from "../../../../lib/engineInstallations";
import {
  asStrataCommandError,
  strataModelCatalog,
  strataModelsScan,
  type StrataModelCatalogReportDto,
  type StrataModelsScanReportDto,
  type StrataRunConfigDto,
} from "../../../../lib/strataModels";
import {
  groupStrataCatalogRows,
  presentFit,
  resolveStrataRunConfigRow,
  strataInstallRootFromExe,
  type GuidedEngineId,
} from "../../../../lib/strataGuided";
import { uiText, type UiTextDto } from "../../../../lib/uiText";
import { useI18n } from "../../../../i18n/I18nProvider";
import type { StrataModelChoice } from "../labels";
import { useMounted } from "../useMounted";
import { errorText } from "../../../../lib/contractError";

export interface StrataModelsInput {
  stepsActive: boolean;
  step: number;
  engineId: GuidedEngineId | null;
  strataInstallation: EngineInstallationDto | null;
}

export function useStrataModels({ stepsActive, step, engineId, strataInstallation }: StrataModelsInput) {
  const mounted = useMounted();
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  const [strataScan, setStrataScan] = useState<StrataModelsScanReportDto | null>(null);
  // Como en Basalt: los avisos con código se redactan al pintar.
  const [scanProblem, setStrataScanError] = useState<string | UiTextDto[] | null>(null);
  const strataScanError = Array.isArray(scanProblem)
    ? scanProblem.map((warning) => uiText(warning, i18n)).join(" ")
    : scanProblem;
  const [strataCatalog, setStrataCatalog] = useState<StrataModelCatalogReportDto | null>(null);
  const [strataCatalogError, setStrataCatalogError] = useState<string | null>(null);
  const [strataChoice, setStrataChoice] = useState<StrataModelChoice | null>(null);

  // Modelos ya presentes (escaneo de solo lectura) + catálogo documentado
  // con encaje (cifras del backend; la interfaz solo las muestra). Se piden
  // juntos una vez; los errores se declaran por separado (uno no descarta
  // al otro).
  const loadStrataStep2 = useCallback(async () => {
    setStrataScanError(null);
    setStrataCatalogError(null);
    try {
      const report = await strataModelsScan();
      if (!mounted.current) return;
      setStrataScan(report);
      if (report.warnings.length > 0) {
        // Los avisos parciales se declaran (nunca descartan lo encontrado).
        setStrataScanError(report.warnings);
      }
    } catch (rejection) {
      if (!mounted.current) return;
      setStrataScan(null);
      setStrataScanError(errorText(asStrataCommandError(rejection), i18nRef.current));
    }
    try {
      const catalog = await strataModelCatalog(true);
      if (!mounted.current) return;
      setStrataCatalog(catalog);
    } catch (rejection) {
      if (!mounted.current) return;
      setStrataCatalog(null);
      setStrataCatalogError(errorText(asStrataCommandError(rejection), i18nRef.current));
    }
  }, [mounted]);

  useEffect(() => {
    if (!stepsActive || step !== 2) return;
    if (engineId !== "strata") return;
    if (strataScan === null && strataScanError === null) {
      void loadStrataStep2();
    }
  }, [stepsActive, step, engineId, strataScan, strataScanError, loadStrataStep2]);

  // Si el catálogo llega DESPUÉS de elegir un modelo ya presente (o cambia),
  // su identificación se recalcula: la elección no se queda huérfana de una
  // carga tardía del catálogo. La clave de la propuesta (familia/modelo/ruta)
  // solo cambia si la identificación cambia de verdad.
  useEffect(() => {
    setStrataChoice((current) => {
      if (current === null || current.origin !== "existing") return current;
      const row = resolveStrataRunConfigRow(current.runConfig, strataCatalog?.rows ?? []);
      if (
        current.row !== null &&
        row !== null &&
        current.row.family === row.family &&
        current.row.model === row.model
      ) {
        return current;
      }
      return { ...current, row };
    });
  }, [strataCatalog]);

  /** Elige un modelo YA presente (run config del escaneo). La familia/modelo
   *  se recuperan por coincidencia exacta con el catálogo documentado; sin
   *  identificación única NO se puede proponer su configuración (se DECLARA). */
  const chooseExisting = useCallback(
    (runConfig: StrataRunConfigDto) => {
      const rows = strataCatalog?.rows ?? [];
      setStrataChoice({
        origin: "existing",
        runConfig,
        row: resolveStrataRunConfigRow(runConfig, rows),
        runConfigPath: runConfig.path,
      });
    },
    [strataCatalog],
  );

  // Con uno solo (y reconocido) no hay nada que elegir.
  useEffect(() => {
    if (engineId !== "strata" || strataChoice !== null || strataCatalog === null) return;
    const only = strataScan?.runConfigs.length === 1 ? strataScan.runConfigs[0]! : null;
    if (only !== null && resolveStrataRunConfigRow(only, strataCatalog.rows) !== null) chooseExisting(only);
  }, [engineId, strataChoice, strataScan, strataCatalog, chooseExisting]);

  /** Raíz de la instalación de Strata derivada del lanzador detectado
   *  (`bin\strata.cmd`); `null` = no derivable (se DECLARA, no se adivina). */
  const installRoot =
    strataInstallation !== null ? strataInstallRootFromExe(strataInstallation.exePath) : null;
  /** La descarga solo está disponible para instalaciones de Strata creadas
   *  por la app (el backend localiza el recibo; las ajenas se rechazan). */
  const downloadAvailable =
    strataInstallation !== null && strataInstallation.source === "appInstallation";
  /** Elección usable: fila identificada del catálogo + raíz derivable. */
  const choiceUsable =
    strataChoice !== null &&
    strataChoice.row !== null &&
    installRoot !== null &&
    (strataChoice.origin === "downloaded" || strataChoice.runConfigPath.length > 0);
  /** ¿El modelo elegido CLARAMENTE no cabe? (sencillo sin botón; avanzado
   *  con casilla). */
  const verdict =
    strataChoice === null || strataChoice.row === null ? null : presentFit(strataChoice.row).verdict;
  const doesNotFit = verdict === "doesNotFit";
  /** ¿El encaje del modelo elegido quedó SIN VERIFICAR? (se declara). */
  const fitUnverified = verdict === "unverified";
  /** Grupos del catálogo documentado: los que caben primero (ordenados por
   *  tamaño), los sin verificar después y los que no caben al final (la
   *  interfaz los pliega). */
  const catalogGroups = groupStrataCatalogRows(strataCatalog?.rows ?? []);

  return {
    strataScan,
    setStrataScan,
    strataScanError,
    strataCatalog,
    strataCatalogError,
    strataChoice,
    setStrataChoice,
    chooseExisting,
    installRoot,
    downloadAvailable,
    choiceUsable,
    doesNotFit,
    fitUnverified,
    catalogGroups,
  };
}

export type StrataModels = ReturnType<typeof useStrataModels>;
