/**
 * Hay una versión nueva: sale cada vez que se abre ForJalAI mientras no se instale, y el usuario decide
 * (T16). «Ahora no» lo quita hasta la próxima vez que se abra.
 */
import { useState } from "react";
import { Button } from "../../components";
import { useT } from "../../i18n/I18nProvider";
import { usePreferences } from "../../lib/preferences";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { UpdateActions } from "./UpdateActions";
import { useAppUpdate } from "./UpdateProvider";

export function UpdateNotice() {
  const t = useT().notices.update;
  const update = useAppUpdate();
  const { checkUpdates } = usePreferences();
  const loaded = useSupervisorStatus().status?.active === true;
  /** La que se ha dejado para otro día. Si sale otra, se avisa de esa. */
  const [skipped, setSkipped] = useState<string | null>(null);
  const newer = update?.about.newer ?? null;
  if (update === null || newer === null || !checkUpdates || skipped === newer.version) return null;
  const { step, about } = update;
  const calm = step.kind === "idle" || step.kind === "failed";
  const words = newer.setupBytes === null ? t.textByHand : t.text;
  return (
    <aside className="law-offer" aria-label={t.title}>
      <strong>{t.title}</strong>
      {calm && (
        <p>
          {words(newer.version, about.current)}
          {loaded && newer.setupBytes !== null && ` ${t.reload}`}
        </p>
      )}
      <UpdateActions update={update}>
        <Button size="sm" variant="ghost" onClick={() => setSkipped(newer.version)}>
          {t.later}
        </Button>
      </UpdateActions>
    </aside>
  );
}
