/**
 * Lo que hizo una aplicación en una respuesta, dicho en palabras (T9, fase 2c). Lógica
 * pura.
 */
import type { I18n } from "../../i18n";
import type { StepDto } from "../../lib/inference";
import { formatElapsed } from "../../lib/performance";
import { appName } from "./facts";

export const isAppStep = (step: StepDto): boolean => step.source === "app";

/** `aplicación/herramienta`: la parte de la herramienta. */
export const toolOf = (step: StepDto): string => step.tool.slice(step.tool.indexOf("/") + 1);
const nameOf = (step: StepDto, i18n: I18n): string =>
  appName(step.target ?? step.tool.split("/")[0]!, i18n);

/** Una aplicación de aquí contesta en milésimas: «0 s» no diría nada. */
const took = (ms: number, i18n: I18n): string =>
  ms < 1_000 ? `${Math.round(ms)} ms` : formatElapsed(ms, i18n);

/** El usuario dijo que no. */
export const isDenied = (step: StepDto): boolean => step.error === "denied";

export interface AppStepLine {
  readonly text: string;
  /** Cómo ha acabado, si no ha sido bien. */
  readonly problem: string | null;
}

export function appStepLine(step: StepDto, i18n: I18n): AppStepLine {
  const { apps, coding } = i18n.t;
  const t = apps.steps;
  const [name, tool] = [nameOf(step, i18n), toolOf(step)];
  const what = step.query === null ? tool : `${tool} ${t.quoted(step.query)}`;
  if (step.status === "waiting") return { text: t.waiting(name, what), problem: null };
  if (step.status === "running") return { text: t.using(name, what), problem: null };
  if (isDenied(step)) return { text: t.notDone(name, what), problem: null };
  const reasons: Record<string, string> = { ...coding.steps.failed, ...t.failed };
  const problem =
    step.status === "cancelled"
      ? coding.steps.cancelled
      : step.error === null
        ? null
        : (reasons[step.error] ?? coding.steps.failedOther);
  const decision =
    step.decision == null || !(step.decision in t.decisions)
      ? null
      : t.decisions[step.decision as keyof typeof t.decisions];
  const facts = [
    ...(step.elapsedMs === null ? [] : [took(step.elapsedMs, i18n)]),
    ...(decision === null ? [] : [decision]),
  ];
  return { text: [t.used(name, what), ...facts].join(" · "), problem };
}

/** Lo que se dice de ellas en la línea en la que se queda la respuesta: las que se usaron,
 *  y si se dijo que no. */
export function appsSummary(steps: readonly StepDto[], i18n: I18n): string[] {
  const t = i18n.t.apps.steps;
  const mine = steps.filter(isAppStep);
  if (mine.length === 0) return [];
  const used = [
    ...new Set(mine.filter(({ status }) => status === "done").map((step) => nameOf(step, i18n))),
  ];
  const denied = mine.filter(isDenied).length;
  return [
    ...(used.length > 0
      ? [t.usedNames(used.join(t.and))]
      : denied > 0
        ? [t.nothingDone]
        : []),
    ...(denied === 0 ? [] : [t.saidNo(denied)]),
  ];
}
