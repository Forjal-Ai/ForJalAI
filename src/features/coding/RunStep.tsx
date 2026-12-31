/** Un paso en el que el modelo ha ejecutado algo (T10, fase 1): qué, cómo ha acabado y, al
 *  abrirlo, lo que ha escrito el programa mientras la conversación siga a la vista. */
import { memo } from "react";
import type { StepDto, WorkingDto } from "../../lib/inference";
import { useI18n } from "../../i18n/I18nProvider";
import { isDenied } from "../apps/appSteps";
import { Said } from "../apps/ToolPicker";
import { runLine } from "./stepText";
import "../apps/apps.css";

/** `memo`: mientras se escribe la respuesta, los pasos que ya están no se repintan. */
export const RunStep = memo(function RunStep({
  step,
  working = null,
}: {
  step: StepDto;
  /** Cómo va, si tarda. */
  working?: WorkingDto | null;
}) {
  const i18n = useI18n();
  const t = i18n.t.coding.run;
  const { before, facts, problem } = runLine(step, i18n, working);
  const command = step.query ?? "";
  const line = (
    <>
      <span className={isDenied(step) ? "law-app-step__no" : undefined}>
        {before} <code className="law-run__command">{command}</code>
        {facts !== null && ` · ${facts}`}
      </span>
      {problem !== null && <span className="law-steps__problem"> — {problem}</span>}
    </>
  );
  if (step.status !== "done") return <span className="law-steps__text">{line}</span>;
  return (
    <details className="law-steps__text law-app-step">
      <summary>{line}</summary>
      <div className="law-app-step__inside">
        <p className="law-app-step__label">{step.reads == null ? t.notKept : t.said}</p>
        {step.reads != null && (
          <pre className="law-app-step__read" tabIndex={0} role="group" aria-label={t.said}>
            {step.reads.trim() === "" ? <i>{t.saidNothing}</i> : <Said text={step.reads} />}
          </pre>
        )}
      </div>
    </details>
  );
});
