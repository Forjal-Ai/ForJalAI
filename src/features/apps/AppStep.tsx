/** Un paso de una aplicación (T9, fase 2c): al abrirlo se ve lo que se le envió y, mientras
 *  la conversación siga a la vista, lo que leyó el modelo. */
import { memo } from "react";
import { storedArgs } from "../../lib/apps";
import type { StepDto } from "../../lib/inference";
import { useI18n } from "../../i18n/I18nProvider";
import { Args } from "./Args";
import { appStepLine, isDenied } from "./appSteps";
import { Said } from "./ToolPicker";
import "./apps.css";

/** `memo`: mientras se escribe la respuesta, los pasos que ya están no se repintan. */
export const AppStep = memo(function AppStep({ step }: { step: StepDto }) {
  const i18n = useI18n();
  const t = i18n.t.apps.steps;
  const { text, problem } = appStepLine(step, i18n);
  const args = storedArgs(step.arguments);
  const denied = isDenied(step);
  const line = (
    <>
      <span className={denied ? "law-app-step__no" : undefined}>{text}</span>
      {problem !== null && <span className="law-steps__problem"> — {problem}</span>}
    </>
  );
  // Mientras espera, los datos están en la tarjeta.
  if (args === null || step.status === "waiting" || step.status === "running") {
    return <span className="law-steps__text">{line}</span>;
  }
  const answered = step.status === "done" || step.error === "appFailed";
  return (
    <details className="law-steps__text law-app-step">
      <summary>{line}</summary>
      <div className="law-app-step__inside">
        {!denied && <p className="law-app-step__label">{t.sent}</p>}
        <Args args={args} label={t.sent} none={t.nothingSent} />
        {answered && (
          <>
            <p className="law-app-step__label">{step.reads == null ? t.notKept : t.read}</p>
            {step.reads != null && (
              <pre className="law-app-step__read" tabIndex={0} role="group" aria-label={t.read}>
                {step.reads.trim() === "" ? <i>{t.readNothing}</i> : <Said text={step.reads} />}
              </pre>
            )}
          </>
        )}
      </div>
    </details>
  );
});
