/**
 * Asistente «Configurar y arrancar» — tipos, opciones y etiquetas
 * compartidas por sus piezas (paso 1, propuesta de Basalt y de Strata,
 * fallo de arranque).
 */

import type { SelectOption } from "../../../components";
import type { FitVerdictDto, PlanLevelDto } from "../../../lib/guidedSetup";
import type { EngineInstallationDto } from "../../../lib/engineInstallations";
import type { ValidationIssueDto } from "../../../lib/profiles";
import type { ManagedRunDiagnosticsDto, ManagedRunLogsDto } from "../../../lib/supervisor";
import type { StrataCatalogRowDto, StrataRunConfigDto } from "../../../lib/strataModels";
import { ES, type I18n } from "../../../i18n";

/** Fase del asistente: pasos de configuración o fallo de arranque (la
 *  ejecución en marcha la muestra «Tu motor»). */
export type Phase = "steps" | "failed";

/** Fallo de arranque con su diagnóstico declarado (o el motivo de no tenerlo). */
export interface Failure {
  message: string;
  code: string | null;
  /** No es un fallo: va a ir muy despacio y falta decir que sí. El código del
   *  aviso (decisión 199). */
  slow: string | null;
  /** Memoria que faltaba, en bytes; `null` = es otra cosa. */
  shortage: number | null;
  issues: ValidationIssueDto[];
  diagnostics: ManagedRunDiagnosticsDto | null;
  diagnosticsError: string | null;
  /** Las ÚLTIMAS líneas reales (saneadas y redactadas) del registro de la
   *  ejecución, para el modo avanzado (el diagnóstico cita la evidencia por
   *  secuencia pero no lleva el texto); `null` = no se pudo leer (el motivo
   *  se declara en `logsError`). */
  logs: ManagedRunLogsDto | null;
  /** Motivo declarado de no tener las líneas reales (nunca se simulan). */
  logsError: string | null;
  /** Strata: frase llana del fallo compuesta por el backend
   *  (`strata_service_status`: `failure.phrase`); `null` = sin ella (el
   *  mensaje del rechazo o del supervisor se usa tal cual). */
  strataPhrase: string | null;
  /** Strata: fase declarada por el evento `failed` (avanzado). */
  strataPhase: string | null;
  /** Strata: código de salida del fallo (avanzado). */
  strataExitCode: number | null;
}

/** Elección de modelo del paso 2 con Strata: un modelo YA presente (run
 *  config del escaneo; `row` = fila del catálogo documentado que lo
 *  identifica, `null` = no identificable) o recién descargado (la descarga
 *  informa la ruta del archivo que lo describe). */
export type StrataModelChoice =
  | {
      origin: "existing";
      runConfig: StrataRunConfigDto;
      row: StrataCatalogRowDto | null;
      runConfigPath: string;
    }
  | { origin: "downloaded"; row: StrataCatalogRowDto; runConfigPath: string };

/** Clave estable de la elección (invalida la propuesta anterior al cambiar). */
export function strataChoiceKey(choice: StrataModelChoice | null): string | null {
  if (choice === null) return null;
  return `${choice.origin}:${choice.row === null ? "?" : `${choice.row.family}/${choice.row.model}`}:${choice.runConfigPath}`;
}

/* Opciones y etiquetas en el idioma dado (T3b, fase 4a-2; textos en
 * `t.guided`). Los valores literales del motor no se traducen. */

export function kvOptions(i18n: I18n = ES): SelectOption[] {
  return ["fp16", "int8", "q4_0", "k8v4", "fp8", "nvfp4"].map((value) => ({
    value,
    label: i18n.t.guided.kvOptions[value] ?? value,
  }));
}

export function gpuModeOptions(i18n: I18n = ES): SelectOption[] {
  const t = i18n.t.guided;
  return [
    { value: "", label: t.gpuModeNone },
    { value: "peer", label: t.gpuModePeer },
    { value: "split", label: t.gpuModeSplit },
  ];
}

export function gpuKindOptions(i18n: I18n = ES): SelectOption[] {
  const t = i18n.t.guided;
  return [
    { value: "auto", label: t.gpuKindAuto },
    { value: "all", label: t.gpuKindAll },
    { value: "cards", label: t.gpuKindCards },
  ];
}

/** Opciones de `--ple-io`: solo aplica a familias que lo documentan. */
export function pleIoOptions(i18n: I18n = ES): SelectOption[] {
  const t = i18n.t.guided;
  return [
    { value: "", label: t.pleIoNone },
    { value: "direct", label: t.pleIoDirect },
    { value: "ram", label: t.pleIoRam },
  ];
}

/** Etiqueta llana de cada nivel del reparto de memoria (español). */
export const PLAN_LEVEL_LABEL: Readonly<Record<PlanLevelDto, string>> = ES.t.guided.planLevel;

/** Frase llana del veredicto de encaje por nivel (español); el detalle viene en
 * `verdictSimple` y la estimación en `estimate` (nunca se afirma como medida). */
export const FIT_VERDICT_LABEL: Readonly<Record<FitVerdictDto, string>> = ES.t.guided.fitVerdict;

/** Etiqueta llana de la procedencia de una instalación detectada (español). */
export const INSTALLATION_SOURCE_LABEL: Readonly<Record<EngineInstallationDto["source"], string>> =
  ES.t.guided.installationSource;

/** Etiqueta legible de una instalación: versión (con su base declarada) +
 * ruta. La versión inferida se muestra siempre como candidata. */
export function installationLabel(installation: EngineInstallationDto, i18n: I18n = ES): string {
  const t = i18n.t.guided;
  const version =
    installation.version === null
      ? t.versionNoCandidate
      : installation.versionBasis === "known"
        ? t.versionKnown(installation.version)
        : installation.versionBasis === "inferred"
          ? t.versionInferred(installation.version)
          : t.versionUnknown;
  return `${version} · ${installation.exePath}`;
}

/** Variante de insignia de un veredicto de encaje de Strata. */
export function strataFitVariant(fit: StrataCatalogRowDto["fit"]["fit"]): "success" | "danger" | "warning" {
  return fit === "fits" ? "success" : fit === "doesNotFit" ? "danger" : "warning";
}

/** Variante de insignia de la certeza de un valor propuesto. */
export function certaintyVariant(certainty: string): "warning" | "success" | "neutral" {
  return certainty === "estimated" ? "warning" : certainty === "documented" ? "success" : "neutral";
}
