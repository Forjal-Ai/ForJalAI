/**
 * Resultados de las pruebas de velocidad, aparte de las cifras del chat. Cada
 * uno dice cuánto cambió entre repeticiones; una comparación, además, quién
 * gana y permite guardar el más rápido. Nada se guarda sin pulsarlo.
 */
import { useCallback, useEffect, useState } from "react";
import { CircleAlert, Save, Trash2 } from "lucide-react";
import { Button } from "../../components";
import type { I18n } from "../../i18n";
import { useI18n } from "../../i18n/I18nProvider";
import { formatInteger, numberFormat } from "../../i18n/format";
import { errorText } from "../../lib/contractError";
import { llamaProfilesCreate, llamaProfilesUpdate, type LlamaProfileDto } from "../../lib/llamaService";
import { formatDay, speedFigure } from "../../lib/performance";
import { usePreferences } from "../../lib/preferences";
import { notifyProfilesChanged } from "../../lib/profiles";
import {
  UNSTEADY_PERCENT,
  automaticSplit,
  differsBeyondSplit,
  speedTestDelete,
  speedTestResults,
  withTuning,
  type FigureDto,
  type FiguresDto,
  type FinishedTestDto,
  type MeasurementDto,
  type SpeedTestDto,
} from "../../lib/speedTest";
import { guidedEngineLabel } from "../../lib/strataGuided";
import { formatGiB } from "../../lib/systemFacts";
import { sameTuning, type Tuning, type TuningValue } from "../../lib/tuning";

/** Cuántos se ven antes de pedir el resto. */
export const FIRST_RESULTS = 5;

const percent = (value: number, i18n: I18n) =>
  `${numberFormat(i18n.language, { maximumFractionDigits: 1 }).format(value)} %`;

/** Un ajuste con su nombre: «Capas en la tarjeta: 1». */
export function settingText(id: string, chosen: TuningValue, i18n: I18n): string {
  const knobs: Readonly<Record<string, { label: string; options?: Readonly<Record<string, string>> }>> =
    i18n.t.tuning.knobs;
  const value =
    typeof chosen === "string"
      ? (knobs[id]?.options?.[chosen] ?? chosen)
      : typeof chosen === "number"
        ? numberFormat(i18n.language, { maximumFractionDigits: 3 }).format(chosen)
        : String(chosen);
  return `${knobs[id]?.label ?? id}: ${value}`;
}

/** Los ajustes con sus nombres: «Capas en la tarjeta: 1 · …». */
function tuningText(tuning: Tuning, i18n: I18n): string {
  const parts = Object.entries(tuning).map(([id, chosen]) => settingText(id, chosen, i18n));
  return parts.length === 0 ? i18n.t.performance.test.allAutomatic : parts.join(" · ");
}

