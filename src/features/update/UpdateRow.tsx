/** Las versiones nuevas en Ajustes › Acerca de: cómo está, buscar ahora y si se quiere el aviso (T16). */
import { RefreshCw } from "lucide-react";
import { Button, Toggle } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { dateFormat } from "../../i18n/format";
import { formatDateTime } from "../../lib/format";
import { usePreferences } from "../../lib/preferences";
import { uiText } from "../../lib/uiText";
import { UpdateActions } from "./UpdateActions";
import { useAppUpdate, type AppUpdate } from "./UpdateProvider";

/** Sin nadie a quien preguntar, nada. */
export function UpdateRow() {
  const update = useAppUpdate();
  return update === null ? null : <Row update={update} />;
}

function Row({ update }: { update: AppUpdate }) {
  const i18n = useI18n();
  const t = i18n.t.notices.update;
  const { checkUpdates, setCheckUpdates } = usePreferences();
  const { about, checking, check } = update;
  const { newer, problem, askedAtMs } = about;
  const day = (epochMs: number) =>
    dateFormat(i18n.language, { day: "2-digit", month: "2-digit", year: "numeric" }).format(
      new Date(epochMs),
    );
  const state = checking
    ? t.checking
    : problem !== null
      ? uiText(problem, i18n)
      : newer !== null
        ? newer.publishedAtMs === null
          ? t.found(newer.version)
          : t.foundOn(newer.version, day(newer.publishedAtMs))
        : askedAtMs === null
          ? t.notAsked
          : t.upToDate(formatDateTime(askedAtMs, i18n.language));
  return (
    <>
      <div className="law-settings__row">
        <div className="law-settings__label">
          <span className="law-settings__name">{t.row}</span>
          <span className="law-settings__hint" role="status">
            {state}
          </span>
        </div>
        <div className="law-settings__actions">
          {newer !== null && <UpdateActions update={update} />}
          <Button
            size="sm"
            disabled={checking || update.step.kind === "downloading" || update.step.kind === "closing"}
            icon={<RefreshCw size={14} aria-hidden="true" />}
            onClick={check}
          >
            {t.check}
          </Button>
        </div>
      </div>
      <Toggle
        checked={checkUpdates}
        onChange={setCheckUpdates}
        label={t.auto}
        description={t.autoHint}
      />
    </>
  );
}
