import { Fragment, useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { PanelLeftClose, PanelLeftOpen, type LucideIcon } from "lucide-react";
import { usePreferences } from "../lib/preferences";
import { Tooltip } from "../components";
import { ForjalLogo, ForjalWordmark } from "../brand/ForjalLogo";
import { ModeSelector } from "./ModeSelector";
import { MotionOffer } from "./MotionOffer";
import { ThemeSelector } from "./ThemeSelector";
import { useT } from "../i18n/I18nProvider";
import "./AppShell.css";

export interface NavItem {
  id: string;
  label: string;
  icon: LucideIcon;
  /** Al pie del menú, separada del resto (Ajustes). */
  foot?: boolean;
  /** Algo que espera ahí al usuario, dicho entero («Chat: esperando tu permiso»). */
  alert?: string;
}

export interface AppShellProps {
  items: NavItem[];
  activeId: string;
  onNavigate: (id: string) => void;
  /** Título de la sección activa, mostrado en la cabecera contextual. */
  children: ReactNode;
  /** T3: el contenido ocupa todo el alto, sin relleno ni scroll propio (la
   *  página gestiona su desplazamiento, p. ej. el chat). */
  fill?: boolean;
  /**
   * T3 · modo enfoque (chat): mientras está activo, el menú se muestra
   * plegado a iconos sin tocar la preferencia guardada; al salir vuelve como
   * estaba. El usuario puede desplegarlo durante el enfoque (no se guarda).
   * El título de la cabecera queda solo para lectores de pantalla.
   *
   * T3b: en el enfoque la cabecera de la app no se ve (la página trae la
   * suya, única: el chat pone ahí Sencillo/Avanzado y el tema).
   */
  focus?: boolean;
  /** Aviso dentro del menú (T5: descarga en curso), como `<li>` propio. */
  indicator?: (collapsed: boolean) => ReactNode;
  /** Detrás de qué sección va; si no está en el menú, tras la última. */
  indicatorAfter?: string;
  /** Avisos en la esquina (T16). Se ve uno; al quitarlo, el siguiente. */
  notices?: ReactNode;
}

/** Con la ventana en su ancho mínimo, el menú solo cabe plegado a iconos. */
const NARROW_QUERY = "(max-width: 900px)";

function isNarrow(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia(NARROW_QUERY).matches;
}

function onNarrowChange(notify: () => void): () => void {
  if (typeof window.matchMedia !== "function") return () => undefined;
  const query = window.matchMedia(NARROW_QUERY);
  query.addEventListener("change", notify);
  return () => query.removeEventListener("change", notify);
}

/** Estructura principal: menú lateral, cabecera contextual y contenido. */
export function AppShell({
  items,
  activeId,
  onNavigate,
  children,
  fill = false,
  focus = false,
  indicator,
  indicatorAfter,
  notices,
}: AppShellProps) {
  const { sidebarCollapsed: savedCollapsed, toggleSidebar } = usePreferences();
  const t = useT();
  const active = items.find((item) => item.id === activeId);
  // Cada sección empieza por arriba, no donde se dejó la anterior.
  const content = useRef<HTMLElement>(null);
  useEffect(() => {
    if (content.current !== null) content.current.scrollTop = 0;
  }, [activeId]);
  // Despliegue temporal dentro del enfoque: se reinicia al entrar.
  const [focusExpanded, setFocusExpanded] = useState(false);
  useEffect(() => {
    if (focus) setFocusExpanded(false);
  }, [focus]);
  // Estrecha: plegado sí o sí, sin tocar lo guardado (vuelve al ensancharla).
  const narrow = useSyncExternalStore(onNarrowChange, isNarrow);
  const sidebarCollapsed = narrow || (focus ? !focusExpanded : savedCollapsed);
  const main = items.filter((item) => item.foot !== true);
  const foot = items.filter((item) => item.foot === true);
  const indicatorIndex = main.findIndex((item) => item.id === indicatorAfter);
  const indicatorAt = indicatorIndex === -1 ? main.length - 1 : indicatorIndex;
  const onToggle = focus ? () => setFocusExpanded((open) => !open) : toggleSidebar;

  const entry = (item: NavItem) => {
    const isActive = item.id === activeId;
    const button = (
      <button
        type="button"
        className={`law-nav-item${isActive ? " law-nav-item--active" : ""}${
          item.alert === undefined ? "" : " law-nav-item--alert"
        }`}
        aria-current={isActive ? "page" : undefined}
        aria-label={item.alert}
        title={sidebarCollapsed ? undefined : item.alert}
        onClick={() => onNavigate(item.id)}
      >
        <item.icon size={18} className="law-nav-item__icon" />
        <span className="law-nav-item__label">{item.label}</span>
      </button>
    );
    return (
      <li>
        {sidebarCollapsed ? (
          <Tooltip content={item.alert ?? item.label} placement="right">
            {button}
          </Tooltip>
        ) : (
          button
        )}
      </li>
    );
  };

  return (
    <div
      className={`law-shell${sidebarCollapsed ? " law-shell--collapsed" : ""}`}
    >
      <aside className="law-sidebar">
        <div className="law-sidebar__brand">
          {/* T3b: logo de ForJalAI (versión pequeña a este tamaño) + wordmark;
              plegado, solo el logo. El nombre accesible lo da el wordmark. */}
          <ForjalLogo size={28} />
          <ForjalWordmark className="law-sidebar__brand-text" />
        </div>

        <nav className="law-sidebar__nav" aria-label={t.shell.sections}>
          <ul>
            {main.map((item, index) => (
              <Fragment key={item.id}>
                {entry(item)}
                {index === indicatorAt && indicator?.(sidebarCollapsed)}
              </Fragment>
            ))}
          </ul>
          {foot.length > 0 && (
            <ul className="law-sidebar__foot">
              {foot.map((item) => (
                <Fragment key={item.id}>{entry(item)}</Fragment>
              ))}
            </ul>
          )}
        </nav>

        {/* Estrecha no hay sitio para desplegarlo: sin botón. */}
        {!narrow && (
          <div className="law-sidebar__footer">
            <button
              type="button"
              className="law-sidebar__collapse"
              aria-label={sidebarCollapsed ? t.shell.expandMenu : t.shell.collapseMenu}
              aria-expanded={!sidebarCollapsed}
              onClick={onToggle}
            >
              {sidebarCollapsed ? (
                <PanelLeftOpen size={18} />
              ) : (
                <PanelLeftClose size={18} />
              )}
              {!sidebarCollapsed && <span>{t.shell.collapse}</span>}
            </button>
          </div>
        )}
      </aside>

      <div className="law-shell__main">
        <header className={`law-header${focus ? " law-header--focus" : ""}`}>
          {!focus && active !== undefined && (
            // Nuevos en cada sección: la luz se enciende al entrar.
            <Fragment key={active.id}>
              <span className="law-header__icon" aria-hidden="true">
                <active.icon size={18} />
              </span>
              <span className="law-header__line" aria-hidden="true" />
            </Fragment>
          )}
          <h1 className={`law-header__title${focus ? " law-header__title--hidden" : ""}`}>
            {active?.label ?? "ForJalAI"}
          </h1>
          {!focus && (
            <div className="law-header__controls">
              <ModeSelector />
              <ThemeSelector compact />
            </div>
          )}
        </header>

        <main ref={content} className={`law-content${fill ? " law-content--fill" : ""}`}>{children}</main>
      </div>
      <div className="law-offers">
        {notices}
        <MotionOffer />
      </div>
    </div>
  );
}
