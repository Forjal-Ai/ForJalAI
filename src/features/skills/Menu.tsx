/** Un botón que abre unas pocas acciones: «Añadir» y el «⋯» de cada habilidad. */
import { useId, useRef, useState, type ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { useDismiss } from "../../lib/useDismiss";

export interface MenuAction {
  readonly label: string;
  readonly hint?: string;
  readonly icon: LucideIcon;
  readonly run: () => void;
}

export function Menu({
  label,
  className,
  disabled = false,
  actions,
  children,
}: {
  /** Nombre del botón, si lo que lleva dentro no lo dice. */
  label?: string;
  className: string;
  disabled?: boolean;
  actions: readonly MenuAction[];
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  useDismiss(open, root, toggle, () => setOpen(false));
  return (
    <div className="law-skill-menu" ref={root}>
      <button
        type="button"
        ref={toggle}
        className={className}
        aria-label={label}
        title={label}
        aria-expanded={open}
        aria-controls={panelId}
        disabled={disabled}
        onClick={() => setOpen((shown) => !shown)}
      >
        {children}
      </button>
      <div id={panelId} className="law-skill-menu__panel" hidden={!open}>
        {actions.map(({ label: name, hint, icon: Icon, run }) => (
          <button
            key={name}
            type="button"
            className="law-skill-menu__item"
            onClick={() => {
              setOpen(false);
              run();
            }}
          >
            <Icon size={16} aria-hidden="true" />
            <span>
              {name}
              {hint !== undefined && <span className="law-skill-menu__hint">{hint}</span>}
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}
