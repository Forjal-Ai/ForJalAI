/**
 * Progreso de «Instalar y empezar» (T2): un paso por línea, en llano, con
 * «Detener» en los pasos largos, «Reintentar»/«Continuar» desde el paso
 * fallido y «Abrir chat» al terminar.
 */

import type { ReactNode } from "react";
import { CircleAlert, CircleCheck, CircleDashed, Loader2, SkipForward } from "lucide-react";
import { Button, Card } from "../../components";
import type { StepStatus } from "../../lib/installAndStart";
import type { InstallAndStart } from "./useInstallAndStart";
import { useT } from "../../i18n/I18nProvider";
import { acceptSlowStart } from "../../lib/slowStart";
import { MakeRoomOffer } from "../system/MakeRoom";

const STATUS_ICON: Record<StepStatus, ReactNode> = {
  pending: <CircleDashed size={16} aria-hidden="true" />,
  running: <Loader2 size={16} aria-hidden="true" className="law-start__spin" />,
  done: <CircleCheck size={16} aria-hidden="true" />,
  skipped: <SkipForward size={16} aria-hidden="true" />,
  failed: <CircleAlert size={16} aria-hidden="true" />,
};

export interface InstallProgressProps {
  flow: InstallAndStart;
  simple: boolean;
  title: string;
  onOpenChat: () => void;
  onBack: () => void;
  /** Lleva a afinar lo que se acaba de instalar. Falta si ese motor aún no se puede afinar. */
  onTune?: () => void;
}

export function InstallProgress({ flow, simple, title, onOpenChat, onBack, onTune }: InstallProgressProps) {
  const { steps, phase, failure, stoppable } = flow;
  const all = useT();
  const t = all.start;
  const STATUS_TEXT = t.stepStatus;
  const slow = failure?.slow ?? null;
  const again = () => {
    if (slow !== null) acceptSlowStart(slow);
    void flow.run();
  };
  return (
    <Card title={title}>
      <ol className="law-start__steps" aria-label={t.stepsLabel}>
        {steps.map((step) => (
          <li key={step.id} className={`law-start__step is-${step.status}`}>
            <span className="law-start__step-icon" title={STATUS_TEXT[step.status]}>
              {STATUS_ICON[step.status]}
            </span>
            <span className="law-start__step-body">
              <span className="law-start__step-title">
                {step.title}
                <span className="law-start__sr"> ({STATUS_TEXT[step.status]})</span>
              </span>
              {step.detail !== null && (
                <span className="law-start__step-detail" role={step.status === "running" ? "status" : undefined}>
                  {step.detail}
                </span>
              )}
            </span>
          </li>
        ))}
      </ol>

      {failure !== null && !simple && failure.detail !== null && (
        <p className="law-engine__hint">
          <CircleAlert size={14} aria-hidden="true" /> {t.detail(failure.detail)}
        </p>
      )}
      {failure !== null && <MakeRoomOffer shortage={failure.shortage} />}

      {phase === "ready" && onTune !== undefined && <p className="law-engine__hint">{t.tuneOffer}</p>}

      <div className="law-guided__buttons">
        {phase === "ready" && (
          <Button variant="primary" onClick={onOpenChat}>
            {t.openChat}
          </Button>
        )}
        {phase === "ready" && onTune !== undefined && (
          <Button variant="secondary" onClick={onTune}>
            {t.tuneOfferButton}
          </Button>
        )}
        {phase === "running" && stoppable !== null && (
          <Button variant="secondary" onClick={() => void flow.stop()}>
            {t.stop}
          </Button>
        )}
        {phase === "failed" && (
          <Button variant="primary" onClick={again}>
            {slow !== null
              ? all.common.startAnyway
              : failure?.stopped === true
                ? t.continue
                : all.common.retry}
          </Button>
        )}
        {/* Recorrido en pausa recuperado tras recargar la interfaz. */}
        {phase === "idle" && steps.length > 0 && (
          <Button variant="primary" onClick={() => void flow.run()}>
            {all.downloads.continueSetup}
          </Button>
        )}
        {phase !== "running" && phase !== "ready" && (
          <Button variant="ghost" onClick={onBack}>
            {t.back}
          </Button>
        )}
      </div>
    </Card>
  );
}
