/**
 * El botón de aplicaciones del cuadro de escribir y su panel (T9, fase 2c). En el Chat,
 * cuáles están encendidas en esta conversación y «Usar»; en Programar, solo «Usar», con su
 * porqué. Lo que no se puede encender dice qué le falta.
 */
import { useId, useRef, useState } from "react";
import { ChevronUp, Plug, X } from "lucide-react";
import { Button } from "../../components";
import { MUCH_ROOM } from "../../lib/apps";
import { errorText } from "../../lib/contractError";
import { usePreferences } from "../../lib/preferences";
import { useDismiss } from "../../lib/useDismiss";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { CountLabel } from "../skills/CountLabel";
import { usePanelPlace } from "../skills/usePanelPlace";
import { percentOf, reach, sizeOf } from "./facts";
import type { AppPicker, AppPickerRow } from "./useAppPicker";
import "../skills/skills.css";
import "./apps.css";

export interface AppsMenuProps {
  picker: AppPicker;
  inProject: boolean;
  /** El modelo sabe usarlas. Mientras no se sepa, `null`. */
  canUse: boolean | null;
  /** El motor no dice si su modelo sabe usarlas. */
  unknown: boolean;
  /** Tokens que le caben al modelo cargado. */
  contextTokens: number | null;
  /** Ir a la pestaña; con un identificador, a esa aplicación. */
  onManage: (id?: string) => void;
  /** Se ha elegido una: a escribir. */
  onUsed: () => void;
}

