/**
 * Lo que ha hecho el modelo, dicho en palabras (T8, fase 2b). Lógica pura.
 */
import type { I18n } from "../../i18n";
import { numberFormat } from "../../i18n/format";
import type { StepDto, WorkingDto } from "../../lib/inference";
import { formatElapsed } from "../../lib/performance";
import { appsSummary, appStepLine, isAppStep, isDenied } from "../apps/appSteps";
import type { AssistantMessageDto } from "../../lib/inferenceController";
import { formatSize } from "../workspace/attachments";
import { fileStepLine, fileStepsSummary, isFileStep } from "../workspace/fileSteps";

export interface StepLine {
  /** Qué ha hecho y dónde. */
  readonly text: string;
  /** Cómo ha acabado, si no ha sido bien. */
  readonly problem: string | null;
}

/** Un paso que ha cargado una habilidad: el modelo, o el usuario al llamarla. Si pide
 *  una que ya tiene, no carga nada: va sin lo que ocupa. */
export const loadsSkill = (step: StepDto): boolean =>
  step.source === "skill" &&
  (step.tool === "activate_skill" || step.tool === "use_skill") &&
  step.status === "done" &&
  step.total !== null;

/** Pedir una que ya tiene no hace nada: no se enseña. */
export const isIdle = (step: StepDto): boolean =>
  step.source === "skill" &&
  step.tool === "activate_skill" &&
  step.status === "done" &&
  step.total === null;

/** Los pasos de las habilidades (T9, fase 1b). */
function skillLine(step: StepDto, i18n: I18n): StepLine {
  const t = i18n.t.skills.steps;
  const { cancelled, failed, failedOther } = i18n.t.coding.steps;
  const reasons: Record<string, string> = { ...failed, ...t.failed };
  const problem =
    step.status === "cancelled"
      ? cancelled
      : step.error === null
        ? null
        : (reasons[step.error] ?? failedOther);
  const pending = step.status === "running" || problem !== null;
  const target = step.target ?? "";
  if (step.tool === "read_skill_file") {
    const name = step.query ?? "";
    return { text: pending ? t.reading(target, name) : t.read(target, name), problem };
  }
  if (step.tool === "use_skill") return { text: t.called(target), problem };
  return { text: pending ? t.loading(target) : t.loaded(target), problem };
}

/* ── Ejecutar (T10, fase 1) ── */

export const isRunStep = (step: StepDto): boolean => step.source === "run";

/** Espejo de `runs/run.rs`: no acabó a tiempo, escribía sin parar, le faltaba un paquete, no
 *  había pruebas que hacer o solo instaló. */
const TIMED_OUT = 2 ** 40;
const ENDLESS = TIMED_OUT + 1;
const LACKING = TIMED_OUT + 2;
const NO_TESTS = TIMED_OUT + 3;
const INSTALLED = TIMED_OUT + 4;

/** Solo instaló, o quitó, paquetes. */
export const isInstall = (step: StepDto): boolean => step.total === INSTALLED;

/** El programa llegó a arrancar y acabó bien. */
const wentWell = (step: StepDto): boolean =>
  step.status === "done" && (step.total === 0 || isInstall(step));

/** «Preparando los paquetes… 45 %», o lo que lleva bajado. */
export function workingText({ stage, done, total }: WorkingDto, i18n: I18n): string {
  if (stage === "summarizing") {
    const { reading, writing } = i18n.t.chat.compact;
    return total === 0 ? writing : reading(Math.floor((Math.min(done, total) / total) * 100));
  }
  const t = i18n.t.coding.packages;
  if (stage === "installing") return t.downloading(formatSize(done, i18n.language));
  if (total === 0) return t.preparing;
  const percent = Math.floor((Math.min(done, total) / total) * 100);
  return t.copying(numberFormat(i18n.language).format(percent));
}

export interface RunLine {
  /** Lo que va delante de la orden. */
  readonly before: string;
  /** Lo que va detrás: cómo acabó, cuánto tardó y si se preguntó. */
  readonly facts: string | null;
  readonly problem: string | null;
}

