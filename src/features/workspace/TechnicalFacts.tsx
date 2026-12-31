/**
 * «Técnico», en el panel «Detalles» (T10, fase 2; antes era un párrafo corrido): lo que ayuda
 * a entender o a contar un fallo, por grupos y con su nombre. Lo que se suele pegar en otro
 * sitio lleva su botón de copiar.
 */
import type { ReactNode } from "react";
import { CircleAlert, CircleCheck, LoaderCircle } from "lucide-react";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import type { AssistantMessageDto } from "../../lib/inferenceController";
import { CopyButton } from "./CopyButton";
import { formatDuration } from "./details";

export interface TechnicalFactsProps {
  /** La última respuesta; `null` = todavía no hay. */
  answer: AssistantMessageDto | null;
  /** Cuántas veces ha arrancado un motor desde que se abrió la app. */
  generation: number | null;
  droppedEvents: number;
  /** Cómo va el guardado del último turno; `null` = no se ha enviado nada. */
  saving: "pending" | "confirmed" | "failed" | null;
  /** Respuestas que se quedaron a medias la última vez y se han cerrado al abrir. */
  recovered: number;
}

function Fact({
  label,
  children,
  copy,
  code = false,
}: {
  label: string;
  children: ReactNode;
  /** El texto que se copia. */
  copy?: string | null;
  code?: boolean;
}) {
  const t = useI18n().t.chat.tech;
  return (
    <div className="law-tech__fact">
      <dt>{label}</dt>
      <dd>
        {code ? (
          <code title={typeof children === "string" ? children : undefined}>{children}</code>
        ) : (
          children
        )}
        {copy != null && (
          <CopyButton className="law-tech__copy" text={copy} label={null} ariaLabel={t.copy(label)} />
        )}
      </dd>
    </div>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="law-tech__group" aria-label={title}>
      <h4>{title}</h4>
      <dl>{children}</dl>
    </section>
  );
}

export function TechnicalFacts({
  answer,
  generation,
  droppedEvents,
  saving,
  recovered,
}: TechnicalFactsProps) {
  const { t: all, language } = useI18n();
  const t = all.chat.tech;
  const none = all.common.notAvailable;
  const count = (value: number) => numberFormat(language).format(value);
  const time = (ms: number | null | undefined) =>
    ms == null ? none : formatDuration(ms, language);
  const ends: Record<string, string> = t.ends;
  const finish = answer?.finishReason ?? null;
  return (
    <div className="law-tech">
      {answer !== null && (
        <Group title={t.answer}>
          <Fact label={t.finish}>
            {finish === null ? (
              none
            ) : (
              <span>
                {ends[finish] ?? t.otherEnd} <code>{finish}</code>
              </span>
            )}
          </Fact>
          <Fact label={t.reading}>{time(answer.timings?.promptMs)}</Fact>
          <Fact label={t.writing}>{time(answer.timings?.predictedMs)}</Fact>
          <Fact label={t.pieces}>
            {answer.deltaCount == null ? none : count(answer.deltaCount)}
          </Fact>
          <Fact label={t.request} code={answer.requestId !== null} copy={answer.requestId}>
            {answer.requestId ?? none}
          </Fact>
        </Group>
      )}
      <Group title={t.engine}>
        {answer !== null && (
          <Fact label={t.profile} code={answer.profileId !== null} copy={answer.profileId}>
            {answer.profileId ?? none}
          </Fact>
        )}
        <Fact label={t.starts}>{generation === null ? none : count(generation)}</Fact>
        <Fact label={t.dropped}>{count(droppedEvents)}</Fact>
      </Group>
      {(saving !== null || recovered > 0) && (
        <Group title={t.saving}>
          {saving !== null && (
            <Fact label={t.lastTurn}>
              <span className={`law-tech__state law-tech__state--${saving}`} role="status">
                {saving === "pending" ? (
                  <LoaderCircle size={14} className="law-steps__spin" aria-hidden="true" />
                ) : saving === "confirmed" ? (
                  <CircleCheck size={14} aria-hidden="true" />
                ) : (
                  <CircleAlert size={14} aria-hidden="true" />
                )}
                {t.saves[saving]}
              </span>
            </Fact>
          )}
          {recovered > 0 && <Fact label={t.recovered}>{count(recovered)}</Fact>}
        </Group>
      )}
    </div>
  );
}
