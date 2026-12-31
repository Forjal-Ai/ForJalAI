/**
 * Título de una conversación (T6, fase 5): el comienzo de su primera
 * pregunta. Lógica pura, compartida por el controlador (título en pantalla) y
 * por el chat (título con el que nace la fila en la base).
 */

import { MESSAGES } from "../i18n";

/** Lo que cabe de la pregunta en un título, antes de «…». */
export const TITLE_MAX_CHARS = 48;

/** El texto en una sola línea, cortado a lo que cabe en la lista. */
export function titleFromText(text: string): string {
  const single = text.replace(/\s+/g, " ").trim();
  return single.length > TITLE_MAX_CHARS ? `${single.slice(0, TITLE_MAX_CHARS)}…` : single;
}

/** Título de una primera pregunta: lo escrito o, si solo lleva archivos, el
 *  nombre del primero (nunca el texto del adjunto). */
export function titleFromQuestion(text: string, files: readonly { name: string }[]): string {
  return titleFromText(text.trim() !== "" ? text : (files[0]?.name ?? ""));
}

/** ¿Es el nombre que pone la app a una conversación sin preguntas? En
 *  cualquiera de los idiomas: pudo crearse antes de cambiarlo. */
export function isUntitled(title: string): boolean {
  return Object.values(MESSAGES).some((messages) => messages.chat.newConversation === title);
}