function Row({
  row,
  inProject,
  blocked,
  onToggle,
  onUse,
  onLook,
}: {
  row: AppPickerRow;
  inProject: boolean;
  /** Este modelo no puede: ni encenderla ni usarla. */
  blocked: boolean;
  onToggle: () => void;
  onUse: () => void;
  onLook: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps.picker;
  const id = useId();
  const { app, name, on, usable, called } = row;
  const { files, internet } = reach(app, i18n);
  const problem = app.state === "ready" ? null : t.states[app.state];
  return (
    <li
      className={`law-skills-menu__row${inProject ? " law-apps-menu__row--plain" : ""}${
        on || (inProject && usable) ? "" : " law-skills-menu__row--off"
      }`}
    >
      {!inProject && (
        <button
          type="button"
          role="switch"
          aria-checked={on}
          aria-label={t.toggle(name)}
          aria-describedby={id}
          className="law-toggle__switch"
          // Apagarla se puede siempre.
          disabled={!on && (!usable || blocked)}
          onClick={onToggle}
        >
          <span className="law-toggle__thumb" />
        </button>
      )}
      <span>
        <span className="law-skills-menu__name">
          {name}
          {called && <span className="law-skills-menu__called">{t.called}</span>}
        </span>
        <span id={id}>
          {(problem === null || usable) && (
            <span className={app.caged ? "law-skills-menu__when" : "law-skills-menu__touched"}>
              {`${files} · ${internet}`}
            </span>
          )}
          {problem !== null && <span className="law-skills-menu__touched">{problem}</span>}
        </span>
      </span>
      {!usable || app.state === "changed" ? (
        <Button size="sm" aria-label={t.lookOf(name)} onClick={onLook}>
          {t.look}
        </Button>
      ) : (
        !called && (
          <Button size="sm" aria-label={t.useOf(name)} disabled={blocked} onClick={onUse}>
            {t.use}
          </Button>
        )
      )}
    </li>
  );
}

export function AppsMenu({
  picker,
  inProject,
  canUse,
  unknown,
  contextTokens,
  onManage,
  onUsed,
}: AppsMenuProps) {
  const i18n = useI18n();
  const t = i18n.t.apps.picker;
  const advanced = usePreferences().userMode === "advanced";
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLSpanElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const panelId = useId();
  const close = () => setOpen(false);
  useDismiss(open, root, toggle, close);
  usePanelPlace(open, panel, toggle);

  const { rows, on, allowed, ready, called } = picker;
  const none = ready && rows.length === 0;
  const blocked = canUse === false;
  const title = inProject ? t.inProject : t.inChat;
  /** Cuántas cuenta el botón: en Programar, la de la próxima pregunta. */
  const lit = inProject ? Number(called !== null) : on;
  const used = sizeOf(rows.filter((row) => row.on).map((row) => row.app));
  const count = (value: number) =>
    numberFormat(i18n.language, { maximumFractionDigits: 0 }).format(value);
  const size =
    used === 0
      ? null
      : advanced
        ? t.tokens(count(used))
        : contextTokens === null
          ? null
          : t.share(count(percentOf(used, { tokens: contextTokens })));
  const much = contextTokens !== null && used > contextTokens * MUCH_ROOM;
  return (
    <span className="law-chip-menu law-skills-menu" ref={root}>
      <button
        type="button"
        ref={toggle}
        className={`law-thinking__toggle law-skills-menu__toggle${
          lit === 0 ? "" : " law-thinking__toggle--set"
        }`}
        aria-label={t.label(lit)}
        aria-expanded={open}
        aria-controls={panelId}
        title={t.label(lit)}
        onClick={() => {
          setOpen(!open);
          if (!open) picker.refresh();
        }}
      >
        <Plug size={15} aria-hidden="true" />
        <span className="law-thinking__text">
          {lit === 0 ? t.none : <CountLabel text={t.count(lit)} />}
        </span>
        <ChevronUp size={14} aria-hidden="true" />
      </button>
      <div
        id={panelId}
        ref={panel}
        className="law-chip-menu__panel law-skills-menu__panel"
        role="group"
        aria-label={title}
        hidden={!open}
      >
        {open && (
          <>
            <div className="law-skills-menu__head">
              <p className="law-skills-menu__title">{title}</p>
              <p className="law-skills-menu__hint">
                {none
                  ? t.empty
                  : blocked
                    ? unknown
                      ? t.unknownTools
                      : t.noTools
                    : inProject
                      ? t.hintProject
                      : t.hint}
              </p>
            </div>
            {picker.error !== null && (
              <p className="law-skills-menu__alert" role="alert">
                {t.failed(errorText(picker.error, i18n))}
              </p>
            )}
            {!none && !allowed ? (
              <div className="law-apps-menu__off">
                <span>{t.off}</span>
                <Button size="sm" onClick={picker.allow}>
                  {t.turnOn}
                </Button>
              </div>
            ) : (
              rows.length > 0 && (
                <ul aria-label={title}>
                  {rows.map((row) => (
                    <Row
                      key={row.app.id}
                      row={row}
                      inProject={inProject}
                      blocked={blocked}
                      onToggle={() => picker.setOn(row, !row.on)}
                      onUse={() => {
                        picker.use(row);
                        close();
                        onUsed();
                      }}
                      onLook={() => onManage(row.app.id)}
                    />
                  ))}
                </ul>
              )
            )}
            {much && (
              <p className="law-skills-menu__alert law-skills-menu__touched" role="note">
                {t.tooMuch}
              </p>
            )}
            <div className="law-skills-menu__foot law-apps-menu__foot">
              <button type="button" className="law-skills-menu__link" onClick={() => onManage()}>
                {none ? t.emptyAction : t.manage}
              </button>
              {size !== null && <span className="law-apps-menu__size">{size}</span>}
            </div>
          </>
        )}
      </div>
    </span>
  );
}

/** La que se ha elegido para esta pregunta, encima de lo escrito. */
export function AppChip({
  name,
  disabled,
  onDrop,
}: {
  name: string;
  disabled: boolean;
  onDrop: () => void;
}) {
  const t = useI18n().t.apps.picker;
  return (
    <ul className="law-skill-chips" aria-label={t.chips}>
      <li className="law-skill-chip">
        <Plug size={13} aria-hidden="true" />
        <span>{name}</span>
        <button
          type="button"
          aria-label={t.drop(name)}
          title={t.drop(name)}
          disabled={disabled}
          onClick={onDrop}
        >
          <X size={12} aria-hidden="true" />
        </button>
      </li>
    </ul>
  );
}