export function runLine(step: StepDto, i18n: I18n, working?: WorkingDto | null): RunLine {
  const t = i18n.t.coding.run;
  const { cancelled, failed, failedOther } = i18n.t.coding.steps;
  if (step.status === "waiting") return { before: t.wants, facts: t.waiting, problem: null };
  if (step.status === "running") {
    const facts = working == null ? null : workingText(working, i18n);
    return { before: t.running, facts, problem: null };
  }
  if (isDenied(step)) return { before: t.notDone, facts: null, problem: null };
  if (step.status === "cancelled") return { before: t.running, facts: null, problem: cancelled };
  if (step.error !== null) {
    const reasons: Record<string, string> = { ...failed, ...t.failed };
    return { before: t.notDone, facts: null, problem: reasons[step.error] ?? failedOther };
  }
  const took =
    step.elapsedMs === null
      ? []
      : [step.elapsedMs < 1_000 ? `${Math.round(step.elapsedMs)} ms` : formatElapsed(step.elapsedMs, i18n)];
  const code = step.total ?? 0;
  const special: Record<number, string> = {
    [TIMED_OUT]: t.tooLong,
    [ENDLESS]: t.endless,
    [LACKING]: t.lacking,
    [NO_TESTS]: t.noTests,
  };
  const fine = wentWell(step);
  return {
    before: t.ran,
    facts: [...(fine ? [t.good] : []), ...took].join(" · ") || null,
    problem:
      fine
        ? null
        : (special[code] ??
          t.exited(numberFormat(i18n.language, { useGrouping: false }).format(code))),
  };
}

/** Lo que se dice de lo ejecutado en la línea en la que se queda la respuesta: cuántas veces
 *  y cómo fue la última. */
function runsSummary(steps: readonly StepDto[], i18n: I18n): string[] {
  const t = i18n.t.coding.run;
  const ran = steps.filter((step) => isRunStep(step) && step.status === "done");
  const last = ran[ran.length - 1];
  if (last === undefined) return [];
  return [t.count(ran.length, wentWell(last))];
}

/** Quiso probar lo que propone y no pudo, o lo cambió después de probarlo. Lo dice la
 *  pantalla porque el modelo no siempre lo cuenta. */
export function isUntested(steps: readonly StepDto[]): boolean {
  const done = steps.filter(
    (step) => step.status === "done" && (isRunStep(step) || step.tool.startsWith("propose_")),
  );
  const last = done[done.length - 1];
  return (
    steps.some(isRunStep) &&
    (last === undefined ||
      !isRunStep(last) ||
      [LACKING, NO_TESTS, INSTALLED].includes(last.total ?? 0))
  );
}

export function stepLine(step: StepDto, i18n: I18n): StepLine {
  if (step.source === "skill") return skillLine(step, i18n);
  if (isAppStep(step)) return appStepLine(step, i18n);
  if (isFileStep(step)) return fileStepLine(step, i18n);
  const t = i18n.t.coding.steps;
  const count = (value: number) => numberFormat(i18n.language).format(value);
  const place = step.target === null || /^(\.?[\\/]?)$/.test(step.target) ? t.root : step.target;
  const running = step.status === "running";
  const failed: Record<string, string> = t.failed;
  const problem =
    step.status === "cancelled"
      ? t.cancelled
      : step.error === null
        ? null
        : (failed[step.error] ?? t.failedOther);
  /** Sin cifras si no ha llegado a mirar. */
  const total = problem === null ? step.total : null;
  switch (step.tool) {
    case "list_files":
      return {
        text:
          running || total === null
            ? t.looking(place)
            : t.looked(place, t.fileCount(total, count(total))),
        problem,
      };
    case "search_text": {
      const query = step.query ?? "";
      const inside = place === t.root ? "" : ` ${t.inPlace(place)}`;
      return {
        text:
          running || total === null
            ? t.searching(query) + inside
            : t.searched(query, t.results(total, count(total))) + inside,
        problem,
      };
    }
    case "read_lines": {
      const { firstLine, lastLine } = step;
      if (running || problem !== null) return { text: t.opening(place), problem };
      return {
        text:
          firstLine === null || lastLine === null
            ? t.opened(place)
            : `${t.opened(place)}, ${t.lines(count(firstLine), count(lastLine))}`,
        problem,
      };
    }
    // Qué cambia se ve en su tarjeta (`Changes.tsx`).
    case "propose_change":
      return {
        text: running || problem !== null ? t.changing(place) : t.changed(place),
        problem,
      };
    case "propose_file":
      return {
        text: running || problem !== null ? t.creating(place) : t.created(place),
        problem,
      };
    default:
      return { text: t.asked(step.tool), problem };
  }
}

