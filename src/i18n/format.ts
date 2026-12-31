/**
 * Formatos de cifras y fechas por idioma (T3b, fase 4a): un solo sitio para
 * crear los `Intl` (con caché), en lugar de «es-ES» fijo en cada archivo.
 * Las funciones reciben el idioma; por defecto, español (el de siempre).
 */
import { localeOf, type Language } from "./language";

const numberCache = new Map<string, Intl.NumberFormat>();
const dateCache = new Map<string, Intl.DateTimeFormat>();

export function numberFormat(
  language: Language = "es",
  options: Intl.NumberFormatOptions = {},
): Intl.NumberFormat {
  const key = `${language}|${JSON.stringify(options)}`;
  let format = numberCache.get(key);
  if (format === undefined) {
    format = new Intl.NumberFormat(localeOf(language), options);
    numberCache.set(key, format);
  }
  return format;
}

export function dateFormat(
  language: Language = "es",
  options: Intl.DateTimeFormatOptions = {},
): Intl.DateTimeFormat {
  const key = `${language}|${JSON.stringify(options)}`;
  let format = dateCache.get(key);
  if (format === undefined) {
    format = new Intl.DateTimeFormat(localeOf(language), options);
    dateCache.set(key, format);
  }
  return format;
}

/** «motores, modelos y conversaciones». `and`: la «y» del idioma, con sus espacios. */
export function joinList(items: readonly string[], and: string): string {
  const last = items[items.length - 1] ?? "";
  return items.length < 2 ? last : `${items.slice(0, -1).join(", ")}${and}${last}`;
}

/** Entero con separador de miles del idioma. */
export function formatInteger(value: number, language: Language = "es"): string {
  return numberFormat(language).format(value);
}
