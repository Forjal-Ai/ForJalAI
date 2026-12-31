/**
 * «Piensa: nada · normal · a fondo», junto al modelo (T8, fase 1a). Solo enseña
 * lo que cambia algo en el modelo cargado; si no hay nada que elegir, no sale.
 */
import { useId, useRef, useState } from "react";
import { Brain, Check, ChevronUp } from "lucide-react";
import { useT } from "../../i18n/I18nProvider";
import type { ThinkingDto } from "../../lib/inference";
import type { ThinkingChoice } from "../../lib/thinking";
import { useDismiss } from "../../lib/useDismiss";

export interface ThinkingMenuProps {
  thinking: ThinkingChoice;
  /** Ya hay mensajes: al cambiarlo, el modelo los vuelve a leer todos. */
  started: boolean;
}

export function ThinkingMenu({ thinking, started }: ThinkingMenuProps) {
  const t = useT().chat.effort;
  const [open, setOpen] = useState(false);
  const panelId = useId();
  const root = useRef<HTMLSpanElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  useDismiss(open, root, toggle, () => setOpen(false));

  const { options, level, choose } = thinking;
  if (options.length === 0) return null;
  // De menos a más, con lo normal en su sitio.
  const levels: (ThinkingDto | null)[] = [
    ...(options.includes("off") ? (["off"] as const) : []),
    null,
    ...(options.includes("deep") ? (["deep"] as const) : []),
  ];
  const nameOf = (item: ThinkingDto | null) => t.levels[item ?? "normal"];

  return (
    <span className="law-chip-menu law-thinking" ref={root}>
      <button
        type="button"
        ref={toggle}
        className={`law-thinking__toggle${level === null ? "" : " law-thinking__toggle--set"}`}
        aria-label={t.label(nameOf(level).name)}
        aria-expanded={open}
        aria-controls={panelId}
        title={t.title}
        onClick={() => setOpen((shown) => !shown)}
      >
        <Brain size={15} aria-hidden="true" />
        <span className="law-thinking__text">{t.label(nameOf(level).name)}</span>
        <ChevronUp size={14} aria-hidden="true" />
      </button>
      <span
        id={panelId}
        className="law-chip-menu__panel law-thinking__panel"
        role="radiogroup"
        aria-label={t.title}
        hidden={!open}
      >
        <span className="law-picker__title">{t.title}</span>
        <span className="law-picker">
          {levels.map((item) => {
            const { name, hint } = nameOf(item);
            return (
              <button
                key={item ?? "normal"}
                type="button"
                role="radio"
                aria-checked={item === level}
                className="law-picker__item"
                onClick={() => {
                  choose(item);
                  setOpen(false);
                  toggle.current?.focus();
                }}
              >
                <span className="law-picker__name">{name}</span>
                <span className="law-picker__detail">{hint}</span>
                {item === level && (
                  <span className="law-picker__current">
                    <Check size={14} aria-hidden="true" />
                  </span>
                )}
              </button>
            );
          })}
        </span>
        {started && <span className="law-picker__note">{t.rereads}</span>}
      </span>
    </span>
  );
}
