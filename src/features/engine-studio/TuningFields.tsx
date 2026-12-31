/**
 * Ajustes finos de un perfil: dibuja los controles que dice Rust
 * (`KnobDto`), agrupados y todos en «Automático» mientras no se toquen. No
 * sabe de flags ni de límites: lo escrito lo valida Rust.
 */
import { Fragment, useEffect, useState, type ReactNode } from "react";
import { Info, RotateCcw } from "lucide-react";
import { Button, Select, Toggle } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { I18n } from "../../i18n";
import { formatInteger, numberFormat } from "../../i18n/format";
import { gpuDisplayName, systemFactsGet, type GpuFactsDto } from "../../lib/systemFacts";
import {
  KNOB_GROUPS,
  knobApplies,
  parseAmount,
  setTuning,
  type KnobDto,
  type KnobGroup,
  type Tuning,
  type TuningValue,
} from "../../lib/tuning";
import { FieldMsg, NumberListField, type FieldIssue } from "./field-helpers";
import "./engine-studio.css";

/** Tamaños de contexto que se eligen con un clic. */
const CONTEXT_SIZES = [8_192, 16_384, 32_768, 65_536, 131_072, 262_144, 524_288, 1_048_576];

export function ContextSizes({
  min,
  max,
  value,
  onPick,
}: {
  min: number;
  max: number;
  value: number | null;
  onPick: (tokens: number) => void;
}) {
  const { t, language } = useI18n();
  return (
    <div className="law-tuning__sizes" role="group" aria-label={t.tuning.sizes}>
      {CONTEXT_SIZES.filter((size) => size >= min && size <= max).map((size) => (
        <button
          key={size}
          type="button"
          className="law-tuning__size"
          aria-pressed={size === value}
          onClick={() => onPick(size)}
        >
          {`${formatInteger(size / 1024, language)}K`}
        </button>
      ))}
    </div>
  );
}

/** Tarjetas NVIDIA del equipo (`null` = aún no se sabe o no se pudo leer). */
function useCards(): GpuFactsDto[] | null {
  const [cards, setCards] = useState<GpuFactsDto[] | null>(null);
  useEffect(() => {
    let current = true;
    systemFactsGet(false)
      .then(({ facts }) => current && setCards(facts.gpus.filter((gpu) => gpu.vendor === "nvidia")))
      .catch(() => {
        // Sin lectura se escriben los números a mano.
      });
    return () => {
      current = false;
    };
  }, []);
  return cards;
}

