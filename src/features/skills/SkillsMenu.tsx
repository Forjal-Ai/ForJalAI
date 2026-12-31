/**
 * El botón de habilidades del cuadro de escribir y su panel (T9, fase 1b): cuáles
 * están encendidas aquí, cuáles tiene cargadas el modelo y «Usar» para llamar a una.
 * Una que trae el proyecto se enciende con su contenido delante: la ha escrito otro.
 */
import { useId, useRef, useState } from "react";
import { ChevronUp, LoaderCircle, Puzzle, X } from "lucide-react";
import { Button } from "../../components";
import { errorText } from "../../lib/contractError";
import { MANY_SKILLS, projectSkillView, type SkillViewDto } from "../../lib/skills";
import { useDismiss } from "../../lib/useDismiss";
import { useI18n } from "../../i18n/I18nProvider";
import { CountLabel } from "./CountLabel";
import { SkillContent } from "./SkillContent";
import { usePanelPlace } from "./usePanelPlace";
import type { PickerRow, SkillPicker } from "./useSkillPicker";
import "./skills.css";

export interface SkillsMenuProps {
  picker: SkillPicker;
  /** El proyecto abierto; `null` = es el Chat. */
  projectId: string | null;
  /** El modelo sabe cargarlas por su cuenta. Mientras no se sepa, `null`. */
  canLoad: boolean | null;
  /** Con este motor no se ha podido probar. */
  untested: boolean;
  /** Ir a la sección; con un nombre, a esa habilidad. */
  onManage: (name?: string) => void;
  /** Se ha llamado a una: a escribir. */
  onUsed: () => void;
}

/** Una del proyecto que se está mirando antes de encenderla. */
interface Look {
  readonly row: PickerRow;
  /** Se ha pulsado «Usar»: además de encenderla, se llama. */
  readonly use: boolean;
  readonly view: SkillViewDto | null;
  readonly error: unknown;
}

function Row({
  row,
  onToggle,
  onUse,
  onLook,
}: {
  row: PickerRow;
  onToggle: () => void;
  onUse: () => void;
  onLook: () => void;
}) {
  const t = useI18n().t.skills.picker;
  const id = useId();
  const own = row.path === null;
  return (
    <li className={`law-skills-menu__row${row.on ? "" : " law-skills-menu__row--off"}`}>
      <button
        type="button"
        role="switch"
        aria-checked={row.on}
        aria-label={t.toggle(row.name)}
        aria-describedby={id}
        className="law-toggle__switch"
        // Una de ForJalAI que han tocado por fuera se mira en su sección.
        disabled={own && row.touched}
        onClick={onToggle}
      >
        <span className="law-toggle__thumb" />
      </button>
      <span>
        <span className="law-skills-menu__name">
          {row.name}
          {row.loaded && (
            <span className="law-skills-menu__loaded" title={t.loadedHint}>
              {t.loadedTag}
            </span>
          )}
          {row.called && <span className="law-skills-menu__called">{t.called}</span>}
        </span>
        <span id={id} className="law-skills-menu__when">
          {row.description}
        </span>
        {row.touched && (
          <span className="law-skills-menu__touched">{own ? t.touched : t.projectChanged}</span>
        )}
      </span>
      {own && row.touched ? (
        <Button size="sm" onClick={onLook}>
          {t.lookTouched}
        </Button>
      ) : (
        !row.loaded &&
        !row.called && (
          <Button size="sm" aria-label={t.useOf(row.name)} onClick={onUse}>
            {t.use}
          </Button>
        )
      )}
    </li>
  );
}

