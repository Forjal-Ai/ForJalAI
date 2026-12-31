/**
 * Recomendación de «Empezar» (T2; simplificada en T6): UNA tarjeta grande con
 * el motor y el modelo, hasta tres porqués en llano, cuatro cifras simples y
 * «Empezar a conversar»; debajo, hasta dos alternativas y el paso al Catálogo,
 * que lleva la lista completa con criterios, fuentes y reglas. La interfaz no
 * decide nada: muestra lo que devuelve el recomendador.
 */

import { ArrowRight, Info, MessageSquare, TriangleAlert } from "lucide-react";
import { Badge, Button, Card } from "../../components";
import { ES, type I18n } from "../../i18n";
import { useI18n } from "../../i18n/I18nProvider";
import {
  differenceText,
  measuredAdvancedLine,
  publishedAdvancedLine,
  type AnswersDto,
  type CandidateDto,
  type RecommendationDto,
} from "../../lib/recommender";
import { isTight } from "../../lib/room";
import { uiText } from "../../lib/uiText";
import { MakeRoomOffer } from "../system/MakeRoom";
import { AnswersLine } from "./AnswersLine";
import {
  downloadFigure,
  memoryFigure,
  notesOf,
  speedFigure,
  textFigure,
  topReasons,
  type Figure,
} from "./figures";

/** Nombre llano: en Sencillo, el modelo (sin el nombre técnico de la
 *  versión del archivo); en Avanzado, la variante exacta. */
export function candidateTitle(candidate: CandidateDto, simple: boolean, i18n: I18n = ES): string {
  return i18n.t.start.candidateTitle(
    simple ? candidate.modelName : candidate.label,
    candidate.engineName,
  );
}

