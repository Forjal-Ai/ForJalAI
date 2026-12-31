/**
 * Descarga en curso o recién terminada, igual en «Descargas», «Empezar» y
 * Engine Studio. Sin nada que contar no pinta nada. «Cancelar la descarga» es
 * lo único que la detiene.
 */

import { useState } from "react";
import { CircleAlert, CircleCheck, Info, Square } from "lucide-react";
import { Button, Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { usePreferences } from "../../lib/preferences";
import {
  activeDownloadLine,
  activeDownloadPercent,
  activeDownloadStage,
  downloadName,
} from "../../lib/modelDownloads";
import { uiText } from "../../lib/uiText";
import { useOptionalDownloads } from "./DownloadsProvider";
import "./downloads.css";

export interface DownloadNoticeProps {
  /** Adónde ir al continuar, si el recorrido no se ve en esta página. */
  onContinue?: () => void;
}

export function DownloadNotice({ onContinue }: DownloadNoticeProps) {
  const downloads = useOptionalDownloads();
  const i18n = useI18n();
  const t = i18n.t.downloads;
  const simple = usePreferences().userMode !== "advanced";
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  if (downloads === null || downloads.shownByPage) return null;

  const { active, last, cancelling } = downloads;
  if (active !== null) {
    const name = downloadName(active.target, simple, i18n);
    const percent = activeDownloadPercent(active);
    const title = {
      downloading: t.activeTitle,
      installing: t.installingTitle,
      configuring: t.configuringTitle,
    }[activeDownloadStage(active)](name);
    return (
      <Card className="law-download" title={title}>
        {percent !== null && (
          <progress
            className="law-engine__install-meter"
            value={percent}
            max={100}
            aria-label={t.progressLabel(name)}
          />
        )}
        <p role="status">{activeDownloadLine(active, i18n)}</p>
        <p className="law-download__hint">
          <Info size={14} aria-hidden="true" /> {t.activeHint}
        </p>
        <div className="law-download__actions">
          <Button
            variant="secondary"
            size="sm"
            disabled={cancelling}
            icon={<Square size={14} aria-hidden="true" />}
            onClick={() => void downloads.cancelActive()}
          >
            {cancelling ? t.cancelling : t.cancel}
          </Button>
        </div>
      </Card>
    );
  }

  if (last === null) return null;
  const name = downloadName(last.target, simple, i18n);
  const vision = last.target.vision === true;
  const completed = last.outcome === "completed";
  const resume = async () => {
    setBusy(true);
    setProblem(null);
    try {
      const outcome = await downloads.continueLast();
      if (outcome === "started") onContinue?.();
      else setProblem(t.continueFailed(t[outcome]));
    } catch (rejection) {
      setProblem(t.continueFailed(errorText(rejection, i18n)));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card
      className="law-download"
      title={
        completed
          ? t.completedTitle(name)
          : last.outcome === "cancelled"
            ? t.cancelledTitle(name)
            : t.failedTitle(name)
      }
    >
      <p className="law-download__hint">
        {completed ? (
          <CircleCheck size={14} aria-hidden="true" />
        ) : (
          <CircleAlert size={14} aria-hidden="true" />
        )}{" "}
        {completed
          ? vision
            ? t.visionHint
            : t.completedHint
          : last.outcome === "cancelled"
            ? t.cancelledHint
            : last.message !== null && !simple
              ? uiText(last.message, i18n)
              : t.failedPlain}
      </p>
      {problem !== null && <p role="alert">{problem}</p>}
      <div className="law-download__actions">
        {completed && last.target.variantId !== null && !vision && (
          <Button variant="primary" size="sm" disabled={busy} onClick={() => void resume()}>
            {t.continueSetup}
          </Button>
        )}
        <Button variant="ghost" size="sm" onClick={downloads.dismissLast}>
          {t.dismiss}
        </Button>
      </div>
    </Card>
  );
}
