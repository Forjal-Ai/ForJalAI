/**
 * Mensaje del AI Workspace (Fase 2.1E.3B.5).
 *
 * Reglas de esta pieza:
 * - El contenido del asistente se pinta con `MarkdownView` (T3, fase 1):
 *   Markdown a elementos React con lista blanca, HTML del modelo como texto
 *   literal, enlaces no navegables e imágenes como texto. Nunca
 *   `dangerouslySetInnerHTML`. El mensaje del usuario y el razonamiento
 *   siguen en TEXTO PLANO (`pre-wrap`).
 * - El razonamiento vive en un `<details>` cerrado por defecto y jamás se
 *   mezcla con el contenido (T3, fase 4): «Pensando…» mientras solo llega
 *   razonamiento y «Ver razonamiento» en cuanto hay respuesta o el turno
 *   termina. Sin razonamiento del motor no se muestra nada.
 * - Acciones bajo la respuesta (T3, fase 4): «Copiar» (Markdown original) y
 *   «Reintentar» cuando el componente padre lo ofrece (solo en la última
 *   respuesta cancelada, fallida o desconectada: decisión D2).
 * - Las cifras del motor no van aquí (T6, fase 5): están en «Detalles», las
 *   de la última respuesta y las de las anteriores. Solo la ventana
 *   experimental las conserva bajo cada respuesta (`figures`): salen del DTO
 *   del controlador y lo ausente se declara «no disponible».
 * - Un turno cancelado/fallado se representa como tal; el parcial se muestra
 *   porque el controlador lo conserva.
 * - T8 (fase 1c): bajo cada pregunta y cada respuesta, lo que se puede hacer con
 *   ellas (`MessageActions`), si el padre lo ofrece (solo la ruta protegida).
 * - T3b (fase 3): la pregunta va en una burbuja a la derecha, con las fichas
 *   de los adjuntos encima del texto. Bajo cada respuesta, una sola línea en
 *   los dos modos: «Copiar», «Reintentar» si procede y la hora. En Sencillo,
 *   también qué modelo la escribió: se puede cambiar a mitad de conversación
 *   (T6, fase 5d); en Avanzado ya lo dice la cabecera.
 */

import { memo, useDeferredValue, useMemo, type ReactNode } from "react";
import { FileText, RotateCcw, TriangleAlert } from "lucide-react";
import { Badge } from "../../components";
import {
  isTerminalPhase,
  type AssistantMessageDto,
  type ChatMessageDto,
} from "../../lib/inferenceController";
import { isFile, isImage, type AttachmentDto } from "../../lib/attachments";
import { formatSize, splitMessage } from "./attachments";
import { responseDurationMs, responseFigures } from "./details";
import { CopyButton } from "./CopyButton";
import { FileChip } from "./FileChip";
import { Shot } from "./Shot";
import { AnswerTools, QuestionTools, type MessageActions } from "./MessageActions";
import { plainErrorMessage,
  technicalErrorMessage, plainPhaseLabel } from "./plainText";
import { MarkdownView } from "./markdown/MarkdownView";
import { Permission } from "../apps/Permission";
import { Changes } from "../coding/Changes";
import { SkillNote, Steps } from "../coding/Steps";
import { useI18n } from "../../i18n/I18nProvider";
import { dateFormat, numberFormat } from "../../i18n/format";
import type { Language } from "../../i18n";

function formatTime(ms: number, language: Language): string {
  return dateFormat(language, { hour: "2-digit", minute: "2-digit" }).format(new Date(ms));
}

/** Se conserva aquí por compatibilidad: la lógica vive en `details.ts`. */
export { responseDurationMs };

const NO_FILES: readonly AttachmentDto[] = [];

/** Fases en las que la respuesta no viaja al modelo y se puede reintentar (D2). */
export const RETRYABLE_PHASES: ReadonlySet<AssistantMessageDto["phase"]> = new Set([
  "cancelled",
  "failed",
  "disconnected",
]);