function Figures({ candidate, simple }: { candidate: CandidateDto; simple: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.start.figures;
  const figures: [string, Figure][] = [
    [t.speed, speedFigure(candidate, i18n)],
    [t.download, downloadFigure(candidate, i18n)],
    [t.memory, memoryFigure(candidate, i18n)],
    [t.text, textFigure(candidate, simple, i18n)],
  ];
  return (
    <dl className="law-start__figures">
      {figures.map(([label, figure]) => (
        <div key={label} className="law-start__figure">
          <dt>{label}</dt>
          <dd>
            {figure.value}
            {figure.note !== null && <small>{figure.note}</small>}
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** Lo que hay que saber antes de pulsar: avisos, licencia y qué se instala. */
function BeforeStart({ candidate, simple }: { candidate: CandidateDto; simple: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.start;
  return (
    <>
      {notesOf(candidate).map((note) => (
        <p key={note.code} className="law-engine__hint">
          <Info size={14} aria-hidden="true" /> {uiText(note, i18n)}
        </p>
      ))}
      <MakeRoomOffer shortage={null} tight={isTight(candidate.cautions)} />
      <p className="law-start__muted">
        {t.license(candidate.licenseName)}
        {candidate.licenseStandardOpen ? t.licenseOpen : t.licenseRead}
        {!simple && <> · {candidate.licenseUrl}</>}
      </p>
      {!candidate.engineInstalled && (
        <p className="law-start__muted">{t.alsoInstall(candidate.engineName)}</p>
      )}
    </>
  );
}

export interface RecommendationViewProps {
  recommendation: RecommendationDto;
  answers: AnswersDto;
  /** Frase del equipo; `null` = no se pudo leer. */
  machine: string | null;
  simple: boolean;
  /** Motivo por el que no se puede empezar ahora (p. ej. otro motor en
   *  marcha); `null` = se puede. */
  blockedReason: string | null;
  onInstall: (candidate: CandidateDto) => void;
  /** «Cambiar»: vuelve al cuestionario. */
  onChangeAnswers: () => void;
  onOpenEngineStudio: () => void;
  onOpenCatalog: () => void;
}

export function RecommendationView({
  recommendation,
  answers,
  machine,
  simple,
  blockedReason,
  onInstall,
  onChangeAnswers,
  onOpenEngineStudio,
  onOpenCatalog,
}: RecommendationViewProps) {
  const { recommended, alternatives } = recommendation;
  const i18n = useI18n();
  const t = i18n.t.start;
  const reasons = recommended === null ? [] : topReasons(recommended);

  return (
    <>
      <div className="law-start__chosen">
        <AnswersLine answers={answers} onChange={onChangeAnswers} />
        {machine !== null && <p className="law-start__muted">{machine}</p>}
      </div>

      {recommended === null ? (
        <Card title={t.noneTitle}>
          <p className="law-engine__error" role="alert">
            <TriangleAlert size={14} aria-hidden="true" />{" "}
            {recommendation.noneReason !== null && uiText(recommendation.noneReason, i18n)}
          </p>
          <div className="law-guided__buttons">
            <Button variant="ghost" onClick={onChangeAnswers}>
              {t.back}
            </Button>
            <Button variant="ghost" onClick={onOpenEngineStudio}>
              {t.goEngineStudio}
            </Button>
            <Button variant="secondary" onClick={onOpenCatalog}>
              {t.seeAll}
            </Button>
          </div>
        </Card>
      ) : (
        <Card className="law-start__card--main">
          <div className="law-start__headline">
            <Badge variant="accent">{t.bestForYou}</Badge>
            <h2 className="law-start__name">{candidateTitle(recommended, simple, i18n)}</h2>
          </div>
          {reasons.length > 0 && (
            <ul className="law-start__reasons">
              {reasons.map((reason) => (
                <li key={reason.code}>{uiText(reason, i18n)}</li>
              ))}
            </ul>
          )}
          <Figures candidate={recommended} simple={simple} />
          <BeforeStart candidate={recommended} simple={simple} />
          {!simple && recommended.measured !== null && (
            <p className="law-start__muted">
              {t.speedHere(measuredAdvancedLine(recommended.measured, i18n))}
            </p>
          )}
          {!simple && recommended.published !== null && (
            <p className="law-start__muted">
              {t.speedPublished(
                publishedAdvancedLine(recommended.published, i18n),
                uiText(recommended.published.source, i18n),
              )}
            </p>
          )}
          {!simple && recommended.presentNote !== null && (
            <p className="law-start__muted">{uiText(recommended.presentNote, i18n)}</p>
          )}
          {blockedReason !== null && (
            <p className="law-engine__hint" role="status">
              <Info size={14} aria-hidden="true" /> {blockedReason}
            </p>
          )}
          <div className="law-guided__buttons">
            <Button
              variant="primary"
              icon={<MessageSquare size={16} aria-hidden="true" />}
              disabled={blockedReason !== null}
              onClick={() => onInstall(recommended)}
            >
              {t.startChat}
            </Button>
          </div>
        </Card>
      )}

      {recommended !== null && (
        <section className="law-start__others" aria-label={t.otherOptions}>
          {alternatives.map((alternative) => (
            <Card
              key={alternative.variantId}
              className="law-start__other"
              title={candidateTitle(alternative, simple, i18n)}
              actions={
                alternative.present ? (
                  <Badge variant="success">{t.alreadyDownloaded}</Badge>
                ) : undefined
              }
            >
              {alternative.difference !== null && (
                <p className="law-start__difference">
                  {differenceText(alternative.difference, i18n)}
                </p>
              )}
              <BeforeStart candidate={alternative} simple={simple} />
              <div className="law-guided__buttons">
                <Button
                  variant="secondary"
                  disabled={blockedReason !== null}
                  onClick={() => onInstall(alternative)}
                >
                  {t.startWithThis}
                </Button>
              </div>
            </Card>
          ))}
          <Card className="law-start__other" title={t.moreOptions}>
            <p className="law-start__difference">{t.seeAllHint}</p>
            <div className="law-guided__buttons">
              <Button
                variant="secondary"
                icon={<ArrowRight size={16} aria-hidden="true" />}
                iconPosition="right"
                onClick={onOpenCatalog}
              >
                {t.seeAll}
              </Button>
            </div>
          </Card>
        </section>
      )}
    </>
  );
}
