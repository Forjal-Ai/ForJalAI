/**
 * Lo que ha hecho el modelo con los archivos adjuntos (T13), dicho en palabras: buscar, leer
 * unas páginas y hacer una cuenta. Lógica pura.
 */
import type { I18n } from "../../i18n";
import { numberFormat } from "../../i18n/format";
import type { StepDto } from "../../lib/inference";
import type { StepLine } from "../coding/stepText";

export const isFileStep = (step: StepDto): boolean => step.source === "document";

/** Lo que ha preguntado a la tabla. Se enseña en Avanzado. */
export const queryOf = (step: StepDto): string | null =>
  step.tool === "consultar_tabla" ? step.query : null;

export function fileStepLine(step: StepDto, i18n: I18n): StepLine {
  const t = i18n.t.files.steps;
  const { asked, cancelled, failed, failedOther } = i18n.t.coding.steps;
  const count = (value: number) => numberFormat(i18n.language).format(value);
  const reasons: Record<string, string> = { ...failed, ...t.failed };
  const problem =
    step.status === "cancelled"
      ? cancelled
      : step.error === null
        ? null
        : (reasons[step.error] ?? failedOther);
  const pending = step.status === "running" || problem !== null;
  const place = step.target ?? t.allFiles;
  switch (step.tool) {
    case "buscar": {
      const what = step.query ?? "";
      const text =
        pending || step.total === null
          ? t.searching(what, place)
          : t.searched(what, place, t.found(step.total, count(step.total)));
      return { text, problem };
    }
    case "leer_paginas": {
      const { firstLine: first, lastLine: last, query } = step;
      if (pending || first === null || last === null) return { text: t.opening(place), problem };
      const unit = query === "page" || query === "slide" ? query : "part";
      return { text: t.opened[unit](place, count(first), count(last)), problem };
    }
    case "consultar_tabla":
      return { text: pending ? t.counting : t.counted, problem };
    default:
      return { text: asked(step.tool), problem };
  }
}

/** Lo que se dice de ellos en la línea en la que se queda la respuesta. */
export function fileStepsSummary(steps: readonly StepDto[], i18n: I18n): string[] {
  const t = i18n.t.files.steps;
  const mine = steps.filter(isFileStep);
  const looked = mine.filter((step) => queryOf(step) === null);
  const counts = mine.filter((step) => queryOf(step) !== null && step.status === "done").length;
  const names = [...new Set(looked.flatMap(({ target }) => (target === null ? [] : [target])))];
  return [
    ...(looked.length === 0
      ? []
      : [t.looked(names.length === 1 ? names[0]! : t.allFiles, looked.length)]),
    ...(counts === 0 ? [] : [t.counts(counts)]),
  ];
}
