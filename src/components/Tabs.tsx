import { useRef, type KeyboardEvent, type ReactNode } from "react";
import { useT } from "../i18n/I18nProvider";

export interface TabItem {
  id: string;
  label: string;
}

export interface TabsProps {
  tabs: TabItem[];
  activeId: string;
  onActiveChange: (id: string) => void;
  /** Contenido de la pestaña activa; se envuelve en role="tabpanel". */
  children: ReactNode;
}

/** Pestañas con navegación por flechas (patrón WAI-ARIA tabs). */
export function Tabs({ tabs, activeId, onActiveChange, children }: TabsProps) {
  const tablistRef = useRef<HTMLDivElement>(null);
  const t = useT();

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") return;
    event.preventDefault();
    const index = tabs.findIndex((tab) => tab.id === activeId);
    const delta = event.key === "ArrowRight" ? 1 : -1;
    const next = tabs[(index + delta + tabs.length) % tabs.length];
    onActiveChange(next.id);
    // Devolver el foco a la pestaña recién activada.
    requestAnimationFrame(() => {
      const buttons = tablistRef.current?.querySelectorAll<HTMLButtonElement>(
        "[role='tab']",
      );
      buttons?.[tabs.findIndex((tab) => tab.id === next.id)]?.focus();
    });
  }

  return (
    <div className="law-tabs">
      <div
        ref={tablistRef}
        className="law-tabs__list"
        role="tablist"
        aria-label={t.shell.tabSections}
        onKeyDown={onKeyDown}
      >
        {tabs.map((tab) => {
          const active = tab.id === activeId;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              id={`law-tab-${tab.id}`}
              aria-selected={active}
              aria-controls={`law-tabpanel-${tab.id}`}
              tabIndex={active ? 0 : -1}
              className={`law-tabs__tab${active ? " law-tabs__tab--active" : ""}`}
              onClick={() => onActiveChange(tab.id)}
            >
              {tab.label}
            </button>
          );
        })}
      </div>
      <div
        className="law-tabs__panel"
        role="tabpanel"
        id={`law-tabpanel-${activeId}`}
        aria-labelledby={`law-tab-${activeId}`}
      >
        {children}
      </div>
    </div>
  );
}
