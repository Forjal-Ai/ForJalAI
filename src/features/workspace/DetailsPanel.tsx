/**
 * Panel lateral «Detalles» del chat (T3b, fase 3; Avanzado y ventana
 * experimental). Se abre y se cierra desde la cabecera y se recuerda.
 *
 * - **Motor**: estado (aquí, y no además en el menú del chip: el estado se
 *   ve una sola vez), motor y versión, perfil, contexto, «Reiniciar» (D3:
 *   con confirmación y nunca con una respuesta en curso) y Engine Studio.
 * - **Última respuesta**: velocidad, tokens y duración que informó el motor.
 * - **Respuestas anteriores** (T6, fase 5; plegado): las mismas cifras de cada
 *   una, de la más reciente a la más antigua, y al desplegarla lo demás. Bajo
 *   las respuestas ya no hay cifras: aquí no se pierde ninguna.
 * - **Conversación**: contexto usado, con barra, y lo que hay de ella en el disco (T12).
 * - **Técnico** (plegado): lo demás (generación, petición, avisos de la
 *   ruta…), que llega como `technical`.
 *
 * Solo presentación: el estado y las acciones los da `Workspace`.
 */
import { useState, type ReactNode } from "react";
import { Cpu, FoldVertical, RotateCw } from "lucide-react";
import { Badge, Button, type BadgeVariant } from "../../components";
import { formatKept, type ConversationMemoryDto } from "../../lib/diskMemory";
import { formatTokens } from "../../lib/engine";
import { describeRejection } from "../../lib/profiles";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { isTerminalPhase, type AssistantMessageDto } from "../../lib/inferenceController";
import { dateFormat } from "../../i18n/format";
import {
  formatDuration,
  formatTokenCount,
  responseFigures,
  type ContextUsage,
  type PastResponse,
} from "./details";

export interface DetailsPanelProps {
  statusLabel: string;
  statusVariant: BadgeVariant;
  /** «Basalt b6123», «Basalt» (versión sin dato) o `null` sin motor. */
  engineLabel: string | null;
  /** «Perfil lanzado» o, en la ventana experimental, «Perfil de prueba». */
  profileLabel: string;
  profileId: string | null;
  contextTokens: number | null;
  /** `null`: «Reiniciar» no aplica (p. ej. la ventana experimental). */
  restart: {
    enabled: boolean;
    /** Por qué no se puede ahora (se muestra si `enabled` es falso). */
    hint: string | null;
    run: () => Promise<void>;
  } | null;
  onOpenEngineStudio: (() => void) | null;
  lastResponse: AssistantMessageDto | null;
  /** Las anteriores, de la más reciente a la más antigua. */
  past: readonly PastResponse[];
  usage: ContextUsage | null;
  /** Lo que hay de ella en el disco (T12); `null` = no se sabe, o no aplica. */
  memory: ConversationMemoryDto | null;
  /** Resumir la conversación (T10, fase 2); `null` = no aplica. */
  compact: {
    /** `null`: ahora no se puede, o no hay nada que resumir. */
    run: (() => void) | null;
    running: boolean;
  } | null;
  technical: ReactNode;
}

function Figure({ label, value }: { label: string; value: string | null }) {
  const { t } = useI18n();
  return (
    <div className="law-details__figure">
      <dt>{label}</dt>
      <dd className={value === null ? "law-details__figure--none" : undefined}>
        {value ?? t.common.notAvailable}
      </dd>
    </div>
  );
}

/** Una respuesta anterior: cuándo, a qué pregunta y sus cifras; al desplegarla,
 *  lo demás que se sabe de ella. */
