/**
 * Al volver a abrir ForJalAI, si la vez anterior se cerró por un fallo: qué pasó, que no se ha perdido
 * nada, y el informe para quien quiera contarlo (T16). Una vez.
 */
import { useEffect, useState } from "react";
import { Button } from "../components";
import { useI18n } from "../i18n/I18nProvider";
import { closingLast, type ClosingDto } from "../lib/closing";
import { isTauriRuntime } from "../lib/engine";
import { usePreferences } from "../lib/preferences";
import { uiText } from "../lib/uiText";

export function ClosingNotice({ onReport }: { onReport: () => void }) {
  const i18n = useI18n();
  const t = i18n.t.notices.closing;
  const advanced = usePreferences().userMode === "advanced";
  const [last, setLast] = useState<ClosingDto | null>(null);
  useEffect(() => {
    if (!isTauriRuntime()) return undefined;
    let alive = true;
    // Sin poder saberlo no hay nada que contar.
    closingLast().then((found) => alive && setLast(found), () => undefined);
    return () => {
      alive = false;
    };
  }, []);
  if (last === null) return null;
  return (
    <aside className="law-offer" aria-label={t.title}>
      <strong>{t.title}</strong>
      <p>
        {uiText(last.reason, i18n)} {t.saved}
      </p>
      {advanced && last.detail !== null && (
        <p className="law-offer__detail">{uiText(last.detail, i18n)}</p>
      )}
      <div className="law-offer__actions">
        <Button
          size="sm"
          variant="primary"
          title={t.reportHint}
          onClick={() => {
            setLast(null);
            onReport();
          }}
        >
          {t.report}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setLast(null)}>
          {t.dismiss}
        </Button>
      </div>
    </aside>
  );
}
