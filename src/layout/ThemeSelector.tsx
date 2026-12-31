import { Monitor, Moon, Sun, type LucideIcon } from "lucide-react";
import { usePreferences, type Theme } from "../lib/preferences";
import { useT } from "../i18n/I18nProvider";
import type { Messages } from "../i18n/es";

const OPTIONS: { value: Theme; label: keyof Messages["shell"]; icon: LucideIcon }[] = [
  { value: "system", label: "themeSystem", icon: Monitor },
  { value: "dark", label: "themeDark", icon: Moon },
  { value: "light", label: "themeLight", icon: Sun },
];

export interface ThemeSelectorProps {
  /** Solo iconos (cabecera); el nombre de cada opción queda en `aria-label` y `title`. */
  compact?: boolean;
}

/** Selector de tema «Sistema / Noche / Día» (T3b). La elección se recuerda. */
export function ThemeSelector({ compact = false }: ThemeSelectorProps) {
  const { theme, setTheme } = usePreferences();
  const t = useT();

  return (
    <div
      className={`law-segmented${compact ? " law-segmented--icons" : ""}`}
      role="group"
      aria-label={t.shell.theme}
    >
      {OPTIONS.map(({ value, label: labelKey, icon: Icon }) => {
        const label = t.shell[labelKey] as string;
        return (
        <button
          key={value}
          type="button"
          className="law-segmented__option"
          aria-pressed={theme === value}
          aria-label={compact ? t.shell.themeOption(label) : undefined}
          title={compact ? label : undefined}
          onClick={() => setTheme(value)}
        >
          <Icon size={compact ? 16 : 14} aria-hidden="true" />
          {!compact && <span>{label}</span>}
        </button>
        );
      })}
    </div>
  );
}
