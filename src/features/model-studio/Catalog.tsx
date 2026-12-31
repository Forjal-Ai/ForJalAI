/**
 * «Catálogo» (T5, fase 3; unificado en T6): las variantes de la tabla A con
 * el veredicto de ESTE equipo y en el orden del recomendador para las mismas
 * respuestas que «Empezar» (una sola fuente: la primera es su recomendación).
 * La interfaz solo filtra y agrupa, nunca reordena:
 *
 * - arriba, para qué está ordenado, con «Cambiar» (el mismo cuestionario);
 * - filtros por uso (los que documenta la ficha; «sin dato» no cuenta) y
 *   por motor, y «Solo los que caben»;
 * - lo que cabe y lo que no se puede comprobar, a la vista; lo que no cabe,
 *   plegado con su número;
 * - «Instalar y empezar» o «Empezar con este» SOLO en lo que cabe (lo decide
 *   Rust); los dos usan el recorrido de «Empezar» (T2);
 * - en Avanzado, cada fila despliega criterios, medidas y fuentes, y al pie
 *   van las reglas y los modelos que no se ofrecen.
 *
 * La lista crece con la página: sin tope de altura ni desplazamiento propio.
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import { ChevronDown, ChevronRight, CircleAlert, Play, RefreshCw } from "lucide-react";
import { Badge, Button, Card, EmptyState, type BadgeVariant } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import {
  ALL_USES,
  currentAnswers,
  measuredAdvancedLine,
  normalizeAnswers,
  publishedAdvancedLine,
  writeStoredAnswers,
  type AnswersDto,
  type CandidateDto,
  type UseDto,
} from "../../lib/recommender";
import {
  MODEL_ENGINES,
  modelCatalog,
  type CatalogRowDto,
  type FitVerdictDto,
  type ModelCatalogDto,
  type ModelEngineDto,
} from "../../lib/modelInventory";
import { shortageOf } from "../../lib/room";
import { systemFactsGet } from "../../lib/systemFacts";
import { uiText } from "../../lib/uiText";
import { AnswersLine } from "../start/AnswersLine";
import { Questionnaire } from "../start/Questionnaire";
import { downloadFigure, speedFigure } from "../start/figures";
import { MakeRoomOffer } from "../system/MakeRoom";

/** Sin dato que enseñar en esa columna. */
const NO_FIGURE = "—";

const FIT_VARIANT: Record<FitVerdictDto, BadgeVariant> = {
  fits: "success",
  doesNotFit: "danger",
  unverified: "warning",
};

export interface CatalogFilters {
  use: UseDto | null;
  engine: ModelEngineDto | null;
  onlyFits: boolean;
}

/** Filas que pasan los filtros, separadas en «a la vista» y «no caben», en el
 *  orden en que llegan (el del recomendador). */
export function filterCatalog(
  rows: readonly CatalogRowDto[],
  filters: CatalogFilters,
): { shown: CatalogRowDto[]; notFitting: CatalogRowDto[] } {
  const matching = rows.filter(
    (row) =>
      (filters.use === null || row.uses.includes(filters.use)) &&
      (filters.engine === null || row.candidate.engineId === filters.engine),
  );
  const shown = matching.filter((row) =>
    filters.onlyFits ? row.fit.verdict === "fits" : row.fit.verdict !== "doesNotFit",
  );
  const notFitting = filters.onlyFits
    ? []
    : matching.filter((row) => row.fit.verdict === "doesNotFit");
  return { shown, notFitting };
}

/** Todo lo que hay detrás de una fila (Avanzado): puesto, motor, velocidades,
 *  archivo, licencia, criterios y fuentes. */