export function SkillsMenu({
  picker,
  projectId,
  canLoad,
  untested,
  onManage,
  onUsed,
}: SkillsMenuProps) {
  const i18n = useI18n();
  const t = i18n.t.skills.picker;
  const [open, setOpen] = useState(false);
  const [look, setLook] = useState<Look | null>(null);
  const root = useRef<HTMLSpanElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const panelId = useId();
  const close = () => {
    setOpen(false);
    setLook(null);
  };
  useDismiss(open, root, toggle, close);
  usePanelPlace(open, panel, toggle);

  const { own, fromProject, on, ready } = picker;
  const none = ready && own.length === 0 && fromProject.length === 0;

  const lookAt = (row: PickerRow, use: boolean): void => {
    if (projectId === null || row.path === null) return;
    const waiting: Look = { row, use, view: null, error: null };
    setLook(waiting);
    // Otra que se haya pulsado mientras tanto manda.
    const mine = (next: Partial<Look>) =>
      setLook((current) => (current === waiting ? { ...waiting, ...next } : current));
    projectSkillView(projectId, row.path).then(
      (view) => mine({ view }),
      (error: unknown) => mine({ error }),
    );
  };
  const callIt = (row: PickerRow): void => {
    if (row.path !== null && !row.on) {
      lookAt(row, true);
      return;
    }
    picker.use(row);
    close();
    onUsed();
  };
  const switchTo = (row: PickerRow): void => {
    if (row.path !== null && !row.on) lookAt(row, false);
    else picker.setOn(row, !row.on);
  };
  /** Se enciende la que se ha visto: con esa huella, y no con la de la lista. */
  const accept = ({ row, use: called, view }: Look): void => {
    if (view === null) return;
    const seen = { ...row, name: view.name, fingerprint: view.fingerprint };
    setLook(null);
    if (called) {
      picker.use(seen);
      close();
      onUsed();
    } else {
      picker.setOn(seen, true);
    }
  };

  const rows = (items: readonly PickerRow[], label: string) => (
    <ul aria-label={label}>
      {items.map((row) => (
        <Row
          key={`${row.path ?? ""}:${row.name}`}
          row={row}
          onToggle={() => switchTo(row)}
          onUse={() => callIt(row)}
          onLook={() => onManage(row.name)}
        />
      ))}
    </ul>
  );

  return (
    <span className="law-chip-menu law-skills-menu" ref={root}>
      <button
        type="button"
        ref={toggle}
        className={`law-thinking__toggle law-skills-menu__toggle${on === 0 ? "" : " law-thinking__toggle--set"}`}
        aria-label={t.label(on)}
        aria-expanded={open}
        aria-controls={panelId}
        title={t.label(on)}
        onClick={() => {
          if (open) {
            close();
            return;
          }
          setOpen(true);
          picker.refresh();
        }}
      >
        <Puzzle size={15} aria-hidden="true" />
        <span className="law-thinking__text">
          {on === 0 ? t.none : <CountLabel text={t.count(on)} />}
        </span>
        <ChevronUp size={14} aria-hidden="true" />
      </button>
      <div
        id={panelId}
        ref={panel}
        className="law-chip-menu__panel law-skills-menu__panel"
        role="group"
        aria-label={projectId === null ? t.inChat : t.inProject}
        hidden={!open}
      >
        {open && look !== null && (
          <div className="law-skills-menu__look">
            <p className="law-skills-menu__title">{look.row.name}</p>
            {look.error !== null ? (
              <p className="law-skill-view__error" role="alert">
                {errorText(look.error, i18n)}
              </p>
            ) : look.view === null ? (
              <p className="law-skill-view__loading" role="status">
                <LoaderCircle size={16} className="law-steps__spin" aria-hidden="true" />
                {i18n.t.skills.loading}
              </p>
            ) : (
              <SkillContent view={look.view} />
            )}
            <div className="law-skill-view__foot">
              <Button size="sm" variant="ghost" onClick={() => setLook(null)}>
                {i18n.t.skills.back}
              </Button>
              {look.view !== null && (
                <Button size="sm" variant="primary" onClick={() => accept(look)}>
                  {look.use ? t.turnOnUse : t.turnOn}
                </Button>
              )}
            </div>
          </div>
        )}
        {open && look === null && (
          <>
            <div className="law-skills-menu__head">
              <p className="law-skills-menu__title">{projectId === null ? t.inChat : t.inProject}</p>
              <p className="law-skills-menu__hint">
                {none ? t.empty : canLoad === false ? t.hintManual : t.hint}
                {!none && untested && ` ${t.untested}`}
              </p>
              {on > 0 && canLoad !== false && (projectId !== null || on > MANY_SKILLS) && (
                <p className="law-skills-menu__hint" role="note">
                  {projectId !== null ? t.asksInProject : t.many(MANY_SKILLS)}
                </p>
              )}
            </div>
            {picker.error !== null && (
              <p className="law-skills-menu__alert" role="alert">
                {t.failed(errorText(picker.error, i18n))}
              </p>
            )}
            {own.length > 0 && rows(own, i18n.t.skills.title)}
            {fromProject.length > 0 && (
              <>
                <div className="law-skills-menu__head">
                  <p className="law-skills-menu__title">{t.fromProject}</p>
                  <p className="law-skills-menu__hint">{t.fromProjectHint}</p>
                </div>
                {rows(fromProject, t.fromProject)}
              </>
            )}
            <div className="law-skills-menu__foot">
              <button type="button" className="law-skills-menu__link" onClick={() => onManage()}>
                {none ? t.emptyAction : t.manage}
              </button>
            </div>
          </>
        )}
      </div>
    </span>
  );
}

/** Las que se llaman en esta pregunta, encima de lo escrito. */
export function SkillChips({
  names,
  disabled,
  onDrop,
}: {
  names: readonly string[];
  disabled: boolean;
  onDrop: (name: string) => void;
}) {
  const t = useI18n().t.skills.picker;
  if (names.length === 0) return null;
  return (
    <ul className="law-skill-chips" aria-label={t.chips}>
      {names.map((name) => (
        <li key={name} className="law-skill-chip">
          <Puzzle size={13} aria-hidden="true" />
          <span>{name}</span>
          <button
            type="button"
            aria-label={t.drop(name)}
            title={t.drop(name)}
            disabled={disabled}
            onClick={() => onDrop(name)}
          >
            <X size={12} aria-hidden="true" />
          </button>
        </li>
      ))}
    </ul>
  );
}
