/**
 * Lo que puede hacer el modelo en el proyecto sin preguntar cada vez (T10, fase 1): el
 * botón del cuadro de escribir y su panel. Las dos cosas empiezan apagadas. Aquí se añade
 * también con qué ejecutar, si el equipo no lo tiene.
 */
import { useId, useRef, useState } from "react";
import { ChevronUp, ShieldCheck, ShieldQuestion } from "lucide-react";
import { Button } from "../../components";
import { errorText } from "../../lib/contractError";
import { getProjectStore, useProjects } from "../../lib/projectStore";
import type { AbilitiesDto, Ability, LanguageDto } from "../../lib/projects";
import { uiText } from "../../lib/uiText";
import { useDismiss } from "../../lib/useDismiss";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { usePanelPlace } from "../skills/usePanelPlace";
import { Packages } from "./Packages";
import { formatSize } from "../workspace/attachments";
import "../skills/skills.css";
import "./coding.css";

function Power({
  ability,
  on,
  blocked,
}: {
  ability: Ability;
  on: boolean;
  /** Por qué no se puede encender. */
  blocked: string | null;
}) {
  const t = useI18n().t.coding.powers[ability];
  const id = useId();
  return (
    <li className={`law-skills-menu__row law-powers__row${on ? "" : " law-skills-menu__row--off"}`}>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        aria-label={t.title}
        aria-describedby={id}
        className="law-toggle__switch"
        // Apagarlo se puede siempre.
        disabled={!on && blocked !== null}
        onClick={() => void getProjectStore().setAbility(ability, !on)}
      >
        <span className="law-toggle__thumb" />
      </button>
      <span>
        <span className="law-skills-menu__name">{t.title}</span>
        <span id={id} className="law-powers__text">
          {blocked ?? t.text}
        </span>
      </span>
    </li>
  );
}

function Language({
  language,
  adding,
}: {
  language: LanguageDto;
  adding: AbilitiesDto["adding"];
}) {
  const i18n = useI18n();
  const t = i18n.t.coding.powers;
  const { id, ready, canRemove, downloadBytes } = language;
  const store = getProjectStore();
  const name = t.languages[id];
  const mine = adding?.id === id ? adding : null;
  // Lo que se baja se cuenta; lo que después se abre, no.
  const share = mine === null || mine.total === 0 ? 1 : mine.received / mine.total;
  const percent = numberFormat(i18n.language).format(Math.floor(share * 100));
  return (
    <li className="law-powers__language">
      <span>{name}</span>
      {mine !== null ? (
        <>
          <span className="law-powers__state" role="status">{share >= 1 ? t.preparing : t.downloading(percent)}</span>
          <Button size="sm" onClick={() => void store.language(id, "cancel")}>
            {t.cancel}
          </Button>
        </>
      ) : !ready ? (
        <>
          <span className="law-powers__state">{t.missing}</span>
          <Button
            size="sm"
            disabled={adding !== null}
            aria-label={t.addOf(name)}
            onClick={() => void store.language(id, "add")}
          >
            {t.add(formatSize(downloadBytes, i18n.language))}
          </Button>
        </>
      ) : (
        <>
          <span className="law-powers__ready">{t.ready}</span>
          {canRemove && (
            <Button
              size="sm"
              disabled={adding !== null}
              aria-label={t.removeOf(name)}
              onClick={() => void store.language(id, "remove")}
            >
              {t.remove}
            </Button>
          )}
        </>
      )}
    </li>
  );
}

export function PowersMenu() {
  const i18n = useI18n();
  const t = i18n.t.coding.powers;
  const { abilities, abilitiesError } = useProjects();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLSpanElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const panelId = useId();
  useDismiss(open, root, toggle, () => setOpen(false));
  usePanelPlace(open, panel, toggle);
  if (abilities === null) return null;
  const { write, run, canWrite, languages, adding, problem } = abilities;
  const some = write || run;
  const state = write ? (run ? t.both : t.writes) : run ? t.runs : t.asks;
  const Icon = some ? ShieldCheck : ShieldQuestion;
  const noLanguage = !languages.some(({ ready }) => ready);
  return (
    <span className="law-chip-menu law-skills-menu law-powers" ref={root}>
      <button
        type="button"
        ref={toggle}
        className={`law-thinking__toggle law-skills-menu__toggle${
          some ? " law-thinking__toggle--set" : ""
        }`}
        aria-label={t.label(state)}
        aria-expanded={open}
        aria-controls={panelId}
        title={t.label(state)}
        onClick={() => {
          setOpen(!open);
          if (!open) {
            void getProjectStore().loadAbilities();
            void getProjectStore().loadPackages();
          }
        }}
      >
        <Icon size={15} aria-hidden="true" />
        <span className="law-thinking__text">
          <span className="law-thinking__word">{state}</span>
        </span>
        <ChevronUp size={14} aria-hidden="true" />
      </button>
      <div
        id={panelId}
        ref={panel}
        className="law-chip-menu__panel law-skills-menu__panel"
        role="group"
        aria-label={t.title}
        hidden={!open}
      >
        {open && (
          <>
            <div className="law-skills-menu__head">
              <p className="law-skills-menu__title">{t.title}</p>
              <p className="law-skills-menu__hint">{t.hint}</p>
            </div>
            <ul aria-label={t.title}>
              <Power ability="write" on={write} blocked={canWrite ? null : t.write.zip} />
              <Power ability="run" on={run} blocked={noLanguage ? t.run.nothing : null} />
            </ul>
            {abilitiesError !== null && (
              <p className="law-skills-menu__alert" role="alert">
                {t.failed(errorText(abilitiesError, i18n))}
              </p>
            )}
            <div className="law-skills-menu__foot">
              <p className="law-powers__with">{t.with}</p>
              <ul className="law-powers__languages" aria-label={t.with}>
                {languages.map((language) => (
                  <Language key={language.id} language={language} adding={adding} />
                ))}
              </ul>
              {problem !== null && (
                <p className="law-powers__problem" role="alert">
                  {uiText(problem, i18n)}
                </p>
              )}
              <Packages />
            </div>
          </>
        )}
      </div>
    </span>
  );
}
