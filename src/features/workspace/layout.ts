/**
 * Lógica pura del diseño del chat (T3, fase 2): agrupación de la barra de
 * conversaciones por fecha y criterio de «el usuario está abajo».
 */

/* ─────────────── Agrupación por fecha de actividad ─────────────── */

import { ES, type I18n } from "../../i18n";
import { dateFormat } from "../../i18n/format";

export type ConversationGroupId = "today" | "yesterday" | "week" | "older";

/** Nombres de los grupos en español (T3b · fase 4a: salen del diccionario). */
export const CONVERSATION_GROUP_LABEL: Record<ConversationGroupId, string> = ES.t.chat.groups;

export interface ConversationGroup<T> {
  id: ConversationGroupId;
  label: string;
  items: T[];
}

function startOfLocalDay(ms: number, daysBack: number): number {
  const date = new Date(ms);
  date.setHours(0, 0, 0, 0);
  // `setDate` respeta los cambios de hora (un día no siempre son 24 h).
  date.setDate(date.getDate() - daysBack);
  return date.getTime();
}

/**
 * Conversaciones ordenadas de la más reciente a la más antigua (por
 * `updatedAtMs`; a igualdad, la que va después en la lista original es la
 * más nueva) y agrupadas por día local. Solo devuelve grupos con elementos.
 * Una fecha futura (reloj desajustado) cuenta como «Hoy».
 */
export function groupConversations<T extends { updatedAtMs: number }>(
  items: readonly T[],
  nowMs: number,
  i18n: I18n = ES,
): ConversationGroup<T>[] {
  const today = startOfLocalDay(nowMs, 0);
  const yesterday = startOfLocalDay(nowMs, 1);
  const week = startOfLocalDay(nowMs, 6);
  const sorted = items
    .map((item, index) => ({ item, index }))
    .sort((a, b) => b.item.updatedAtMs - a.item.updatedAtMs || b.index - a.index)
    .map(({ item }) => item);
  const groups = new Map<ConversationGroupId, T[]>();
  for (const item of sorted) {
    const at = item.updatedAtMs;
    const id: ConversationGroupId =
      at >= today ? "today" : at >= yesterday ? "yesterday" : at >= week ? "week" : "older";
    const list = groups.get(id) ?? [];
    list.push(item);
    groups.set(id, list);
  }
  const order: ConversationGroupId[] = ["today", "yesterday", "week", "older"];
  return order
    .filter((id) => groups.has(id))
    .map((id) => ({ id, label: i18n.t.chat.groups[id], items: groups.get(id)! }));
}

/* ─────────────── Búsqueda (T3b) ─────────────── */

/** Minúsculas y sin tildes: «Camión» se encuentra escribiendo «camion». */
function searchKey(text: string): string {
  return text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLocaleLowerCase();
}

/**
 * Filtra por título, en memoria (sin consultas nuevas). Una búsqueda vacía o
 * de solo espacios devuelve la lista tal cual.
 */
export function filterConversations<T extends { title: string }>(
  items: readonly T[],
  query: string,
): T[] {
  const needle = searchKey(query.trim());
  if (needle === "") return [...items];
  return items.filter((item) => searchKey(item.title).includes(needle));
}

/* ─────────────── Línea secundaria de cada fila (T3b) ─────────────── */

interface MetaMessage {
  role: string;
  meta?: { model: string | null } | null;
}

/** Modelo de la última respuesta que lo declaró (`null` si ninguna). */
export function lastModelOf(messages: readonly MetaMessage[]): string | null {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const model = messages[i]?.meta?.model ?? null;
    if (messages[i]?.role === "assistant" && model !== null && model !== "") return model;
  }
  return null;
}

/** Cuándo, según el mismo corte que los grupos: hora hoy, «ayer», día de la
 *  semana esta semana y fecha antes (con año si no es el actual). Con el
 *  formato del idioma (T3b · fase 4a): «14:05» / «02:05 PM», «2 nov» /
 *  «Nov 2». */
export function whenLabel(atMs: number, nowMs: number, i18n: I18n = ES): string {
  const lang = i18n.language;
  if (atMs >= startOfLocalDay(nowMs, 0)) {
    return dateFormat(lang, { hour: "2-digit", minute: "2-digit" }).format(atMs);
  }
  if (atMs >= startOfLocalDay(nowMs, 1)) return i18n.t.chat.yesterdayShort;
  if (atMs >= startOfLocalDay(nowMs, 6)) {
    return dateFormat(lang, { weekday: "short" }).format(atMs).replace(/\.$/, "");
  }
  const sameYear = new Date(atMs).getFullYear() === new Date(nowMs).getFullYear();
  const options: Intl.DateTimeFormatOptions = sameYear
    ? { day: "numeric", month: "short" }
    : { day: "numeric", month: "short", year: "numeric" };
  return dateFormat(lang, options).format(atMs).replace(/\./g, "");
}

/** «modelo · hora/día»; sin modelo declarado, solo el cuándo. */
export function conversationMeta(
  conversation: { messages: readonly MetaMessage[]; updatedAtMs: number },
  nowMs: number,
  i18n: I18n = ES,
): string {
  const when = whenLabel(conversation.updatedAtMs, nowMs, i18n);
  const model = lastModelOf(conversation.messages);
  return model === null ? when : `${model} · ${when}`;
}

/* ─────────────── Desplazamiento ─────────────── */

/** Distancia al final (px) por debajo de la cual el usuario «está abajo». */
export const NEAR_BOTTOM_PX = 80;

export interface ScrollMetrics {
  scrollTop: number;
  clientHeight: number;
  scrollHeight: number;
}

/** ¿La vista está (casi) al final? Solo entonces se sigue el texto nuevo. */
export function isNearBottom(metrics: ScrollMetrics, threshold = NEAR_BOTTOM_PX): boolean {
  return metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight <= threshold;
}