function RowEvidence({ row }: { row: CatalogRowDto }) {
  const i18n = useI18n();
  const t = i18n.t.models.catalog;
  const s = i18n.t.start;
  const { candidate } = row;
  const { measured, published, speedTier } = candidate;
  const speeds = [
    measured !== null ? measuredAdvancedLine(measured, i18n) : null,
    published !== null
      ? `${publishedAdvancedLine(published, i18n)} (${uiText(published.source, i18n)})`
      : null,
    measured?.counts !== true && published?.applies !== true && speedTier !== null
      ? s.relativeRule(s.speedTiers[speedTier])
      : null,
  ].filter((line): line is string => line !== null);
  const result = !candidate.eligible
    ? candidate.exclusion !== null && uiText(candidate.exclusion, i18n)
    : candidate.rank !== null
      ? s.eligible
      : s.otherVersion(candidate.modelName, candidate.engineName);
  return (
    <details className="law-catalog__evidence">
      <summary>{t.evidence}</summary>
      <dl>
        <div>
          <dt>{t.rank}</dt>
          <dd>{candidate.rank ?? NO_FIGURE}</dd>
        </div>
        <div>
          <dt>{t.result}</dt>
          <dd>{result}</dd>
        </div>
        <div>
          <dt>{t.engine}</dt>
          <dd>
            {candidate.engineName} ({s.engineStatus[candidate.engineStatus]})
          </dd>
        </div>
        <div>
          <dt>{t.speed}</dt>
          {speeds.length === 0 && <dd>{NO_FIGURE}</dd>}
          {speeds.map((line) => (
            <dd key={line}>{line}</dd>
          ))}
        </div>
        <div>
          <dt>{t.usesScore}</dt>
          <dd>{candidate.usesScore}</dd>
        </div>
        {candidate.present && (
          <div>
            <dt>{t.file}</dt>
            <dd>
              {candidate.presentPath !== null
                ? s.alreadyDownloadedAt(candidate.presentPath)
                : s.alreadyDownloaded}
            </dd>
            {candidate.presentNote !== null && <dd>{uiText(candidate.presentNote, i18n)}</dd>}
          </div>
        )}
        <div>
          <dt>{t.license}</dt>
          <dd>
            {candidate.licenseName} · {candidate.licenseUrl}
          </dd>
        </div>
        <div>
          <dt>{t.modelCard}</dt>
          <dd>
            <code>{candidate.modelCard}</code>
          </dd>
        </div>
        {row.variantNote !== null && row.variantNote.source !== null && (
          <div>
            <dt>{t.variantDifference}</dt>
            <dd>{uiText(row.variantNote.source, i18n)}</dd>
          </div>
        )}
      </dl>
      <dl className="law-catalog__criteria">
        {candidate.evidence.map((item, i) => (
          <div key={i}>
            <dt>{uiText(item.criterion, i18n)}</dt>
            <dd>
              {uiText(item.value, i18n)} — {uiText(item.source, i18n)}
            </dd>
          </div>
        ))}
      </dl>
    </details>
  );
}

