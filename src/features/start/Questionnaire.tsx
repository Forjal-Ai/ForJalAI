/**
 * Cuestionario de «Empezar» (T2): para qué vas a usarlo (varias respuestas)
 * y qué prefieres (rapidez, equilibrio o calidad). Sin usos marcados =
 * «para todo».
 */

import { Button, Card } from "../../components";
import { ALL_PREFERENCES, ALL_USES, type AnswersDto, type UseDto } from "../../lib/recommender";
import { useT } from "../../i18n/I18nProvider";

export interface QuestionnaireProps {
  answers: AnswersDto;
  onChange: (answers: AnswersDto) => void;
  onSubmit: (answers: AnswersDto) => void;
  /** «Atrás»: vuelve a la bienvenida. */
  onBack: () => void;
  busy: boolean;
  /** Texto del botón principal; por defecto, «Ver mi recomendación». */
  submitLabel?: string;
}

export function Questionnaire({
  answers,
  onChange,
  onSubmit,
  onBack,
  busy,
  submitLabel,
}: QuestionnaireProps) {
  const t = useT().start;
  const toggleUse = (use: UseDto, checked: boolean) => {
    const uses = checked
      ? [...answers.uses, use]
      : answers.uses.filter((current) => current !== use);
    onChange({ ...answers, uses: ALL_USES.filter((candidate) => uses.includes(candidate)) });
  };

  return (
    <Card title={t.questionTitle} description={t.questionDescription}>
      <fieldset className="law-start__group">
        <legend className="law-start__legend">{t.usesLegend}</legend>
        {ALL_USES.map((use) => (
          <label key={use} className="law-guided__option">
            <input
              type="checkbox"
              checked={answers.uses.includes(use)}
              disabled={busy}
              onChange={(event) => toggleUse(use, event.target.checked)}
            />
            {t.uses[use]}
          </label>
        ))}
      </fieldset>

      <fieldset className="law-start__group">
        <legend className="law-start__legend">{t.preferenceLegend}</legend>
        {ALL_PREFERENCES.map((preference) => (
          <label key={preference} className="law-guided__option">
            <input
              type="radio"
              name="law-start-preference"
              checked={answers.preference === preference}
              disabled={busy}
              onChange={() => onChange({ ...answers, preference })}
            />
            <span>
              {t.preferences[preference]}
              <span className="law-sr-only"> — </span>
              <span className="law-start__hint">{t.preferenceHints[preference]}</span>
            </span>
          </label>
        ))}
      </fieldset>

      <div className="law-guided__buttons">
        <Button variant="ghost" disabled={busy} onClick={onBack}>
          {t.back}
        </Button>
        <Button variant="primary" disabled={busy} onClick={() => onSubmit(answers)}>
          {busy ? t.searching : (submitLabel ?? t.seeRecommendation)}
        </Button>
        <Button
          variant="ghost"
          disabled={busy}
          onClick={() => onSubmit({ uses: [], preference: "balanced" })}
        >
          {t.dontKnow}
        </Button>
      </div>
    </Card>
  );
}
