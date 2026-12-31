/**
 * Lógica pura de las cifras del chat (T3b, fase 3): las de cada respuesta
 * («N tok/s · N tokens · N s»), que desde T6 (fase 5) están en el panel
 * «Detalles» —la última arriba y las anteriores en su lista—, el contexto
 * usado y cuándo se ofrece «Reiniciar».
 *
 * Solo cifras que el motor informó: ninguna se estima. Sin cifra, `null`
 * (la vista dice «sin dato»).
 */

import type { ChatMessageDto, AssistantMessageDto } from "../../lib/inferenceController";
import { titleFromQuestion } from "../../lib/conversationTitle";
import type { SummaryDto } from "../../lib/inference";
import { splitMessage } from "./attachments";
import { numberFormat } from "../../i18n/format";
import type { Language } from "../../i18n";
import {
  isTransitionState,
  type ManagedEngineKindDto,
  type SupervisorStateDto,
} from "../../lib/supervisor";

/* ─────────────── Cifras de una respuesta ─────────────── */

/**
 * Duración de la respuesta según el motor: lectura de la pregunta + escritura
 * (`promptMs + predictedMs`). Si falta cualquiera de las dos partes no se
 * suma a medias: `null` («no disponible»).
 */
export function responseDurationMs(timings: AssistantMessageDto["timings"]): number | null {
  if (timings === null || timings.promptMs == null || timings.predictedMs == null) return null;
  return timings.promptMs + timings.predictedMs;
}

// T3b · fase 4a: cifras con el formato del idioma (español por defecto):
// «1,3 s» y «52,5 tok/s» en español; «1.3 s» y «52.5 tok/s» en inglés.
export function formatDuration(ms: number, language: Language = "es"): string {
  return ms < 1000
    ? `${Math.round(ms)} ms`
    : `${numberFormat(language, { maximumFractionDigits: 1 }).format(ms / 1000)} s`;
}

export function formatSpeed(perSecond: number, language: Language = "es"): string {
  const format = numberFormat(language, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  return `${format.format(perSecond)} tok/s`;
}

export function formatTokenCount(tokens: number, language: Language = "es"): string {
  return `${numberFormat(language).format(tokens)} tokens`;
}

/** Las tres cifras de una respuesta, ya escritas; `null` = el motor no la dio. */
export interface ResponseFigures {
  readonly speed: string | null;
  readonly tokens: string | null;
  readonly duration: string | null;
}

export function responseFigures(
  assistant: AssistantMessageDto,
  language: Language = "es",
): ResponseFigures {
  const perSecond = assistant.timings?.predictedPerSecond ?? null;
  const completion = assistant.usage?.completionTokens ?? null;
  const duration = responseDurationMs(assistant.timings);
  return {
    speed: perSecond === null ? null : formatSpeed(perSecond, language),
    tokens: completion === null ? null : formatTokenCount(completion, language),
    duration: duration === null ? null : formatDuration(duration, language),
  };
}

/** Una respuesta que ya no es la última, con el comienzo de su pregunta. */
export interface PastResponse {
  readonly response: AssistantMessageDto;
  readonly question: string;
}

/** Respuestas anteriores a la última, de la más reciente a la más antigua. */
export function pastResponses(messages: readonly ChatMessageDto[]): PastResponse[] {
  const found: PastResponse[] = [];
  let question = "";
  for (const message of messages) {
    if (message.role === "user") {
      const { text, attachments } = splitMessage(message.content);
      question = titleFromQuestion(text, [...(message.files ?? []), ...attachments]);
    } else {
      found.push({ response: message, question });
    }
  }
  return found.slice(0, -1).reverse();
}

/* ─────────────── Contexto usado ─────────────── */

export interface ContextUsage {
  /** Tokens de la última petición con cifras del motor (pregunta + respuesta). */
  readonly used: number;
  readonly max: number;
  /** Entre 0 y 1 (una cifra mayor que el máximo se queda en 1). */
  readonly fraction: number;
}

/**
 * Contexto que ocupa la conversación: los tokens de la última respuesta que
 * trae cifras del motor (`promptTokens + completionTokens`: la pregunta ya
 * incluye todo el historial que se envió) sobre el contexto máximo del
 * modelo. Sin cifras o sin máximo, `null`: no se estima.
 */
export function contextUsage(
  messages: readonly ChatMessageDto[],
  maxTokens: number | null,
): ContextUsage | null {
  if (maxTokens === null || !(maxTokens > 0)) return null;
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const message = messages[i]!;
    if (message.role !== "assistant" || message.usage === null) continue;
    // En una respuesta con pasos, lo escrito es la suma de varias peticiones: lo
    // que ocupa la última lo dice el total.
    const used = message.usage.totalTokens;
    return { used, max: maxTokens, fraction: Math.min(1, Math.max(0, used / maxTokens)) };
  }
  return null;
}

