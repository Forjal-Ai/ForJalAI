import { Languages } from "lucide-react";
import { usePreferences } from "../lib/preferences";
import { useT } from "../i18n/I18nProvider";
import type { LanguagePreference } from "../i18n/language";

/**
 * Selector de idioma «Sistema / Español / English» (T3b, fase 4a). Se
 * recuerda en `law.preferences.v1`. Los nombres de los idiomas van siempre
 * en su propio idioma, para que se reconozcan aunque no se entienda el otro.
 */
export function LanguageSelector() {
  const { language, setLanguage } = usePreferences();
  const t = useT();
  const options: { value: LanguagePreference; label: string; lang?: string }[] = [
    { value: "system", label: t.settings.languageSystem },
    { value: "es", label: t.settings.languageEs, lang: "es" },
    { value: "en", label: t.settings.languageEn, lang: "en" },
  ];

  return (
    <div className="law-segmented" role="group" aria-label={t.settings.language}>
      {options.map(({ value, label, lang }) => (
        <button
          key={value}
          type="button"
          className="law-segmented__option"
          aria-pressed={language === value}
          lang={lang}
          onClick={() => setLanguage(value)}
        >
          {value === "system" && <Languages size={14} aria-hidden="true" />}
          <span>{label}</span>
        </button>
      ))}
    </div>
  );
}
