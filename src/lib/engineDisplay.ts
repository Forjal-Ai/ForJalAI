/**
 * Nombres llanos para «Tu motor» (T1.8): el modelo con la etiqueta legible
 * del catálogo documentado de Strata («Inkling-2-Mini GSQ-RCO-IQ3_S» en vez
 * de «inkling-2-mini-gsq-rco-iq3_s») y la versión del motor sacada de la
 * instalación a la que apunta el perfil (nunca del nombre del perfil, que
 * se puede editar). Funciones puras: sin coincidencia, no se adivina.
 */

import type { EngineInstallationDto } from "./engineInstallations";
import type { StrataCatalogRowDto } from "./strataModels";
import type { LastLaunchEngine } from "./lastLaunch";
import { guidedEngineLabel, strataInstallRootFromExe } from "./strataGuided";

/** Fila del catálogo con exactamente esa familia y ese modelo. */
export function strataCatalogLabel(
  rows: readonly StrataCatalogRowDto[] | null,
  family: string,
  model: string,
): string | null {
  return rows?.find((row) => row.family === family && row.model === model)?.label ?? null;
}

/**
 * Etiqueta del catálogo para el `modelId` que declara Strata en su ciclo de
 * vida. Strata lo compone como `familia-modelo` en minúsculas (p. ej.
 * `inkling-2-mini-gsq-rco-iq3_s`); también se acepta la propia etiqueta.
 */
export function strataLabelForModelId(
  rows: readonly StrataCatalogRowDto[] | null,
  modelId: string,
): string | null {
  const wanted = modelId.toLowerCase();
  return (
    rows?.find(
      (row) =>
        `${row.family}-${row.model}`.toLowerCase() === wanted || row.label.toLowerCase() === wanted,
    )?.label ?? null
  );
}

function samePath(a: string, b: string): boolean {
  return a.replace(/\//g, "\\").toLowerCase() === b.replace(/\//g, "\\").toLowerCase();
}

/** Versión de la instalación de Basalt o de llama.cpp cuyo ejecutable usa el perfil. */
export function exeVersion(
  installations: readonly EngineInstallationDto[] | null,
  engine: "basalt" | "llama-cpp",
  exePath: string,
): string | null {
  return (
    installations?.find(
      (installation) => installation.engineId === engine && samePath(installation.exePath, exePath),
    )?.version ?? null
  );
}

/** Versión de la instalación de Strata cuya raíz usa el perfil. */
export function strataProfileVersion(
  installations: readonly EngineInstallationDto[] | null,
  installRoot: string,
): string | null {
  return (
    installations?.find((installation) => {
      if (installation.engineId !== "strata") return false;
      const root = strataInstallRootFromExe(installation.exePath);
      return root !== null && samePath(root, installRoot);
    })?.version ?? null
  );
}

/** Modelo de Basalt legible: nombre del archivo sin carpeta ni `.basalt`. */
export function basaltModelLabel(modelPath: string): string {
  const file = modelPath.split(/[\\/]/).pop() ?? modelPath;
  return file.replace(/\.basalt$/i, "");
}

/** Modelo GGUF legible: nombre del archivo sin carpeta, `.gguf` ni número de
 *  parte. */
export function ggufModelLabel(modelPath: string): string {
  const file = modelPath.split(/[\\/]/).pop() ?? modelPath;
  return file.replace(/\.gguf$/i, "").replace(/-\d{5}-of-\d{5}$/, "");
}

/** «Strata 0.2.29» (o solo «Strata» sin versión conocida). */
export function engineWithVersion(engineName: string, version: string | null): string {
  return version === null ? engineName : `${engineName} ${version}`;
}

/**
 * Nombre llano de un perfil, igual en todas partes (T1.8, ajuste 12):
 * «Inkling-2-Mini GSQ-RCO-IQ3_S (Strata 0.2.29)». Nunca repite el motor
 * («Strata · Strata 0.2.29 · …»).
 */
export function profileTitle(profile: {
  engine: LastLaunchEngine;
  model: string;
  engineVersion: string | null;
}): string {
  return `${profile.model} (${engineWithVersion(guidedEngineLabel(profile.engine), profile.engineVersion)})`;
}
