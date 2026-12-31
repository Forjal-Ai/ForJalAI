/**
 * Los pasos de una respuesta (T8, fase 2b). Mientras el modelo trabaja se ve cada
 * uno; al acabar se pliegan en una línea encima de la respuesta. Dicen qué, dónde
 * y cómo acabó: nunca lo que había en el archivo.
 */
import {
  Calculator,
  Check,
  CircleSlash,
  FilePen,
  FilePlus2,
  FileSearch,
  FolderSearch,
  FileText,
  LoaderCircle,
  Plug,
  Puzzle,
  SquareTerminal,
  TriangleAlert,
} from "lucide-react";
import type { AssistantMessageDto } from "../../lib/inferenceController";
import { isTerminalPhase } from "../../lib/inferenceController";
import type { StepDto, WorkingDto } from "../../lib/inference";
import { formatElapsed } from "../../lib/performance";
import { useI18n } from "../../i18n/I18nProvider";
import { AppStep } from "../apps/AppStep";
import { isAppStep, isDenied } from "../apps/appSteps";
import { responseDurationMs } from "../workspace/details";
import { isFileStep, queryOf } from "../workspace/fileSteps";
import { RunStep } from "./RunStep";
import {
  isIdle,
  isRunStep,
  loadsSkill,
  runLine,
  stepLine,
  stepsSummary,
  workingText,
} from "./stepText";
import "../skills/skills.css";
import "./coding.css";

const ICONS = {
  list_files: FolderSearch,
  search_text: FileSearch,
  read_lines: FileText,
  propose_change: FilePen,
  propose_file: FilePlus2,
  run_command: SquareTerminal,
  activate_skill: Puzzle,
  use_skill: Puzzle,
  read_skill_file: FileText,
  buscar: FileSearch,
  leer_paginas: FileText,
  consultar_tabla: Calculator,
};

function StepRow({
  step,
  working,
  technical,
}: {
  step: StepDto;
  working: WorkingDto | null;
  technical: boolean;
}) {
  const i18n = useI18n();
  const t = i18n.t.coding.steps;
  const isApp = isAppStep(step);
  const isRun = isRunStep(step);
  const { text, problem } = isRun ? { text: "", ...runLine(step, i18n) } : stepLine(step, i18n);
  const Icon = isApp ? Plug : (ICONS[step.tool as keyof typeof ICONS] ?? Check);
  const denied = isDenied(step);
  const query = technical && isFileStep(step) ? queryOf(step) : null;
  return (
    <li
      className={`law-steps__item law-steps__item--${step.status}${
        denied ? " law-steps__item--denied" : ""
      }`}
    >
      {step.status === "running" ? (
        <LoaderCircle size={14} className="law-steps__spin" aria-hidden="true" />
      ) : problem !== null || denied ? (
        <CircleSlash size={14} aria-hidden="true" />
      ) : (
        <Icon size={14} aria-hidden="true" />
      )}
      {isApp ? (
        <AppStep step={step} />
      ) : isRun ? (
        <RunStep step={step} working={step.status === "running" ? working : null} />
      ) : (
        <span className="law-steps__text">
          {text}
          {query !== null && (
            <>
              : <code className="law-run__command">{query}</code>
            </>
          )}
          {problem !== null && <span className="law-steps__problem"> — {problem}</span>}
        </span>
      )}
      {/* En una habilidad dice otra cosa: que pide ejecutar algo (`SkillNote`). */}
      {step.cut && !/^(activate|use)_skill$/.test(step.tool) && (
        <span className="law-steps__tag" title={t.cutHint}>
          {t.cut}
        </span>
      )}
      {step.dropped && (
        <span className="law-steps__tag" title={t.droppedHint}>
          {t.dropped}
        </span>
      )}
    </li>
  );
}

/** La habilidad pedía ejecutar un programa, y eso no se hace: lo dice ForJalAI, porque el
 *  modelo a veces se inventa el resultado (T9, fase 1b). */
export function SkillNote({ message }: { message: AssistantMessageDto }) {
  const t = useI18n().t.skills.steps;
  // En Programar sí puede ejecutar (T10, fase 1): lo que haya ejecutado está en sus pasos.
  if ((message.steps ?? []).some(isRunStep)) return null;
  const names = [
    ...new Set(
      (message.steps ?? [])
        .filter((step) => loadsSkill(step) && step.cut)
        .flatMap(({ target }) => (target === null ? [] : [target])),
    ),
  ];
  if (names.length === 0 || message.content === "" || !isTerminalPhase(message.phase)) return null;
  return (
    <p className="law-skill-ran" role="note">
      <TriangleAlert size={14} aria-hidden="true" />
      <span>{t.nothingRuns(names.map(t.quoted).join(t.and), names.length)}</span>
    </p>
  );
}

/** Lo que ha tardado la respuesta entera, si se sabe, sin lo que se esperó al usuario. */
function duration(message: AssistantMessageDto): number | null {
  const { clientStartedAtMs, clientEndedAtMs } = message;
  if (clientStartedAtMs !== null && clientEndedAtMs !== null) {
    return clientEndedAtMs - clientStartedAtMs - (message.waitedMs ?? 0);
  }
  const engine = responseDurationMs(message.timings);
  if (engine === null) return null;
  return engine + (message.steps ?? []).reduce((sum, step) => sum + (step.elapsedMs ?? 0), 0);
}

export function Steps({
  message,
  technical = false,
}: {
  message: AssistantMessageDto;
  /** En Avanzado se ve también qué ha preguntado a una tabla. */
  technical?: boolean;
}) {
  const i18n = useI18n();
  const t = i18n.t.coding.steps;
  const steps = (message.steps ?? []).filter((step) => !isIdle(step));
  const done = isTerminalPhase(message.phase);
  const reading = done ? null : (message.reading ?? null);
  // Resume lo que ya no le cabe, antes de contestar o a mitad (T10, fase 2).
  const summarizing =
    !done && message.working?.stage === "summarizing" ? message.working : null;
  if (steps.length === 0 && reading === null && summarizing === null) return null;
  const list = (
    <ol className="law-steps__list" aria-label={t.label}>
      {steps.map((step) => (
        <StepRow
          key={step.position}
          step={step}
          working={message.working ?? null}
          technical={technical}
        />
      ))}
      {summarizing !== null && (
        <li className="law-steps__item law-steps__item--running">
          <LoaderCircle size={14} className="law-steps__spin" aria-hidden="true" />
          <span className="law-steps__text">{workingText(summarizing, i18n)}</span>
        </li>
      )}
      {reading !== null && summarizing === null && (
        <li className="law-steps__item law-steps__item--running">
          <LoaderCircle size={14} className="law-steps__spin" aria-hidden="true" />
          <span className="law-steps__text">
            {t.reading(Math.floor((reading.processed / Math.max(reading.total, 1)) * 100))}
          </span>
        </li>
      )}
    </ol>
  );
  if (!done) return <div className="law-steps law-steps--live">{list}</div>;
  const ms = duration(message);
  return (
    <details className="law-steps">
      <summary>{stepsSummary(steps, ms === null ? null : formatElapsed(ms, i18n), i18n)}</summary>
      {list}
    </details>
  );
}
