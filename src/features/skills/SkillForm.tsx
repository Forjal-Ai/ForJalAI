/**
 * Escribir una habilidad, o cambiar una que se escribió aquí (T9, fase 1a). Lo escrito
 * sigue ahí al ir a otra sección. Dice si le cabe al modelo que está cargado: cada
 * equipo tiene el suyo.
 */
import { useId, useState } from "react";
import { Button } from "../../components";
import { errorText } from "../../lib/contractError";
import { useManagedEngineStatus } from "../../lib/managedEngineStatus";
import { usePreferences } from "../../lib/preferences";
import {
  estimatedTokens,
  isSkillName,
  MAX_SKILL_DESCRIPTION,
  roomForSkills,
  toSkillName,
  type SkillText,
} from "../../lib/skills";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import "./skills.css";

export const EMPTY_SKILL: SkillText = { name: "", description: "", body: "" };

const sameText = (one: SkillText, other: SkillText): boolean =>
  one.name === other.name && one.description === other.description && one.body === other.body;

/** Parte del contexto a partir de la que se dice cuánto ocupa. */
const NOTICEABLE = 0.1;

/** Lo que ocupa y si le cabe al modelo cargado. */
function Fit({ body }: { body: string }) {
  const { t: all, language } = useI18n();
  const t = all.skills;
  const { userMode } = usePreferences();
  const { result } = useManagedEngineStatus();
  const model = result?.models.find(
    ({ status, contextTokens }) => status === "loaded" && contextTokens !== null,
  );
  const tokens = estimatedTokens(body);
  const count = (value: number) =>
    numberFormat(language, { maximumFractionDigits: 0 }).format(value);
  const parts: string[] = [];
  if (userMode === "advanced") parts.push(t.tokens(count(tokens)));
  if (model !== undefined && model.contextTokens !== null) {
    const share = tokens / model.contextTokens;
    parts.push(
      tokens > roomForSkills(model.contextTokens)
        ? t.fitsNot(model.id)
        : share >= NOTICEABLE
          ? t.fitsTight(model.id, count(share * 100))
          : t.fits(model.id),
    );
  }
  if (tokens === 0 || parts.length === 0) return null;
  return <p className="law-skill-form__fit">{parts.join(" ")}</p>;
}

export function SkillForm({
  value,
  editing,
  saving,
  error,
  onChange,
  onSave,
  onCancel,
}: {
  value: SkillText;
  /** Cómo estaba la que se cambia: su nombre se queda. `null` = es una nueva. */
  editing: SkillText | null;
  saving: boolean;
  error: unknown;
  onChange: (value: SkillText) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.skills;
  const id = useId();
  /** Se ha pulsado «Guardar» y falta algo: se dice qué, no se desactiva el botón. */
  const [incomplete, setIncomplete] = useState(false);
  /** Se ha pulsado «Cancelar» con algo escrito: se pregunta antes de tirarlo. */
  const [leaving, setLeaving] = useState(false);
  const count = (amount: number) => numberFormat(i18n.language).format(amount);
  const used = Array.from(value.description.trim()).length;
  const name = value.name.replace(/-$/, "");
  const complete =
    isSkillName(name) &&
    used > 0 &&
    used <= MAX_SKILL_DESCRIPTION &&
    value.body.trim() !== "";
  const empty = sameText(value, EMPTY_SKILL);
  const untouched = sameText(value, editing ?? EMPTY_SKILL) || sameText(value, t.sample);
  const set = (change: Partial<SkillText>) => {
    setIncomplete(false);
    setLeaving(false);
    onChange({ ...value, ...change });
  };
  return (
    <form
      className="law-skill-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (complete) onSave();
        else setIncomplete(true);
      }}
    >
      <div className="law-skill-view__head">
        <h3 className="law-skill-view__title">
          {editing === null ? t.writeTitle : t.editTitle(value.name)}
        </h3>
        {editing === null && (
          <Button size="sm" disabled={!empty} onClick={() => set(t.sample)}>
            {t.example}
          </Button>
        )}
      </div>
      <div className="law-skill-form__field">
        <label htmlFor={`${id}-name`}>{t.name}</label>
        <input
          id={`${id}-name`}
          className="law-skill-form__name"
          value={value.name}
          disabled={editing !== null}
          autoComplete="off"
          spellCheck={false}
          aria-describedby={`${id}-name-hint`}
          onChange={(event) => set({ name: toSkillName(event.target.value) })}
        />
        <p id={`${id}-name-hint`}>{editing === null ? t.nameHint : t.nameFixed}</p>
      </div>
      <div className="law-skill-form__field">
        <label htmlFor={`${id}-when`}>{t.when}</label>
        <textarea
          id={`${id}-when`}
          rows={3}
          value={value.description}
          aria-describedby={`${id}-when-hint`}
          aria-invalid={used > MAX_SKILL_DESCRIPTION || undefined}
          onChange={(event) => set({ description: event.target.value })}
        />
        <p
          id={`${id}-when-hint`}
          className={used > MAX_SKILL_DESCRIPTION ? "law-skill-form__over" : undefined}
        >
          {t.whenHint(count(used), count(MAX_SKILL_DESCRIPTION))}
        </p>
      </div>
      <div className="law-skill-form__field">
        <label htmlFor={`${id}-body`}>{t.body}</label>
        <textarea
          id={`${id}-body`}
          className="law-skill-form__body"
          rows={12}
          value={value.body}
          aria-describedby={`${id}-body-hint`}
          onChange={(event) => set({ body: event.target.value })}
        />
        <p id={`${id}-body-hint`}>{t.bodyHint}</p>
      </div>
      {incomplete && (
        <p className="law-skill-view__error" role="alert">
          {t.missing}
        </p>
      )}
      {error !== null && (
        <p className="law-skill-view__error" role="alert">
          {errorText(error, i18n)}
        </p>
      )}
      {leaving ? (
        <div className="law-skill-view__foot" role="alertdialog" aria-label={t.discardAsk}>
          <span className="law-skill-form__fit">{t.discardAsk}</span>
          <Button autoFocus onClick={() => setLeaving(false)}>
            {t.keepWriting}
          </Button>
          <Button variant="danger" onClick={onCancel}>
            {t.discard}
          </Button>
        </div>
      ) : (
        <div className="law-skill-view__foot">
          <Fit body={value.body} />
          <Button variant="ghost" onClick={() => (untouched ? onCancel() : setLeaving(true))}>
            {i18n.t.common.cancel}
          </Button>
          <Button variant="primary" type="submit" disabled={saving}>
            {saving ? t.saving : t.save}
          </Button>
        </div>
      )}
    </form>
  );
}