/** Un archivo, siempre con el mismo nombre: Windows no distingue mayúsculas. */
export const fileKey = (path: string): string =>
  path.replace(/\\/g, "/").replace(/^\.\//, "").toLowerCase();

/** Los archivos que ha llegado a leer. */
export function readFiles(steps: readonly StepDto[]): Set<string> {
  return new Set(
    steps
      .filter((step) => step.tool === "read_lines" && step.status === "done" && step.target !== null)
      .map((step) => fileKey(step.target!)),
  );
}

/** Lo que ha hecho el modelo con un archivo. */
export interface FileMark {
  readonly read: boolean;
  /** Propone cambiarlo, o ya se ha aplicado; `null` = ni una cosa ni la otra. */
  readonly change: "proposed" | "applied" | null;
}

/** Las marcas del árbol, por archivo. De lo que ha propuesto, vale lo último. */
export function fileMarks(
  answers: readonly Pick<AssistantMessageDto, "steps" | "changes">[],
): Map<string, FileMark> {
  const marks = new Map<string, FileMark>();
  for (const { steps, changes } of answers) {
    for (const file of readFiles(steps ?? [])) {
      marks.set(file, { change: null, ...marks.get(file), read: true });
    }
    for (const { path, state } of changes ?? []) {
      const change = state === "proposed" || state === "applied" ? state : null;
      marks.set(fileKey(path), { read: false, ...marks.get(fileKey(path)), change });
    }
  }
  return marks;
}

/** La línea en la que se queda todo al acabar. */
export function stepsSummary(
  steps: readonly StepDto[],
  duration: string | null,
  i18n: I18n,
): string {
  const t = i18n.t.coding.steps;
  const files = readFiles(steps).size;
  const dropped = steps.filter((step) => step.dropped).length;
  const loads = steps.filter(loadsSkill);
  const skills = new Set(loads.map((step) => step.target)).size;
  // Los de los archivos adjuntos se cuentan aparte; los de las habilidades, si se ha
  // cargado alguna.
  const attached = fileStepsSummary(steps, i18n);
  const others = steps.filter(
    (step) =>
      !(skills > 0 && step.source === "skill") && !(attached.length > 0 && isFileStep(step)),
  ).length;
  // Con aplicaciones, lo primero es cuáles; los pasos, si han sido varios.
  const apps = appsSummary(steps, i18n);
  const runs = runsSummary(steps, i18n);
  const looked =
    files > 0
      ? [t.files(files, others)]
      : apps.length + runs.length === 0
        ? [t.only(others)]
        : others > 1
          ? [i18n.t.apps.steps.count(others)]
          : [];
  return [
    ...apps,
    ...attached,
    ...(others === 0 ? [] : looked),
    ...runs,
    ...(skills === 0
      ? []
      : [
          loads.every((step) => step.tool === "use_skill")
            ? i18n.t.skills.steps.usedCount(skills)
            : i18n.t.skills.steps.loadedCount(skills),
        ]),
    ...(duration === null ? [] : [duration]),
    ...(dropped === 0 ? [] : [t.droppedCount(dropped)]),
  ].join(" · ");
}