/** Elegir tarjetas marcándolas; la primera marcada es la principal. */
export function CardsField({
  label,
  hint,
  values,
  invalid,
  onCommit,
}: {
  label: string;
  hint?: string;
  values: number[];
  invalid: boolean;
  onCommit: (cards: number[]) => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.tuning;
  const cards = useCards();
  const known = cards !== null && cards.length > 0 && values.every((card) => cards.some(({ index }) => index === card));
  if (!known) return <NumberListField label={`${label}. ${t.cardNumbers}`} values={values} onCommit={onCommit} invalid={invalid} />;
  return (
    <fieldset className="law-tuning__cards">
      <legend className="law-profiles__field-label">{label}</legend>
      {cards.map((card) => (
        <label key={card.index} className="law-tuning__card">
          <input
            type="checkbox"
            checked={values.includes(card.index)}
            onChange={(event) =>
              onCommit(
                event.target.checked ? [...values, card.index] : values.filter((index) => index !== card.index),
              )
            }
          />
          <span>
            {t.card(card.index, gpuDisplayName(card, i18n))}
            {cards.length > 1 && values[0] === card.index && ` (${t.mainCard})`}
          </span>
        </label>
      ))}
      <small className="law-profiles__hint law-profiles__hint--block">
        {hint !== undefined && `${hint} `}
        {t.cardsNone}
        {cards.length > 1 && ` ${t.cardsOrder}`}
      </small>
    </fieldset>
  );
}

/** Cifra que puede quedarse vacía (automático). */
function AmountInput({
  value,
  decimals,
  placeholder,
  invalid,
  onCommit,
  language,
}: {
  value: TuningValue | undefined;
  decimals: boolean;
  placeholder: string;
  invalid: boolean;
  onCommit: (value: number | string | undefined) => void;
  language: I18n["language"];
}) {
  const show = (amount: TuningValue | undefined) => {
    if (amount === undefined) return "";
    return language === "es" ? String(amount).replace(".", ",") : String(amount);
  };
  const [raw, setRaw] = useState(() => show(value));
  useEffect(() => {
    // Solo cambia lo escrito si el valor cambió por otro lado.
    setRaw((current) => (parseAmount(current, decimals) === value ? current : show(value)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value, decimals]);
  return (
    <input
      inputMode={decimals ? "decimal" : "numeric"}
      className={invalid ? "law-profiles__input law-profiles__input--invalid" : "law-profiles__input"}
      value={raw}
      placeholder={placeholder}
      onChange={(event) => {
        setRaw(event.target.value);
        onCommit(parseAmount(event.target.value, decimals));
      }}
    />
  );
}

/** Lo que usa hoy la configuración, en palabras (`null` = no se dice). */
function currentText(knob: KnobDto, i18n: I18n): string | null {
  const { current, control, id } = knob;
  if (control.kind === "choice") {
    return typeof current === "string" ? (i18n.t.tuning.knobs[id]?.options?.[current] ?? null) : null;
  }
  if (control.kind === "number" && typeof current === "number") {
    return numberFormat(i18n.language, { maximumFractionDigits: 2 }).format(current);
  }
  return null;
}

export function KnobField({
  knob,
  value,
  issue,
  onChange,
}: {
  knob: KnobDto;
  value: TuningValue | undefined;
  issue?: FieldIssue;
  onChange: (value: TuningValue | undefined) => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.tuning;
  const text = t.knobs[knob.id];
  // Rust y el diccionario van a la par (lo exige una prueba).
  if (text === undefined) return null;
  const { control } = knob;
  const now = currentText(knob, i18n);
  const automatic = now === null ? t.automatic : t.automaticNow(now);
  const note = typeof value === "string" ? text.notes?.[value] : undefined;
  const hint = (
    <small className="law-profiles__hint law-profiles__hint--block">
      {text.hint}
      {knob.changesAnswers && ` ${t.changesAnswers}`}
    </small>
  );

  if (control.kind === "switch") {
    return (
      <div className="law-profiles__field law-profiles__field--wide">
        <Toggle
          checked={value === true}
          onChange={(on) => onChange(on ? true : undefined)}
          label={text.label}
          description={text.hint}
        />
        <FieldMsg issue={issue} />
      </div>
    );
  }
  if (control.kind === "cards") {
    return (
      <div className="law-profiles__field law-profiles__field--wide">
        <CardsField
          label={text.label}
          hint={control.max > 1 ? text.hint : undefined}
          values={Array.isArray(value) ? value : []}
          invalid={issue?.level === "error"}
          onCommit={(cards) => onChange(cards.length === 0 ? undefined : cards)}
        />
        <FieldMsg issue={issue} />
      </div>
    );
  }
  if (control.kind === "choice") {
    return (
      <div className="law-profiles__field">
        <Select
          label={text.label}
          options={[
            { value: "", label: automatic },
            ...control.options.map((option) => ({ value: option, label: text.options?.[option] ?? option })),
          ]}
          value={typeof value === "string" ? value : ""}
          onValueChange={(next) => onChange(next === "" ? undefined : next)}
        />
        {hint}
        {note !== undefined && <strong className="law-tuning__note">{note}</strong>}
        <FieldMsg issue={issue} />
      </div>
    );
  }
  return (
    <div className="law-profiles__field">
      <label className="law-profiles__field">
        <span className="law-profiles__field-label">
          {control.unit === "" ? text.label : `${text.label} · ${t.units[control.unit] ?? control.unit}`}
        </span>
        <AmountInput
          value={value}
          decimals={control.decimals}
          placeholder={automatic}
          invalid={issue?.level === "error"}
          onCommit={onChange}
          language={i18n.language}
        />
      </label>
      {knob.id === "maxContext" && (
        <ContextSizes
          min={control.min}
          max={control.max}
          value={typeof value === "number" ? value : null}
          onPick={onChange}
        />
      )}
      {hint}
      <FieldMsg issue={issue} />
    </div>
  );
}

export function TuningFields({
  knobs,
  tuning,
  issues,
  onChange,
  children,
}: {
  knobs: readonly KnobDto[];
  tuning: Tuning;
  /** Hallazgos por campo (`tuning.<id>`). */
  issues: Record<string, FieldIssue>;
  onChange: (tuning: Tuning) => void;
  /** Campos propios del motor, por apartado. */
  children?: Partial<Record<KnobGroup, ReactNode>>;
}) {
  const { t: messages } = useI18n();
  const t = messages.tuning;
  const count = Object.keys(tuning).length;
  return (
    <div className="law-profiles__grid law-tuning__grid">
      <p className="law-profiles__hint law-profiles__field--wide">
        <Info size={14} aria-hidden="true" />
        {t.intro}
      </p>
      {count > 0 && (
        <div className="law-profiles__field--wide law-tuning__reset">
          <span>{t.changed(count)}</span>
          <Button
            variant="secondary"
            size="sm"
            icon={<RotateCcw size={14} aria-hidden="true" />}
            onClick={() => onChange({})}
          >
            {t.reset}
          </Button>
        </div>
      )}
      {KNOB_GROUPS.map((group) => {
        const shown = knobs.filter((knob) => knob.group === group && knobApplies(knob, tuning));
        const own = children?.[group];
        if (shown.length === 0 && !own) return null;
        return (
          <Fragment key={group}>
            <p className="law-profiles__section-title">{t.groups[group]}</p>
            {group === "experts" && (
              <p className="law-profiles__hint law-profiles__field--wide">{t.expertsIntro}</p>
            )}
            {own}
            {shown.map((knob) => (
              <KnobField
                key={knob.id}
                knob={knob}
                value={tuning[knob.id]}
                issue={issues[`tuning.${knob.id}`]}
                onChange={(value) => onChange(setTuning(tuning, knobs, knob.id, value))}
              />
            ))}
          </Fragment>
        );
      })}
    </div>
  );
}
