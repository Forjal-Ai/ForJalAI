import { usePreferences, type UserMode } from "../lib/preferences";
import { useT } from "../i18n/I18nProvider";

/** Sencillo / Avanzado. Lo usan la cabecera de la app y, en el enfoque del
 *  chat, la cabecera única del chat (T3b). */
export function ModeSelector() {
  const { userMode, setUserMode } = usePreferences();
  const t = useT();
  return <ModeOptions label={t.shell.userMode} value={userMode} onChange={setUserMode} />;
}

export interface ModeOptionsProps {
  /** Nombre accesible del grupo. */
  label: string;
  value: UserMode;
  onChange: (mode: UserMode) => void;
}

/** Los dos botones; también los usa «Modo al abrir» en Ajustes. */
export function ModeOptions({ label, value, onChange }: ModeOptionsProps) {
  const t = useT();

  return (
    <div className="law-segmented" role="group" aria-label={label}>
      <button
        type="button"
        className="law-segmented__option"
        aria-pressed={value === "simple"}
        onClick={() => onChange("simple")}
      >
        {t.shell.simple}
      </button>
      <button
        type="button"
        className="law-segmented__option"
        aria-pressed={value === "advanced"}
        onClick={() => onChange("advanced")}
      >
        {t.shell.advanced}
      </button>
    </div>
  );
}