function Figures({ name, figures, simple }: { name: string | null; figures: FiguresDto; simple: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  // Por debajo de 10, sin decimales no se distinguen dos repartos.
  const figure = ({ median, variationPercent }: FigureDto) =>
    [speedFigure(median, simple && median >= 10, i18n.language), percent(variationPercent, i18n)] as const;
  const unsteady = [figures.write, figures.read, figures.rewrite].some(
    (one) => one !== null && one.variationPercent > UNSTEADY_PERCENT,
  );
  return (
    <div className="law-speed__figures">
      {name !== null && <p className="law-perf__name">{name}</p>}
      <p className="law-perf__speed">
        <strong>{t.writes(...figure(figures.write))}</strong>
        <span>{figures.read === null ? t.readUnknown : t.reads(...figure(figures.read))}</span>
        {figures.rewrite !== null && <span>{t.rewrites(...figure(figures.rewrite))}</span>}
      </p>
      {unsteady && <p className="law-speed__warning">{t.unsteady}</p>}
    </div>
  );
}

function Details({ test, sides }: { test: SpeedTestDto; sides: readonly [string, string] }) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const d = t.details;
  const none = i18n.t.performance.noData;
  const { engine, system, model } = test;
  const rows: [string, string][] = [
    [
      d.engine,
      [guidedEngineLabel("llama-cpp"), engine.version, engine.build && `(${engine.build})`].filter(Boolean).join(" "),
    ],
    ...system.cards.map((card): [string, string] => [
      d.card,
      [card.name ?? none, formatGiB(card.memoryTotalBytes, i18n), d.driver(card.driver ?? none)].join(" · "),
    ]),
    [d.computer, [system.cpu ?? none, d.ram(formatGiB(system.ramTotalBytes, i18n))].join(" · ")],
    [d.model, [model.file, model.quantization ?? none, formatGiB(model.sizeBytes, i18n)].join(" · ")],
  ];
  const each = (rounds: MeasurementDto["rounds"]) =>
    rounds
      .map((round) => speedFigure((round.writtenTokens / round.writtenMs) * 1000, false, i18n.language))
      .join(" · ");
  const measured = (m: MeasurementDto): [string, string][] => [
    [d.settings, tuningText(m.tuning, i18n)],
    [d.context, m.contextTokens === null ? none : `${formatInteger(m.contextTokens, i18n.language)} tokens`],
    [d.cache, d.cacheState[m.cache]],
    [d.free, d.freeBefore(formatGiB(m.freeVramBytes, i18n), formatGiB(m.freeRamBytes, i18n))],
    [d.rounds, each(m.rounds)],
    ...(m.rewrites === undefined ? [] : [[d.rewrites, each(m.rewrites)] as [string, string]]),
    [d.args, m.args.join(" ")],
  ];
  const list = (items: [string, string][]) => (
    <dl>
      {items.map(([label, value], index) => (
        <div key={index}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
  return (
    <details className="law-speed__details">
      <summary>{d.title}</summary>
      {list(rows)}
      {test.b !== null && <p className="law-perf__name">{sides[0]}</p>}
      {list(measured(test.a))}
      {test.b !== null && (
        <>
          <p className="law-perf__name">{sides[1]}</p>
          {list(measured(test.b))}
        </>
      )}
    </details>
  );
}

/** Guardar el reparto que ganó, si no era el que ya tenía el perfil. */
function Keep({ test, profiles }: { test: SpeedTestDto; profiles: readonly LlamaProfileDto[] }) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const best = test.b!.tuning;
  const profile = profiles.find((item) => item.id === test.profile.id);
  // Borrado, o ya con otro modelo: lo medido no vale para lo que hay ahora.
  if (profile === undefined || profile.modelPath.split(/[\\/]/).pop() !== test.model.file) {
    return <p className="law-perf__note">{t.profileGone}</p>;
  }
  const already = profiles.find(
    (item) =>
      item.modelPath === profile.modelPath &&
      item.exePath === profile.exePath &&
      sameTuning(item.tuning ?? {}, best),
  );
  if (already !== undefined) return <p className="law-perf__note">{t.alreadyKept(already.name)}</p>;
  // Si desde entonces se ha editado, no se pisa lo que haya puesto.
  const untouched = sameTuning(profile.tuning ?? {}, test.a.tuning);
  const save = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
      notifyProfilesChanged();
    } catch (reason) {
      setError(reason);
    } finally {
      setBusy(false);
    }
  };
  const next = withTuning(profile, best);
  return (
    <>
      <div className="law-guided__buttons">
        {untouched && (
          <Button
            variant="primary"
            size="sm"
            disabled={busy}
            icon={<Save size={14} aria-hidden="true" />}
            onClick={() => void save(() => llamaProfilesUpdate(next))}
          >
            {t.keepIn(profile.name)}
          </Button>
        )}
        <Button
          size="sm"
          disabled={busy}
          onClick={() => void save(() => llamaProfilesCreate({ ...next, id: "", name: t.newName(profile.name) }))}
        >
          {t.keepNew}
        </Button>
      </div>
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {errorText(error, i18n)}
        </p>
      )}
    </>
  );
}

