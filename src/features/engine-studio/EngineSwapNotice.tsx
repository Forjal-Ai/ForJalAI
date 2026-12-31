/**
 * «Tu motor no usa tu tarjeta» (T11, fase 2): por qué, y el botón que lo arregla. El mismo en el
 * Chat, en Programar y en Motores.
 */
import type { ReactNode } from "react";
import { Download, RefreshCw, TriangleAlert } from "lucide-react";
import { Button } from "../../components";
import type { Messages } from "../../i18n";
import { useI18n } from "../../i18n/I18nProvider";
import type { CardFitDto } from "../../lib/cardFit";
import { errorText } from "../../lib/contractError";
import { formatCatalogSize } from "../../lib/engineCatalog";
import { usePreferences } from "../../lib/preferences";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { GPU_VENDOR_LABEL } from "../../lib/systemFacts";
import { InstallProgressCell, PrepareProgress } from "./InstallProgress";
import type { EngineSwap } from "./useEngineSwap";
import "./engine-swap.css";

interface EngineSwapNoticeProps {
  swap: EngineSwap;
  /** `null` = no hay nada que decir de este motor. */
  fit: CardFitDto | null;
  /** `false` = del fallo ya habla otro en esta pantalla. */
  tellsError?: boolean;
  /** Otros botones, detrás del suyo. */
  children?: ReactNode;
}

export function EngineSwapNotice({ fit, ...props }: EngineSwapNoticeProps) {
  return fit === null ? null : <Notice {...props} fit={fit} />;
}

type Words = Messages["engines"]["cardFit"];

/** Qué pasa, y por qué. */
function explain(fit: CardFitDto, t: Words): { title: string; why: string } {
  const card = fit.card ?? t.someCard;
  switch (fit.problem) {
    case "missing":
      return { title: t.missingTitle, why: t.missing(card) };
    case "slower":
      return { title: t.slowerTitle, why: t.slower(card) };
    case "unused":
      return {
        title: t.unusedTitle,
        why:
          fit.madeFor === "nvidia" || fit.madeFor === "amd"
            ? t.madeForOther(GPU_VENDOR_LABEL[fit.madeFor], card)
            : t.madeForNone(card),
      };
  }
}

function Notice({
  swap,
  fit,
  tellsError = true,
  children,
}: EngineSwapNoticeProps & { fit: CardFitDto }) {
  const i18n = useI18n();
  const t = i18n.t.engines.cardFit;
  const advanced = usePreferences().userMode === "advanced";
  const { status, command } = useSupervisorStatus();
  const running = status?.active === true;
  const missing = fit.problem === "missing";
  const { title, why } = explain(fit, t);
  const { install, prepare } = swap.jobOf(fit);
  const error = swap.errorOf(fit);
  const idle = install === null && prepare === null && !swap.asking;
  return (
    <div className="law-engine-swap" data-problem={fit.problem} role="note">
      <TriangleAlert size={18} className="law-engine-swap__icon" aria-hidden="true" />
      <div className="law-engine-swap__body">
        <p className="law-engine-swap__title">{title}</p>
        <p>{why}</p>
        {idle && missing && swap.unsolved && (
          <p className="law-engine-swap__error" role="alert">
            {t.unsolved}
          </p>
        )}
        {idle && tellsError && error !== null && (
          <p className="law-engine-swap__error" role="alert">
            {errorText(error, i18n)}
            {advanced && ` (${error.code})`}
          </p>
        )}
        {install !== null ? (
          <InstallProgressCell job={install} onCancel={() => swap.cancel(fit)} />
        ) : prepare !== null ? (
          <PrepareProgress job={prepare} onCancel={() => swap.cancel(fit)} />
        ) : (
          <div className="law-engine-swap__actions">
            <Button
              size="sm"
              variant="primary"
              disabled={swap.asking || swap.working}
              onClick={() => swap.swap(fit, running ? () => command("stop", "") : null)}
            >
              {missing ? (
                <Download size={14} aria-hidden="true" />
              ) : (
                <RefreshCw size={14} aria-hidden="true" />
              )}
              {swap.asking
                ? t.asking
                : missing
                  ? running
                    ? t.stopAndGet
                    : t.get
                  : running
                    ? t.stopAndSwap
                    : t.swap}
            </Button>
            {children}
          </div>
        )}
        <p className="law-engine-swap__fine">
          {missing && `${t.fromStrata} `}
          {fit.downloadBytes !== null && `${t.size(formatCatalogSize(fit.downloadBytes, i18n))} `}
          {t.keeps}
        </p>
      </div>
    </div>
  );
}
