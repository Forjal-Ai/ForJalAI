/**
 * Cifras, horas y fechas de Engine Studio (T1.8): coma decimal («31,3»),
 * separador de miles y reloj de 24 h. Desde T3b (fase 4a-2) reciben el idioma
 * (por defecto, español); los `Intl` viven en `i18n/format`. Los
 * identificadores (PID, generación, puerto) NO pasan por aquí: se muestran tal
 * cual, sin agrupar.
 */
import type { Language } from "../i18n";
import { dateFormat, numberFormat } from "../i18n/format";

/** Número con exactamente `fractionDigits` decimales («21,7»; «1.234,5»). */
export function formatDecimal(value: number, fractionDigits = 1, language: Language = "es"): string {
  return numberFormat(language, {
    minimumFractionDigits: fractionDigits,
    maximumFractionDigits: fractionDigits,
  }).format(value);
}

/** Hora del día («14:05:09») de un instante en ms del epoch. */
export function formatClockTime(epochMs: number, language: Language = "es"): string {
  return dateFormat(language, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  }).format(new Date(epochMs));
}

/** Fecha y hora («13/12/2026, 14:05:09») de un instante en ms del epoch. */
export function formatDateTime(epochMs: number, language: Language = "es"): string {
  return dateFormat(language, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  }).format(new Date(epochMs));
}