function Verdict({
  test,
  sides,
  profiles,
}: {
  test: SpeedTestDto;
  sides: readonly [string, string];
  profiles: readonly LlamaProfileDto[];
}) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const { winner, by, gainPercent, slower } = test.verdict!;
  if (winner === null || by === null || gainPercent === null) return <p className="law-speed__verdict">{t.tie}</p>;
  return (
    <>
      <p className="law-speed__verdict">
        {t.wins[by](sides[winner === "a" ? 0 : 1], `${formatInteger(Math.round(gainPercent), i18n.language)} %`)}
        {slower.map((measure) => ` ${t.slower[measure]}`)}
        {winner === "a" && ` ${t.keepAsIs}`}
      </p>
      {winner === "b" && (
        <>
          {differsBeyondSplit(test.a, test.b!) && <p className="law-speed__warning">{t.differs}</p>}
          <Keep test={test} profiles={profiles} />
        </>
      )}
    </>
  );
}

function Result({
  test,
  profiles,
  onDelete,
}: {
  test: SpeedTestDto;
  profiles: readonly LlamaProfileDto[];
  /** `null` = no está guardado. */
  onDelete: (() => Promise<void>) | null;
}) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const simple = usePreferences().userMode === "simple";
  const [asking, setAsking] = useState(false);
  const automatic = automaticSplit(test.a.tuning);
  const sides = [
    t.sideA,
    test.b !== null && automatic !== null && sameTuning(automatic, test.b.tuning) ? t.sideAutomatic : t.sideOther,
  ] as const;
  return (
    <li className="law-speed__result" aria-label={test.profile.name}>
      <h4>
        {test.profile.name}
        <span className="law-perf__note">
          {test.model.name ?? test.model.file} · {formatDay(test.finishedAtMs, i18n.language)}
        </span>
      </h4>
      {!test.currentMethod && <p className="law-perf__note">{t.oldMethod}</p>}
      <Figures name={test.b === null ? null : sides[0]} figures={test.figuresA} simple={simple} />
      {test.figuresB !== null && <Figures name={sides[1]} figures={test.figuresB} simple={simple} />}
      {test.verdict !== null && <Verdict test={test} sides={sides} profiles={profiles} />}
      {!simple && <Details test={test} sides={sides} />}
      {onDelete !== null && (
        <div className="law-guided__buttons">
          {asking ? (
            <>
              <span className="law-perf__note">{t.deleteAsk}</span>
              <Button variant="danger" size="sm" onClick={() => void onDelete()}>
                {t.deleteYes}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setAsking(false)}>
                {i18n.t.common.cancel}
              </Button>
            </>
          ) : (
            <Button
              variant="ghost"
              size="sm"
              icon={<Trash2 size={14} aria-hidden="true" />}
              onClick={() => setAsking(true)}
            >
              {t.delete}
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

export function SpeedTestResults({
  profiles,
  last,
}: {
  profiles: readonly LlamaProfileDto[];
  /** La última prueba de esta sesión: al cambiar, se relee la lista. */
  last: FinishedTestDto | null;
}) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const [results, setResults] = useState<SpeedTestDto[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [all, setAll] = useState(false);
  const finishedAt = last?.finishedAtMs ?? null;

  const load = useCallback(async () => {
    try {
      setResults(await speedTestResults());
      setError(null);
    } catch (reason) {
      setError(reason);
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load, finishedAt]);

  const remove = async (id: string) => {
    try {
      await speedTestDelete(id);
      await load();
    } catch (reason) {
      setError(reason);
    }
  };
  // Lo que no se pudo guardar se enseña igual, mientras dure la sesión.
  const unsaved = last !== null && !last.saved ? last.result : null;
  if (results.length === 0 && unsaved === null && error === null) return null;
  const shown = all ? results : results.slice(0, FIRST_RESULTS);
  return (
    <section className="law-speed__results" aria-label={t.results}>
      <h4>{t.results}</h4>
      <p className="law-perf__note">{t.resultsHint}</p>
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {errorText(error, i18n)}
        </p>
      )}
      <ul>
        {unsaved !== null && <Result test={unsaved} profiles={profiles} onDelete={null} />}
        {shown.map((test) => (
          <Result key={test.id} test={test} profiles={profiles} onDelete={() => remove(test.id)} />
        ))}
      </ul>
      {results.length > shown.length && (
        <Button size="sm" variant="ghost" onClick={() => setAll(true)}>
          {i18n.t.performance.showAll(results.length)}
        </Button>
      )}
    </section>
  );
}
