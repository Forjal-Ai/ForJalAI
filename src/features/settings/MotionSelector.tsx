import { usePreferences, type Animations } from "../../lib/preferences";
import { useT } from "../../i18n/I18nProvider";

/** «Animaciones: Sistema / Activadas / Reducidas». Con el sistema en contra se
 *  dice, para que «Sistema» no parezca estropeado. */
export function MotionSelector() {
  const { animations, setAnimations, systemReducedMotion } = usePreferences();
  const t = useT().settings;
  const options: readonly (readonly [Animations, string])[] = [
    ["system", t.motionSystem],
    ["on", t.motionFull],
    ["off", t.motionReduced],
  ];

  return (
    <div className="law-settings__row">
      <div className="law-settings__label">
        <span className="law-settings__name">{t.motion}</span>
        <span className="law-settings__hint">{t.motionHint}</span>
        {systemReducedMotion && animations === "system" && (
          <span className="law-settings__hint" role="status">
            {t.motionSystemReduced}
          </span>
        )}
      </div>
      <div className="law-segmented" role="group" aria-label={t.motion}>
        {options.map(([value, label]) => (
          <button
            key={value}
            type="button"
            className="law-segmented__option"
            aria-pressed={animations === value}
            onClick={() => setAnimations(value)}
          >
            {label}
          </button>
        ))}
      </div>
    </div>
  );
}