function CatalogRow({
  row,
  simple,
  onStart,
  onRoom,
}: {
  row: CatalogRowDto;
  simple: boolean;
  onStart: (candidate: CandidateDto) => void;
  /** Se ha hecho sitio para él. */
  onRoom: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.models;
  const { candidate, fit } = row;
  // Solo la primera del recomendador: con un filtro que la esconda, ninguna
  // otra hereda el distintivo.
  const best = candidate.rank === 1;
  const speed = fit.verdict === "fits" ? speedFigure(candidate, i18n) : null;
  return (
    <Card
      className={`law-model law-catalog__row${best ? " law-catalog__row--best" : ""}`}
    >
      <div className="law-catalog__what">
        <h3 className="law-model__title">{simple ? candidate.modelName : candidate.label}</h3>
        <div className="law-model__badges">
          {best && <Badge variant="accent">{t.catalog.bestForYou}</Badge>}
          <Badge variant="neutral">{candidate.engineName}</Badge>
          {candidate.present && <Badge variant="info">{t.catalog.present}</Badge>}
        </div>
        {row.variantNote !== null && (
          <p className="law-catalog__variant">{uiText(row.variantNote.text, i18n)}</p>
        )}
        {fit.verdict !== "fits" && <p className="law-model__reason">{uiText(fit.reason, i18n)}</p>}
        <MakeRoomOffer shortage={shortageOf(fit.reason)} onRoom={onRoom} />
      </div>
      <dl className="law-catalog__cells">
        <div>
          <dt>{t.catalog.fitLabel}</dt>
          <dd>
            <Badge variant={FIT_VARIANT[fit.verdict]}>{t.fit[fit.verdict]}</Badge>
          </dd>
        </div>
        <div>
          <dt>{t.catalog.speedLabel}</dt>
          <dd>
            {speed === null ? NO_FIGURE : speed.value}
            {speed !== null && speed.note !== null && <small>{speed.note}</small>}
          </dd>
        </div>
        <div>
          <dt>{t.catalog.usesLabel}</dt>
          <dd>
            {row.uses.length === 0
              ? NO_FIGURE
              : row.uses.map((use) => i18n.t.start.usesShort[use]).join(", ")}
          </dd>
        </div>
        <div>
          <dt>{t.catalog.downloadLabel}</dt>
          <dd>{downloadFigure(candidate, i18n).value}</dd>
        </div>
      </dl>
      {row.start !== null && (
        <div className="law-model__actions">
          <Button
            size="sm"
            variant={best ? "primary" : "secondary"}
            icon={<Play size={14} />}
            onClick={() => onStart(candidate)}
          >
            {row.start === "startWithThis" ? t.catalog.startWithThis : t.catalog.install}
          </Button>
        </div>
      )}
      {!simple && <RowEvidence row={row} />}
    </Card>
  );
}

export interface CatalogProps {
  simple: boolean;
  onStart: (candidate: CandidateDto) => void;
}

type Load =
  | { kind: "loading" }
  | { kind: "failed"; message: string }
  | { kind: "ready"; catalog: ModelCatalogDto };

export function Catalog({ simple, onStart }: CatalogProps) {
  const i18n = useI18n();
  const t = i18n.t.models;
  const desktop = isTauriRuntime();
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  const [filters, setFilters] = useState<CatalogFilters>({ use: null, engine: null, onlyFits: false });
  const [showNotFitting, setShowNotFitting] = useState(false);
  const [answers, setAnswers] = useState<AnswersDto>(currentAnswers);
  /** Respuestas a medio cambiar; `null` = cuestionario cerrado. */
  const [draft, setDraft] = useState<AnswersDto | null>(null);

  const refresh = useCallback(
    async (wanted: AnswersDto) => {
      setLoad({ kind: "loading" });
      try {
        setLoad({ kind: "ready", catalog: await modelCatalog(wanted) });
      } catch (rejection) {
        setLoad({ kind: "failed", message: errorText(rejection, i18n) });
      }
    },
    [i18n],
  );
  /** Con más memoria libre caben otros: se vuelve a medir, y se ordena otra vez. */
  const remeasure = async () => {
    await systemFactsGet(true).catch(() => null);
    await refresh(answers);
  };
  const sortFor = (submitted: AnswersDto) => {
    const normalized = normalizeAnswers(submitted);
    // Las mismas respuestas que «Empezar»: cambiarlas aquí también las cambia allí.
    writeStoredAnswers(normalized);
    setAnswers(normalized);
    setDraft(null);
    void refresh(normalized);
  };

  useEffect(() => {
    if (desktop) void refresh(answers);
    // Solo al montar: el idioma no obliga a volver a evaluar.
  }, [desktop]);

  const groups = useMemo(
    () => (load.kind === "ready" ? filterCatalog(load.catalog.rows, filters) : null),
    [load, filters],
  );

  if (!desktop) {
    return (
      <Card>
        <EmptyState title={t.desktopOnly} />
      </Card>
    );
  }
  if (load.kind === "loading") {
    return (
      <Card>
        <p className="law-models__status" role="status">
          {t.catalog.loading}
        </p>
      </Card>
    );
  }
  if (load.kind === "failed" || groups === null) {
    return (
      <Card>
        <EmptyState
          icon={<CircleAlert size={32} />}
          title={t.catalog.loadFailed}
          description={load.kind === "failed" ? load.message : undefined}
          action={
            <Button icon={<RefreshCw size={16} />} onClick={() => void refresh(answers)}>
              {t.refresh}
            </Button>
          }
        />
      </Card>
    );
  }

  if (draft !== null) {
    return (
      <Questionnaire
        answers={draft}
        onChange={setDraft}
        onSubmit={sortFor}
        onBack={() => setDraft(null)}
        busy={false}
        submitLabel={t.catalog.sortAgain}
      />
    );
  }

  const { catalog } = load;
  const chip = (pressed: boolean, label: string, onClick: () => void) => (
    <Button
      key={label}
      size="sm"
      variant={pressed ? "primary" : "secondary"}
      aria-pressed={pressed}
      onClick={onClick}
    >
      {label}
    </Button>
  );

  return (
    <div className="law-models law-catalog">
      <AnswersLine
        label={t.catalog.sortedFor}
        answers={catalog.answers}
        onChange={() => setDraft(catalog.answers)}
      />
      <div className="law-catalog__filters">
        <div className="law-catalog__filter" role="group" aria-label={t.catalog.useLabel}>
          <span className="law-catalog__filter-label">{t.catalog.useLabel}</span>
          {chip(filters.use === null, t.catalog.all, () => setFilters({ ...filters, use: null }))}
          {ALL_USES.map((use) =>
            chip(filters.use === use, i18n.t.start.uses[use], () => setFilters({ ...filters, use })),
          )}
        </div>
        <div className="law-catalog__filter" role="group" aria-label={t.catalog.engineLabel}>
          <span className="law-catalog__filter-label">{t.catalog.engineLabel}</span>
          {chip(filters.engine === null, t.catalog.all, () =>
            setFilters({ ...filters, engine: null }),
          )}
          {MODEL_ENGINES.map((engine) =>
            chip(filters.engine === engine, t.engine[engine], () =>
              setFilters({ ...filters, engine }),
            ),
          )}
        </div>
        <label className="law-model__check">
          <input
            type="checkbox"
            checked={filters.onlyFits}
            onChange={(event) => setFilters({ ...filters, onlyFits: event.target.checked })}
          />
          {t.catalog.onlyFits}
        </label>
      </div>

      <div className="law-models__bar">
        <span className="law-models__count">
          {t.catalog.count(groups.shown.length, catalog.rows.length)}
        </span>
      </div>

      {groups.shown.length === 0 && groups.notFitting.length === 0 && (
        <Card>
          <EmptyState title={t.catalog.noneMatch} />
        </Card>
      )}
      {groups.shown.length === 0 && groups.notFitting.length > 0 && (
        <p className="law-models__status">{t.catalog.noneFits}</p>
      )}
      <div className="law-catalog__list">
        {groups.shown.map((row) => (
          <CatalogRow
              key={row.candidate.variantId}
              row={row}
              simple={simple}
              onStart={onStart}
              onRoom={() => void remeasure()}
            />
        ))}
      </div>

      {groups.notFitting.length > 0 && (
        <>
          <Button
            variant="ghost"
            icon={showNotFitting ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
            aria-expanded={showNotFitting}
            onClick={() => setShowNotFitting((value) => !value)}
          >
            {showNotFitting ? t.catalog.hideNotFitting : t.catalog.notFitting(groups.notFitting.length)}
          </Button>
          {showNotFitting && (
            <div className="law-catalog__list">
              {groups.notFitting.map((row) => (
                <CatalogRow
                  key={row.candidate.variantId}
                  row={row}
                  simple={simple}
                  onStart={onStart}
                  onRoom={() => void remeasure()}
                />
              ))}
            </div>
          )}
        </>
      )}

      {!simple && (
        <Card
          title={i18n.t.start.rules}
          description={`${t.catalog.knowledge(
            catalog.knowledgeVersion,
            catalog.knowledgeGatheredOn,
          )} ${i18n.t.start.usesCounted(
            catalog.effectiveUses.map((use) => i18n.t.start.uses[use]).join(", "),
          )}`}
          className="law-models__warnings"
        >
          <ol>
            {catalog.rules.map((rule) => (
              <li key={rule.code}>{uiText(rule, i18n)}</li>
            ))}
          </ol>
        </Card>
      )}
      {!simple && (
        <Card title={t.catalog.excludedTitle} className="law-models__warnings">
          <ul>
            {catalog.excludedModels.map((excluded) => (
              <li key={excluded.what}>
                <strong>{excluded.what}</strong>: {uiText(excluded.reason, i18n)} (
                {uiText(excluded.source, i18n)})
              </li>
            ))}
          </ul>
        </Card>
      )}
    </div>
  );
}