export interface MessageItemProps {
  message: ChatMessageDto;
  /** La conversación en la que está: ahí se guarda lo leído de sus archivos. */
  conversationId?: string | null;
  /** Detalle técnico: Avanzado o ventana experimental. */
  technical: boolean;
  /** Cifras del motor bajo la respuesta (solo la ventana experimental). */
  figures: boolean;
  /**
   * «Reintentar» (D2): el padre lo pasa solo para la última respuesta y solo
   * si es reintentable. `retryDisabled` lo deshabilita (turno en curso o chat
   * bloqueado) sin ocultarlo.
   */
  onRetry?: () => void;
  retryDisabled?: boolean;
  /** Editar, contestar otra vez y versiones (T8, fase 1c); sin ellas, no salen. */
  actions?: MessageActions;
  /** La pregunta que contesta este mensaje, o él mismo. */
  questionId?: string;
  /** Las versiones de esa pregunta, si tiene más de una. */
  versions?: readonly string[];
  /** La pregunta tiene debajo su respuesta. */
  answered?: boolean;
  /** Hay una respuesta en marcha u otra operación: nada de esto se puede. */
  locked?: boolean;
  /** En la conversación no caben más mensajes. */
  full?: boolean;
  /** Hay un modelo listo para contestar. */
  ready?: boolean;
  /** El menú de «Contestar con…», solo mientras está abierto en este mensaje. */
  modelMenu?: ReactNode;
  /** Se está cambiando una pregunta anterior: esto quedará en la otra versión. */
  aside?: boolean;
  /** Es la pregunta que se está cambiando. */
  editing?: boolean;
}

/**
 * Burbuja del usuario (T3 · fase 4): lo escrito y, si el mensaje lleva
 * adjuntos (formato de `attachments.ts`), una ficha por archivo con su
 * nombre y tamaño; el contenido se despliega a petición. El texto guardado
 * no cambia: solo se presenta separado.
 */
function UserBody({
  content,
  files,
  conversationId,
}: {
  content: string;
  /** Los que ha leído Rust (T13). */
  files: readonly AttachmentDto[];
  conversationId: string | null;
}) {
  const { language, t } = useI18n();
  const { text, attachments } = useMemo(() => splitMessage(content), [content]);
  const images = files.filter(isImage);
  const documents = files.filter(isFile);
  return (
    <>
      {images.length > 0 && (
        <ul className="law-shots" aria-label={t.files.picture.sent}>
          {images.map((image) => (
            <li key={image.id}>
              <Shot image={image} conversationId={conversationId} />
            </li>
          ))}
        </ul>
      )}
      {attachments.length + documents.length > 0 && (
        <ul className="law-attach__sent" aria-label={t.chat.attachmentsSent}>
          {documents.map((file) => (
            <li key={file.id}>
              <FileChip file={file} conversationId={conversationId} />
            </li>
          ))}
          {attachments.map((item, index) => (
            <li key={`${index}-${item.name}`}>
              <details className="law-attach__sent-item">
                <summary className="law-attach__chip">
                  <FileText size={14} aria-hidden="true" />
                  <span className="law-attach__name" title={item.name}>
                    {item.name}
                  </span>
                  <span className="law-attach__size">
                    {formatSize(new TextEncoder().encode(item.content).length, language)}
                  </span>
                </summary>
                <pre className="law-attach__preview">{item.content}</pre>
              </details>
            </li>
          ))}
        </ul>
      )}
      {text !== "" && <div className="law-workspace__message-body">{text}</div>}
    </>
  );
}

