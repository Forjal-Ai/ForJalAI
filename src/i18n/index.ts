/**
 * Punto de entrada sin React (T3b, fase 4a): las funciones puras reciben un
 * `I18n` (idioma + diccionario) como último parámetro, con el español por
 * defecto. Sin estado global escondido: quien llama decide el idioma.
 */
import { en } from "./en";
import { es, type Messages } from "./es";
import type { Language } from "./language";

export type { Messages } from "./es";
export type { Language, LanguagePreference } from "./language";

export interface I18n {
  readonly language: Language;
  readonly t: Messages;
}

export const MESSAGES: Record<Language, Messages> = { es, en };

/** Español: el idioma por defecto de las funciones puras. */
export const ES: I18n = { language: "es", t: es };
export const EN: I18n = { language: "en", t: en };

export function i18nFor(language: Language): I18n {
  return language === "es" ? ES : EN;
}