/** El motor ha rechazado la última pregunta porque la conversación no le cabe.
 *  Lo normal es que siga: Rust deja de enviar lo más antiguo. Solo pasa con un
 *  motor que no dice cuánto cabe, o si la estimación se queda corta. */
export function contextIsFull(messages: readonly ChatMessageDto[]): boolean {
  const last = messages[messages.length - 1];
  return last?.role === "assistant" && last.error?.code === "contextFull";
}

/* ─────────────── Lo que el modelo ya no lee (T8, fase 1a) ─────────────── */

export interface ContextCut {
  /** Mensajes que quedan encima: el modelo lee desde el siguiente. */
  readonly hidden: number;
  readonly exact: boolean;
  /** Lo que lee en su lugar (T10, fase 2); `null` = nada. */
  readonly summary: SummaryDto | null;
}

/** Desde dónde lee el modelo. `null` = la lee entera, o no se sabe. Es lo que dijo Rust de la
 *  última pregunta, y lo que hay resumido desde entonces: no un cálculo de aquí. */
export function contextCut(
  messages: readonly ChatMessageDto[],
  summaries: readonly SummaryDto[] = [],
): ContextCut | null {
  let hidden = 0;
  let exact = true;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index]!;
    if (message.role !== "assistant" || message.context == null) continue;
    const { firstReadId } = message.context;
    hidden = Math.max(0, messages.findIndex((item) => item.id === firstReadId));
    exact = message.context.exact;
    break;
  }
  const summary = summaries[summaries.length - 1] ?? null;
  const covered =
    summary === null ? 0 : messages.findIndex(({ id }) => id === summary.messageId) + 1;
  if (covered > 0 && covered >= hidden) return { hidden: covered, exact: true, summary };
  return hidden === 0 ? null : { hidden, exact, summary: null };
}

/** Los mensajes que quedarían por resumir: con menos de dos no hay nada que ganar. */
export const canCompact = (messages: number, cut: ContextCut | null): boolean =>
  messages - (cut?.summary == null ? 0 : cut.hidden) >= 2;

/* ─────────────── Conversación llena ─────────────── */

/** Mensajes que admite una conversación (`MAX_MESSAGES_PER_CONVERSATION`,
 *  `storage/types.rs`). */
export const MAX_CONVERSATION_MESSAGES = 1_000;

/** Ya no caben otra pregunta y su respuesta. */
export const conversationIsFull = (messages: number): boolean =>
  messages + 2 > MAX_CONVERSATION_MESSAGES;

/* ─────────────── «Reiniciar» desde el chat (D3) ─────────────── */

export interface RestartInput {
  readonly supervisorState: SupervisorStateDto | null;
  readonly supervisorActive: boolean;
  readonly engineKind: ManagedEngineKindDto | null;
  readonly profileId: string | null;
  readonly turnActive: boolean;
  /** Ventana experimental: su motor no lo gobierna el supervisor. */
  readonly experimental: boolean;
}

/**
 * Las mismas condiciones que «Reiniciar» en Engine Studio (solo una
 * ejecución de Basalt en marcha, con perfil, fuera de una transición) y,
 * además, nunca con una respuesta en curso (D3).
 */
export function canRestartFromChat(input: RestartInput): boolean {
  if (input.experimental || input.turnActive) return false;
  if (!input.supervisorActive || input.profileId === null) return false;
  if (input.engineKind !== "basalt") return false;
  return input.supervisorState !== null && !isTransitionState(input.supervisorState);
}
