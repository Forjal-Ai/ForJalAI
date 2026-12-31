/**
 * «Copiar informe para soporte» (T6): se prepara al pedirlo, se enseña entero
 * y se copia ese mismo texto. No sale del equipo si el usuario no lo pega.
 */

import { useEffect, useRef, useState } from "react";
import { CircleAlert, ClipboardList } from "lucide-react";
import { Button, Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { supportReportGet, supportReportText, type SupportReportDto } from "../../lib/supportReport";
import { useKeptState } from "../../lib/keptState";
import { useMounted } from "../engine-studio/guided/useMounted";
import { CopyButton } from "../workspace/CopyButton";

/** Se ha pedido desde otra sección: al llegar, ya está preparado (T16). */
export const useAskedReport = () => useKeptState("system.report", false);

export function SupportReport() {
  const i18n = useI18n();
  const t = i18n.t.system.report;
  const mounted = useMounted();
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<SupportReportDto | null>(null);
  const [error, setError] = useState<unknown>(null);

  const prepare = async () => {
    setBusy(true);
    setError(null);
    setReport(null);
    try {
      const next = await supportReportGet();
      if (mounted.current) setReport(next);
    } catch (reason) {
      if (mounted.current) setError(reason);
    } finally {
      if (mounted.current) setBusy(false);
    }
  };

  const [asked, setAsked] = useAskedReport();
  const place = useRef<HTMLDivElement>(null);
  const latest = useRef(prepare);
  latest.current = prepare;
  useEffect(() => {
    if (!asked) return;
    setAsked(false);
    void latest.current().then(() => place.current?.scrollIntoView?.({ block: "start" }));
  }, [asked, setAsked]);

  const text = report === null ? null : supportReportText(report, i18n);
  return (
    <div ref={place}>
    <Card title={t.title} description={t.description}>
      <div className="law-guided__buttons">
        <Button
          size="sm"
          variant={text === null ? "primary" : "secondary"}
          disabled={busy || !isTauriRuntime()}
          onClick={() => void prepare()}
          icon={<ClipboardList size={14} aria-hidden="true" />}
        >
          {busy ? t.preparing : text === null ? t.prepare : t.prepareAgain}
        </Button>
        {text !== null && (
          <>
            <CopyButton text={text} ariaLabel={t.copy} label={t.copy} className="law-report__copy" />
            <Button size="sm" variant="ghost" onClick={() => setReport(null)}>
              {i18n.t.common.close}
            </Button>
          </>
        )}
      </div>
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {errorText(error, i18n)}
        </p>
      )}
      {text !== null && (
        <>
          <p className="law-engine__hint">{t.review}</p>
          <pre className="law-report__text" role="region" aria-label={t.preview} tabIndex={0}>
            {text}
          </pre>
        </>
      )}
    </Card>
    </div>
  );
}
