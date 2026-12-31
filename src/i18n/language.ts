/**
 * Idiomas de la interfaz (T3b, fase 4a): español e inglés.
 *
 * La preferencia es «system» (por defecto), «es» o «en». «system» sigue el
 * idioma del equipo: cualquier variante del español (`es`, `es-ES`, `es-MX`…)
 * da español; todo lo demás, inglés.
 */

export type Language = "es" | "en";
export type LanguagePreference = "system" | Language;

export const LANGUAGES: readonly Language[] = ["es", "en"];

export function isLanguagePreference(value: unknown): value is LanguagePreference {
  return value === "system" || value === "es" || value === "en";
}

/** Idioma del sistema a partir de la lista del navegador (la primera manda). */
export function detectLanguage(preferred: readonly string[]): Language {
  const first = preferred.find((tag) => tag.trim() !== "");
  if (first === undefined) return "en";
  return /^es(?:-|_|$)/i.test(first.trim()) ? "es" : "en";
}

/** Idiomas que declara el equipo (vacío si no hay `navigator`). */
export function systemLanguages(): readonly string[] {
  if (typeof navigator === "undefined") return [];
  if (Array.isArray(navigator.languages) && navigator.languages.length > 0) {
    return navigator.languages;
  }
  return typeof navigator.language === "string" ? [navigator.language] : [];
}

export function resolveLanguage(preference: LanguagePreference): Language {
  return preference === "system" ? detectLanguage(systemLanguages()) : preference;
}

/** Etiqueta BCP 47 para `Intl` y para `<html lang>`. */
export function localeOf(language: Language): string {
  return language === "es" ? "es-ES" : "en-US";
}