function PastItem({ response, question }: PastResponse) {
  const { t: all, language } = useI18n();
  const t = all.chat;
  const figures = responseFigures(response, language);
  const line = [figures.speed, figures.tokens, figures.duration].filter((item) => item !== null);
  const written = response.timings?.predictedMs ?? null;
  const rest: [string, string][] = [
    [t.writingLabel, written === null ? all.common.notAvailable : formatDuration(written, language)],
    [t.finishLabel, response.finishReason ?? t.notReported],
    [t.profileLaunched, response.profileId ?? t.notReported],
    [t.requestLabel, response.requestId ?? t.notReported],
    [t.deltasLabel, response.deltaCount == null ? t.notObserved : String(response.deltaCount)],
  ];
  return (
    <li>
      <details className="law-details__past-item">
        <summary>
          <span className="law-details__past-question">{question}</span>
          <span className="law-details__past-line">
            <time>
              {dateFormat(language, { hour: "2-digit", minute: "2-digit" }).format(
                response.createdAtMs,
              )}
            </time>
            {" · "}
            {line.length > 0 ? line.join(" · ") : t.noEngineFigures}
          </span>
        </summary>
        <dl className="law-details__list">
          {rest.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </details>
    </li>
  );
}

function RestartControl({ restart }: { restart: NonNullable<DetailsPanelProps["restart"]> }) {
  const i18n = useI18n();
  const t = i18n.t.chat;
  const no = i18n.t.common.no;
  const [confirming, setConfirming] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const confirm = async () => {
    setConfirming(false);
    setRunning(true);
    setError(null);
    try {
      await restart.run();
    } catch (rejection) {
      // El rechazo de Rust es un objeto `{code, message}` (T3b 4b-4).
      setError(describeRejection(rejection, i18n));
    } finally {
      setRunning(false);
    }
  };

  if (confirming) {
    return (
      <div className="law-details__confirm" role="alert">
        <span>{t.restartConfirm}</span>
        <span className="law-details__actions">
          <Button size="sm" onClick={() => void confirm()} disabled={!restart.enabled}>
            {t.yesRestart}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
            {no}
          </Button>
        </span>
      </div>
    );
  }
  return (
    <>
      <Button
        size="sm"
        variant="secondary"
        disabled={!restart.enabled || running}
        title={!restart.enabled && restart.hint !== null ? restart.hint : undefined}
        onClick={() => setConfirming(true)}
      >
        <RotateCw size={14} aria-hidden="true" />
        {running ? t.restarting : t.restart}
      </Button>
      {error !== null && (
        <p className="law-workspace__error" role="alert">
          {t.restartFailed(error)}
        </p>
      )}
    </>
  );
}

/** Memoria en disco (T12): si la conversación está guardada, y qué ahorró al volver a ella. Con un
 *  motor que no guarda, y sin nada de antes, no hay nada que contar. */
function MemoryFacts({ memory }: { memory: ConversationMemoryDto | null }) {
  const { t: all, language } = useI18n();
  const t = all.chat;
  if (memory === null || (!memory.works && memory.bytes === null)) return null;
  const { bytes, recoveredMs, rereadMs } = memory;
  return (
    <dl className="law-details__list">
      <div>
        <dt>{t.onDisk}</dt>
        <dd>{bytes === null ? t.notOnDisk : formatKept(bytes, language)}</dd>
      </div>
      {recoveredMs !== null && rereadMs !== null && (
        <div>
          <dt>{t.onReturn}</dt>
          <dd>
            {t.recovered(formatDuration(recoveredMs, language), formatDuration(rereadMs, language))}
          </dd>
        </div>
      )}
    </dl>
  );
}

export function DetailsPanel(props: DetailsPanelProps) {
  const i18n = useI18n();
  const t = i18n.t.chat;
  const noData = i18n.t.common.notAvailable;
  const percentFormat = numberFormat(i18n.language, { style: "percent", maximumFractionDigits: 0 });
  const figures =
    props.lastResponse === null ? null : responseFigures(props.lastResponse, i18n.language);
  const usage = props.usage;
  const last = props.lastResponse;
  // Sin ninguna cifra se dice por qué: aún está escribiendo, o el motor no las dio.
  const whyNone =
    last === null || last.usage !== null || last.timings !== null
      ? null
      : isTerminalPhase(last.phase)
        ? t.noMetrics
        : t.figuresAtEnd;
  return (
    // `section` con nombre = región «Detalles técnicos» (la barra de
    // conversaciones es la única zona complementaria del chat).
    <section id="law-chat-details" className="law-details" aria-label={t.detailsRegion}>
      <section className="law-details__section" aria-labelledby="law-details-engine">
        <h3 id="law-details-engine" className="law-details__title">
          {t.engine}
        </h3>
        <Badge variant={props.statusVariant} dot>
          {props.statusLabel}
        </Badge>
        <dl className="law-details__list">
          <div>
            <dt>{t.engine}</dt>
            <dd>{props.engineLabel ?? noData}</dd>
          </div>
          <div>
            <dt>{props.profileLabel}</dt>
            <dd>{props.profileId ?? noData}</dd>
          </div>
          <div>
            <dt>{t.contextMax}</dt>
            <dd>{formatTokens(props.contextTokens, i18n)}</dd>
          </div>
        </dl>
        {(props.restart !== null || props.onOpenEngineStudio !== null) && (
          <div className="law-details__actions">
            {props.restart !== null && <RestartControl restart={props.restart} />}
            {props.onOpenEngineStudio !== null && (
              <Button size="sm" variant="ghost" onClick={props.onOpenEngineStudio}>
                <Cpu size={14} aria-hidden="true" />
                {i18n.t.nav["engine-studio"]}
              </Button>
            )}
          </div>
        )}
      </section>

      <section className="law-details__section" aria-labelledby="law-details-last">
        <h3 id="law-details-last" className="law-details__title">
          {t.lastResponse}
        </h3>
        {figures === null ? (
          <p className="law-details__empty">{t.noResponsesYet}</p>
        ) : (
          <dl className="law-details__figures">
            <Figure label={t.speedLabel} value={figures.speed} />
            <Figure label={t.tokensLabel} value={figures.tokens} />
            <Figure label={t.durationLabel} value={figures.duration} />
          </dl>
        )}
        {whyNone !== null && <p className="law-details__empty">{whyNone}</p>}
      </section>

      {props.past.length > 0 && (
        <details className="law-details__section">
          <summary className="law-details__title">
            {t.pastResponses} ({numberFormat(i18n.language).format(props.past.length)})
          </summary>
          <ol className="law-details__past-list">
            {props.past.map((item) => (
              <PastItem key={item.response.id} {...item} />
            ))}
          </ol>
        </details>
      )}

      <section className="law-details__section" aria-labelledby="law-details-conversation">
        <h3 id="law-details-conversation" className="law-details__title">
          {t.conversation}
        </h3>
        <p className="law-details__label">{t.contextUsed}</p>
        {usage === null ? (
          <p className="law-details__empty">{noData}</p>
        ) : (
          <>
            <div
              className="law-details__bar"
              role="meter"
              aria-label={t.contextUsed}
              aria-valuemin={0}
              aria-valuemax={usage.max}
              aria-valuenow={Math.min(usage.used, usage.max)}
              aria-valuetext={t.contextValueText(percentFormat.format(usage.fraction))}
            >
              <span
                className="law-details__bar-fill"
                style={{ width: `${(usage.fraction * 100).toFixed(1)}%` }}
              />
            </div>
            <p className="law-details__bar-text">
              {t.contextUsedText(
                numberFormat(i18n.language).format(usage.used),
                formatTokenCount(usage.max, i18n.language),
                percentFormat.format(usage.fraction),
              )}
            </p>
          </>
        )}
        <MemoryFacts memory={props.memory} />
        {props.compact !== null && (
          <div className="law-details__compact">
            <Button
              size="sm"
              variant="secondary"
              disabled={props.compact.run === null}
              aria-describedby="law-details-compact"
              onClick={() => props.compact?.run?.()}
            >
              <FoldVertical size={14} aria-hidden="true" />
              {props.compact.running ? t.compact.running : t.compact.run}
            </Button>
            <p id="law-details-compact" className="law-details__empty">
              {t.compact.hint}
            </p>
          </div>
        )}
      </section>

      <details className="law-details__section">
        <summary className="law-details__title">{t.technical}</summary>
        <div className="law-details__tech-body">{props.technical}</div>
      </details>
    </section>
  );
}
