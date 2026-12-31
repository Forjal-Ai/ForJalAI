/**
 * Menú del modelo del cuadro de escritura (T3 · fase 4; con la lista de modelos
 * desde T6 · fase 5d). Sin lógica propia: enseña el estado que recibe y llama a
 * las acciones que recibe.
 *
 * El panel se monta siempre y se oculta con `hidden` mientras está cerrado,
 * así el estado del motor sigue en el documento (y en las pruebas) sin verse.
 * La lista de modelos, no: cada vez que se abre lee sus velocidades.
 */
import { useId, useRef, type ReactNode } from "react";
import { ChevronUp, Cpu, Plus, Power, RefreshCw } from "lucide-react";
import { Badge, type BadgeVariant } from "../../components";
import { useT } from "../../i18n/I18nProvider";
import { useDismiss } from "../../lib/useDismiss";

export interface EngineChipMenuProps {
  /** Estado del motor tal cual lo derivaba la cabecera; `null` cuando ya
   *  se ve en el panel «Detalles» (T3b: el estado, una sola vez). */
  statusLabel: string | null;
  statusVariant: BadgeVariant;
  /** Indicador de turno en curso (antes en la cabecera); `null` sin turno. */
  turnLabel: string | null;
  onRefresh: () => void;
  /** Cambiar de modelo y los accesos a otras páginas; `null` en la ventana
   *  experimental, donde nada de eso existe. */
  models: {
    /** Lista de modelos; `close` cierra el menú. */
    list: (close: () => void) => ReactNode;
    /** Se va a enseñar la lista. */
    onOpen: () => void;
    onAdd: () => void;
    onOpenEngineStudio: () => void;
    /** Parar el motor; `null` = no hay ninguno, o ahora no se puede. */
    onStop: (() => void) | null;
  } | null;
  /** Lo abre también otro botón («Elegir otro modelo»). */
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

export function EngineChipMenu({
  statusLabel,
  statusVariant,
  turnLabel,
  onRefresh,
  models,
  open,
  onOpenChange,
}: EngineChipMenuProps) {
  const all = useT();
  const t = all.chat;
  const panelId = useId();
  const rootRef = useRef<HTMLSpanElement>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  useDismiss(open, rootRef, toggleRef, () => onOpenChange(false));

  const run = (action: () => void) => () => {
    onOpenChange(false);
    action();
  };

  return (
    <span className="law-chip-menu" ref={rootRef}>
      <button
        type="button"
        ref={toggleRef}
        className="law-chip-menu__toggle"
        aria-label={t.engineAndModel}
        title={models === null ? t.engineAndModel : t.models.change}
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => {
          if (!open) models?.onOpen();
          onOpenChange(!open);
        }}
      >
        <ChevronUp size={14} aria-hidden="true" />
      </button>
      <span
        id={panelId}
        className="law-chip-menu__panel"
        role="group"
        aria-label={t.engineAndModel}
        hidden={!open}
      >
        {(statusLabel !== null || turnLabel !== null) && (
          <span className="law-chip-menu__status">
            {statusLabel !== null && (
              <Badge variant={statusVariant} dot>
                {statusLabel}
              </Badge>
            )}
            {turnLabel !== null && (
              <Badge variant="info" dot>
                {turnLabel}
              </Badge>
            )}
          </span>
        )}
        {models !== null && open && models.list(() => onOpenChange(false))}
        <span className="law-chip-menu__actions">
          {models !== null && (
            <button type="button" className="law-chip-menu__item" onClick={run(models.onAdd)}>
              <Plus size={14} aria-hidden="true" />
              {t.models.add}
            </button>
          )}
          <button type="button" className="law-chip-menu__item" onClick={run(onRefresh)}>
            <RefreshCw size={14} aria-hidden="true" />
            {t.refresh}
          </button>
          {models?.onStop != null && (
            <button
              type="button"
              className="law-chip-menu__item"
              title={t.models.stopHint}
              onClick={run(models.onStop)}
            >
              <Power size={14} aria-hidden="true" />
              {t.models.stop}
            </button>
          )}
          {models !== null && (
            <button type="button" className="law-chip-menu__item" onClick={run(models.onOpenEngineStudio)}>
              <Cpu size={14} aria-hidden="true" />
              {all.nav["engine-studio"]}
            </button>
          )}
        </span>
      </span>
    </span>
  );
}
