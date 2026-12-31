/**
 * Velocidad habitual por modelo, con barras, y debajo la de cada perfil con el
 * que se usó. La cifra es la del recomendador; sin respuestas suficientes no
 * hay barra, para que no se lea como una velocidad.
 */

import { Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import {
  discarded,
  speedFigure,
  type GroupSpeedDto,
  type ModelSpeedDto,
  type PerformanceReportDto,
  type ProfileSpeedDto,
} from "../../lib/performance";
import { usePreferences } from "../../lib/preferences";
import { guidedEngineLabel } from "../../lib/strataGuided";

/** Cómo se miran todas las filas: la misma escala para poder compararlas. */
interface Scale {
  /** La velocidad más alta que tiene barra. */
  max: number;
  minAnswers: number;
  window: number;
  simple: boolean;
}

/** Barra propia, desde cero. Es un refuerzo: la cifra va escrita al lado. */
function Bar({ value, max, thin }: { value: number; max: number; thin?: boolean }) {
  const height = thin === true ? 6 : 12;
  return (
    <svg
      className={`law-perf__bar${thin === true ? " law-perf__bar--thin" : ""}`}
      width="100%"
      height={height}
      aria-hidden="true"
      focusable="false"
    >
      <rect width={`${(value / max) * 100}%`} height={height} rx={height / 4} />
    </svg>
  );
}

/** Cifra y barra, o qué falta para tenerlas. */
function Speed({ group, scale, thin }: { group: GroupSpeedDto; scale: Scale; thin?: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.performance;
  const { tokensPerSecond: speed, enough, counted, answers } = group;
  const figure = speed === null ? null : speedFigure(speed, scale.simple, i18n.language);
  if (figure !== null && speed !== null && enough) {
    return (
      <>
        <p className="law-perf__speed">
          <strong>{t.speedOf(figure)}</strong>
          <span className="law-perf__note">
            {scale.simple ? t.answers(answers) : t.usedOf(counted, answers)}
          </span>
        </p>
        <Bar value={speed} max={scale.max} thin={thin} />
      </>
    );
  }
  return (
    <p className="law-perf__speed">
      <span className="law-perf__note">
        {figure !== null && !scale.simple
          ? t.notCounting(figure, counted, scale.minAnswers)
          : t.missing(scale.minAnswers - counted)}
      </span>
    </p>
  );
}

/** `repeated`: otro perfil de la lista se llama igual (al crear dos seguidos
 *  llevan el mismo nombre); su identificador es lo único que los distingue. */
function ProfileRow({
  profile,
  scale,
  repeated,
}: {
  profile: ProfileSpeedDto;
  scale: Scale;
  repeated: boolean;
}) {
  const t = useI18n().t.performance;
  const { id, name } = profile;
  const missing =
    id === null
      ? scale.simple ? t.setupUnknown : t.profileUnknown
      : scale.simple ? t.setupGone : t.profileGone(id);
  return (
    <li>
      <p className="law-perf__name">
        {name ?? missing}
        {repeated && <span className="law-perf__note"> ({id})</span>}
      </p>
      <Speed group={profile} scale={scale} thin />
    </li>
  );
}

function ModelRow({ model, scale }: { model: ModelSpeedDto; scale: Scale }) {
  const t = useI18n().t.performance;
  const name = (scale.simple ? null : model.label) ?? model.name ?? t.unnamed;
  const unused = discarded(model, scale.window);
  return (
    <li className="law-perf__model" aria-label={name}>
      <h4>
        {name}
        {model.engine !== null && (
          <span className="law-perf__note">{guidedEngineLabel(model.engine)}</span>
        )}
      </h4>
      <Speed group={model} scale={scale} />
      {unused > 0 && <p className="law-perf__note">{t.discarded(unused)}</p>}
      {model.profiles.length > 1 && (
        <div className="law-perf__profiles">
          <p className="law-perf__note">{scale.simple ? t.bySetup : t.byProfile}</p>
          <ul>
            {model.profiles.map((profile) => (
              <ProfileRow
                key={profile.id ?? ""}
                profile={profile}
                scale={scale}
                repeated={
                  profile.name !== null &&
                  model.profiles.filter((other) => other.name === profile.name).length > 1
                }
              />
            ))}
          </ul>
        </div>
      )}
    </li>
  );
}

export function SpeedCard({ report }: { report: PerformanceReportDto }) {
  const t = useI18n().t.performance;
  const simple = usePreferences().userMode === "simple";
  const { models, rule, elsewhere } = report;
  const speeds = models
    .flatMap((model) => [model, ...model.profiles])
    .filter((group) => group.enough)
    .map((group) => group.tokensPerSecond ?? 0);
  const scale: Scale = {
    max: Math.max(...speeds, 1),
    minAnswers: rule.minAnswers,
    window: rule.window,
    simple,
  };
  const known = models.filter((model) => model.recognized);
  const others = models.filter((model) => !model.recognized);
  const list = (rows: ModelSpeedDto[]) => (
    <ul className="law-perf__models">
      {rows.map((model) => (
        <ModelRow key={model.key} model={model} scale={scale} />
      ))}
    </ul>
  );
  return (
    <Card
      title={t.speedTitle}
      description={simple ? t.speedSimple : t.speedAdvanced(rule.window, rule.minAnswers, rule.minTokens)}
    >
      {models.length === 0 && elsewhere === 0 && <p className="law-perf__plain">{t.noModels}</p>}
      {elsewhere > 0 && <p className="law-perf__note">{t.elsewhere(elsewhere)}</p>}
      {known.length > 0 && list(known)}
      {others.length > 0 && (
        <section className="law-perf__others" aria-label={t.others}>
          <h4>{t.others}</h4>
          <p className="law-perf__note">{t.othersHint}</p>
          {list(others)}
        </section>
      )}
      {models.length > 0 && (
        <p className="law-perf__foot">{simple ? t.mixedSetup : t.mixedProfile}</p>
      )}
    </Card>
  );
}
