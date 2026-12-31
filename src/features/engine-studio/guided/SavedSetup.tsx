/**
 * Asistente — paso 3, lo que comparten los tres motores: elegir entre las
 * configuraciones guardadas y la propuesta, y revisar y arrancar una guardada.
 */

import { CircleAlert, Play } from "lucide-react";
import { Button, Select } from "../../../components";
import { useI18n } from "../../../i18n/I18nProvider";
import { formatTokens } from "../../../lib/engine";
import type { SavedSetup, SavedSetups } from "./useSavedSetups";
import type { GuidedLaunch } from "./useGuidedLaunch";

/** Opción «la que propone ForJalAI» del desplegable. */
const PROPOSED = "";

/** Sin ninguna guardada no hay nada que elegir: no se pinta. */
export function SetupSelect({ setups, disabled }: { setups: SavedSetups; disabled: boolean }) {
  const t = useI18n().t.guided;
  if (setups.setups.length === 0) return null;
  return (
    <div className="law-guided__setup">
      <Select
        label={t.setup}
        value={setups.saved?.id ?? PROPOSED}
        disabled={disabled}
        onValueChange={(value) => setups.pick(value === PROPOSED ? null : value)}
        options={[
          ...setups.setups.map((item) => ({ value: item.id, label: item.name })),
          ...(setups.canPropose ? [{ value: PROPOSED, label: t.setupProposed }] : []),
        ]}
      />
    </div>
  );
}

export function SavedReview({
  simple,
  setup,
  title,
  fitText,
  doesNotFit,
  launch,
  onBack,
}: {
  simple: boolean;
  setup: SavedSetup;
  /** Nombre del modelo. */
  title: string;
  /** Por qué cabe o no; `null` = no se sabe. */
  fitText: string | null;
  doesNotFit: boolean;
  launch: GuidedLaunch;
  onBack: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.guided;
  const { launching, overrideConfirmed, setOverrideConfirmed } = launch;
  return (
    <div className="law-guided__step">
      <ul className="law-guided__simple">
        <li>{t.strata.present(title)}</li>
        {fitText !== null && <li>{fitText}</li>}
        <li>
          {setup.contextTokens === null
            ? t.contextAuto
            : t.conversations(formatTokens(setup.contextTokens, i18n))}
        </li>
        <li>{t.strata.localOnly}</li>
        <li>{t.savedAsIs}</li>
      </ul>
      {doesNotFit && simple && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" /> {t.doesNotFitStrata}
        </p>
      )}
      {doesNotFit && !simple && (
        <label className="law-guided__option">
          <input
            type="checkbox"
            checked={overrideConfirmed}
            onChange={(event) => setOverrideConfirmed(event.target.checked)}
          />
          <span>{t.overrideConfirm}</span>
        </label>
      )}
      <div className="law-guided__buttons">
        {(!doesNotFit || !simple) && (
          <Button
            variant="primary"
            size="sm"
            disabled={launching || (doesNotFit && !overrideConfirmed)}
            onClick={() => void launch.launch()}
            icon={<Play size={14} aria-hidden="true" />}
          >
            {launching ? t.starting : t.start}
          </Button>
        )}
        <Button variant="ghost" size="sm" disabled={launching} onClick={onBack}>
          {t.back}
        </Button>
      </div>
    </div>
  );
}