/** `memo`: mientras se escribe la última respuesta, las demás no se repintan. */
export const MessageItem = memo(function MessageItem({
  message,
  conversationId = null,
  technical,
  figures: showFigures,
  onRetry,
  retryDisabled = false,
  actions,
  questionId,
  versions,
  answered = false,
  locked = false,
  full = false,
  ready = false,
  modelMenu,
  aside = false,
  editing = false,
}: MessageItemProps) {
  // Durante el streaming el Markdown se reanaliza con cada fragmento: el valor
  // diferido deja que React posponga ese trabajo si llegan fragmentos más
  // rápido de lo que se pinta (el texto final siempre se pinta entero).
  const deferredContent = useDeferredValue(message.content);
  const i18n = useI18n();
  const { language } = i18n;
  const t = i18n.t.chat;
  const noData = i18n.t.common.notAvailable;
  const tools =
    actions === undefined || questionId === undefined
      ? null
      : { actions, questionId, versions, locked, full };

  if (message.role === "user") {
    return (
      <article
        className={`law-workspace__message law-workspace__message--user${
          editing ? " law-workspace__message--editing" : ""
        }${aside ? " law-workspace__message--aside" : ""}`}
      >
        {/* T3b: sin cabecera visible (la burbuja ya dice quién habla); el
            nombre y la hora quedan para lectores de pantalla. */}
        <header className="law-workspace__message-header law-sr-only">
          <span className="law-workspace__message-role">{t.you}</span>
          <time className="law-workspace__message-time">
            {formatTime(message.createdAtMs, language)}
          </time>
        </header>
        <UserBody
          content={message.content}
          files={message.files ?? NO_FILES}
          conversationId={conversationId}
        />
        {tools !== null && <QuestionTools {...tools} answered={answered} />}
      </article>
    );
  }

  const assistant = message;
  const terminal = isTerminalPhase(assistant.phase);
  const hasReasoning = assistant.reasoningContent !== null && assistant.reasoningContent !== "";
  const hasMetrics = assistant.usage !== null || assistant.timings !== null;
  const usage = assistant.usage;
  const timings = assistant.timings;
  // «Pensando…»: el motor manda razonamiento y aún no hay respuesta.
  const thinking = hasReasoning && !terminal && assistant.content === "";
  const working =
    assistant.reading != null ||
    assistant.writing != null ||
    assistant.working != null ||
    assistant.permission != null ||
    (assistant.steps ?? []).some(({ status }) => status === "running" || status === "waiting");
  const phaseLabel = technical
    ? t.phaseTechnical[assistant.phase]
    : plainPhaseLabel(assistant.phase, i18n);
  /** Hay algo que decir de cómo va o de cómo acabó. En Sencillo, mientras
   *  contesta ya lo dicen el cursor y el cuadro de escritura. */
  const hasStatus =
    assistant.cancelUncertain === true ||
    assistant.phase === "cancelling" ||
    (terminal && assistant.phase !== "completed");
  const figures = responseFigures(assistant, language);

  return (
    <article
      className={`law-workspace__message law-workspace__message--assistant${terminal ? "" : " law-workspace__message--live"}${aside ? " law-workspace__message--aside" : ""}`}
    >
      <header
        className={`law-workspace__message-header${technical || hasStatus ? "" : " law-sr-only"}`}
      >
        <span
          className={`law-workspace__message-role${technical ? "" : " law-sr-only"}`}
        >
          {/* El id real lo reporta el motor en el `meta` del primer
              fragmento (2.1E.3B.5.1); si aún no llegó, se declara. En
              Sencillo el modelo ya se ve en el chip del composer. */}
          {technical
            ? t.assistantWithModel(assistant.meta?.model ?? t.modelNotReported)
            : t.assistant}
        </span>
        <div className="law-workspace__message-status">
          {!terminal && (
            <Badge variant="info" dot>
              {phaseLabel}
            </Badge>
          )}
          {assistant.cancelUncertain && (
            <Badge variant="warning">{t.cancelUncertain}</Badge>
          )}
          {terminal && assistant.phase !== "completed" && (
            <Badge variant={assistant.phase === "cancelled" ? "neutral" : "danger"}>
              {phaseLabel}
            </Badge>
          )}
        </div>
      </header>

      {hasReasoning && (
        // Un solo `<details>` en los dos estados: si el usuario lo abrió
        // mientras pensaba, sigue abierto cuando llega la respuesta.
        <details
          className={`law-workspace__reasoning${thinking ? " law-workspace__reasoning--thinking" : ""}`}
        >
          <summary>{thinking ? t.thinking : t.showReasoning}</summary>
          <div className="law-workspace__reasoning-body">{assistant.reasoningContent}</div>
        </details>
      )}

      {/* Lo que ha mirado para contestar (Programar), y las aplicaciones que ha usado. */}
      <Steps message={assistant} technical={technical} />

      <div className="law-workspace__message-body law-workspace__message-body--markdown">
        {assistant.content === "" && !terminal ? (
          // Si está pensando o mirando archivos, ya lo dice la línea de arriba.
          !thinking && !working && <span className="law-workspace__pending">{t.waitingText}</span>
        ) : (
          <MarkdownView text={deferredContent} />
        )}
      </div>

      {/* Lo que propone cambiar en el proyecto (Programar). */}
      <Changes message={assistant} />

      <SkillNote message={assistant} />

      {/* Algo espera a que el usuario conteste. Lo último: la vista sigue el final, y con los
          cambios detrás se quedaba medio tapado. */}
      {assistant.permission != null && <Permission permission={assistant.permission} />}

      {assistant.error !== null && (
        <p className="law-workspace__message-error" role="alert">
          <TriangleAlert size={14} aria-hidden="true" />
          {technical ? (
            <span>
              <code>{assistant.error.code}</code> —{" "}
              {technicalErrorMessage(assistant.error.code, assistant.error.message, i18n)}
            </span>
          ) : (
            <span>{plainErrorMessage(assistant.error.code, assistant.error.message, i18n)}</span>
          )}
        </p>
      )}

      {/* Paró por falta de sitio, del modelo o de ForJalAI, y no porque hubiera terminado. */}
      {assistant.finishReason === "length" && (
        <p className="law-workspace__message-warning">{t.cutShort}</p>
      )}
      {assistant.finishReason === "tooLong" && (
        <p className="law-workspace__message-warning">{t.cutLong}</p>
      )}

      {/* Se le ha parado: pedía archivos sin acabar. */}
      {assistant.finishReason !== null && assistant.finishReason in i18n.t.coding.stopped && (
        <p className="law-workspace__message-warning">
          {i18n.t.coding.stopped[assistant.finishReason as keyof typeof i18n.t.coding.stopped]}
        </p>
      )}

      {assistant.eventsDropped && (
        <p className="law-workspace__message-warning">
          {technical ? t.droppedTechnical : t.droppedSimple}
        </p>
      )}

      {terminal && (
        <div className="law-workspace__message-actions">
          {assistant.content !== "" && (
            <CopyButton text={assistant.content} ariaLabel={t.copyMessage} />
          )}
          {onRetry !== undefined && (
            <button
              type="button"
              className="law-copy"
              onClick={onRetry}
              disabled={retryDisabled}
              title={t.retryTitle}
            >
              <RotateCcw size={13} aria-hidden="true" />
              {i18n.t.common.retry}
            </button>
          )}
          {tools !== null && (
            <AnswerTools
              {...tools}
              ready={ready}
              retryable={onRetry !== undefined}
              menu={modelMenu}
            />
          )}
          <time className="law-workspace__message-time">
            {formatTime(assistant.createdAtMs, language)}
          </time>
          {!technical && typeof assistant.meta?.model === "string" && (
            <span className="law-workspace__message-model" title={assistant.meta.model}>
              {assistant.meta.model}
            </span>
          )}
          {assistant.thinking != null && (
            <span className="law-workspace__message-thinking">
              {t.effort.wrote[assistant.thinking]}
            </span>
          )}
        </div>
      )}

      {technical && showFigures && (
        <footer className="law-workspace__message-footer">
          <details className="law-msg-metrics">
            <summary className="law-msg-metrics__line">
              {hasMetrics ? (
                <>
                  <span>{figures.speed ?? "— tok/s"}</span>
                  <span aria-hidden="true">·</span>
                  <span>{figures.tokens ?? "— tokens"}</span>
                  <span aria-hidden="true">·</span>
                  <span>{figures.duration ?? "— s"}</span>
                </>
              ) : (
                <span>{terminal ? t.noEngineFigures : t.figuresAtEnd}</span>
              )}
              <span aria-hidden="true">·</span>
              <span className="law-msg-metrics__more">{t.more}</span>
            </summary>
            <div className="law-msg-metrics__detail">
              <span>
                {t.speedLabel}:{" "}
                <strong>{figures.speed ?? noData}</strong>
              </span>
              <span>
                {t.outputTokensLabel}:{" "}
                <strong>
                  {usage?.completionTokens == null
                    ? noData
                    : numberFormat(language).format(usage.completionTokens)}
                </strong>
              </span>
              <span>
                {t.durationLabel}: <strong>{figures.duration ?? noData}</strong>
              </span>
              <span>
                {t.writingLabel}:{" "}
                <strong>
                  {timings?.predictedMs == null ? noData : `${Math.round(timings.predictedMs)} ms`}
                </strong>
              </span>
              {!hasMetrics && terminal && (
                <span className="law-workspace__footer-note">{t.noMetrics}</span>
              )}
              <span className="law-workspace__footer-tech">
                {assistant.requestId !== null ? t.techRequest(assistant.requestId) : ""}
                {t.techLine(
                  assistant.profileId ?? t.notReported,
                  assistant.finishReason ?? t.notReported,
                  assistant.deltaCount == null ? t.notObserved : String(assistant.deltaCount),
                )}
              </span>
            </div>
          </details>
        </footer>
      )}
    </article>
  );
});
