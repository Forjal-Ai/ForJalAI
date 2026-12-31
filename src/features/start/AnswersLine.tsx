/**
 * Lo elegido en el cuestionario, en una línea: «Programar · Respuestas
 * rápidas · Cambiar». Igual en «Empezar» y en el Catálogo.
 */

import { Button } from "../../components";
import { useT } from "../../i18n/I18nProvider";
import type { AnswersDto } from "../../lib/recommender";

export interface AnswersLineProps {
  answers: AnswersDto;
  onChange: () => void;
  /** Texto delante («Ordenado para:»). */
  label?: string;
}

export function AnswersLine({ answers, onChange, label }: AnswersLineProps) {
  const t = useT().start;
  const uses =
    answers.uses.length > 0
      ? answers.uses.map((use) => t.uses[use]).join(", ")
      : label === undefined
        ? t.forEverything
        : t.everything;
  return (
    <p className="law-answers">
      {label !== undefined && <span className="law-answers__label">{label}</span>}
      <strong>{uses}</strong>
      <span aria-hidden="true">·</span>
      <strong>{t.preferencesShort[answers.preference]}</strong>
      <span aria-hidden="true">·</span>
      <Button variant="ghost" size="sm" onClick={onChange}>
        {t.change}
      </Button>
    </p>
  );
}
