/**
 * Textos del backend como códigos estables (T3b, fase 4b; D6 A).
 *
 * Rust devuelve `{ code, params }` en lugar de frases y aquí se redactan en
 * el idioma de la interfaz con el diccionario (zona `backend`). Las cifras
 * llegan como números y se formatean según el idioma.
 *
 * Un código que el diccionario no conoce (solo posible con un backend más
 * nuevo que la interfaz: las pruebas exigen que cada código publicado por
 * Rust tenga texto en los dos idiomas) se muestra tal cual, nunca vacío.
 */
import { ES, type I18n } from "../i18n";
import { dateFormat, numberFormat } from "../i18n/format";
import { formatDateTime } from "./format";
import type { BackendFormat } from "../i18n/zones/backend.es";

/** Dato de un texto: los números viajan como números. Un dato también
 *  puede ser otro texto con código (p. ej. la prueba y el equipo de una
 *  velocidad publicada), o una lista de ellos (4b-2: p. ej. las partes de
 *  una estimación): se redacta en el mismo idioma antes de componer. */
export type UiParamDto = number | string | UiTextDto | readonly UiTextDto[];

/** Texto del backend: código estable + datos. */
export interface UiTextDto {
  code: string;
  params: Readonly<Record<string, UiParamDto>>;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function isUiText(value: unknown): value is UiTextDto {
  return (
    isRecord(value) &&
    typeof value.code === "string" &&
    value.code !== "" &&
    isRecord(value.params) &&
    Object.values(value.params).every(
      (param) =>
        typeof param === "string" ||
        (typeof param === "number" && Number.isFinite(param)) ||
        isUiText(param) ||
        isUiTextArray(param),
    )
  );
}

export function isNullableUiText(value: unknown): value is UiTextDto | null {
  return value === null || isUiText(value);
}

export function isUiTextArray(value: unknown): value is UiTextDto[] {
  return Array.isArray(value) && value.every(isUiText);
}

/** Opciones de `Intl` que los tipos de ES2020 aún no conocen: agrupar
 *  siempre y redondear los empates a par (como hace Rust con `{:.1}`). */
type NumberOptions = Intl.NumberFormatOptions;
const GROUP_ALWAYS = { useGrouping: "always" } as unknown as NumberOptions;
const HALF_EVEN = { roundingMode: "halfEven", useGrouping: false } as unknown as NumberOptions;

const GIB = 1024 ** 3;

/** Formatos de cifras del idioma (los usan las entradas del diccionario). */
export function backendFormat(i18n: I18n): BackendFormat {
  const language = i18n.language;
  const fixed = (value: number, digits: number, options: NumberOptions) =>
    numberFormat(language, {
      ...options,
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(value);
  return {
    int: (value) => numberFormat(language, { maximumFractionDigits: 0 }).format(value),
    dec1: (value) =>
      numberFormat(language, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format(value),
    num: (value) => numberFormat(language, { maximumFractionDigits: 2 }).format(value),
    count: (value) => fixed(value, 0, GROUP_ALWAYS),
    raw: (value) => String(value),
    gib: (bytes) => {
      const gib = bytes / GIB;
      return fixed(gib, gib >= 10 ? 0 : 1, HALF_EVEN);
    },
    gib1: (bytes) => fixed(bytes / GIB, 1, HALF_EVEN),
    bytes: (value) => {
      const rounded = Math.round(value * 100) / 100;
      return fixed(rounded, Number.isInteger(rounded) ? 0 : 2, GROUP_ALWAYS);
    },
    gb: (value) => {
      const rounded = Math.round(value * 10) / 10;
      return fixed(rounded, Number.isInteger(rounded) ? 0 : 1, { useGrouping: false });
    },
    fixed1: (value) => fixed(value, 1, HALF_EVEN),
    fixed0: (value) => fixed(value, 0, HALF_EVEN),
    time: (epochMs) =>
      dateFormat(language, { hour: "2-digit", minute: "2-digit" }).format(new Date(epochMs)),
    dateTime: (epochMs) => formatDateTime(epochMs, language),
  };
}

type EntryParam = number | string | readonly string[];
type Entry =
  | string
  | ((params: Readonly<Record<string, EntryParam>>, format: BackendFormat) => string);

/** Redacta un texto del backend en el idioma dado. Los datos que son textos
 *  con código se redactan antes, en el mismo idioma: las entradas del
 *  diccionario siempre reciben números, cadenas o listas de cadenas. */
export function uiText(text: UiTextDto, i18n: I18n = ES): string {
  const dictionary = i18n.t.backend as unknown as Readonly<Record<string, Entry>>;
  if (!Object.prototype.hasOwnProperty.call(dictionary, text.code)) return text.code;
  const entry = dictionary[text.code];
  if (typeof entry === "string") return entry;
  const params: Record<string, EntryParam> = {};
  for (const [name, param] of Object.entries(text.params)) {
    if (typeof param !== "object") params[name] = param;
    else if (isUiText(param)) params[name] = uiText(param, i18n);
    else params[name] = (param as readonly UiTextDto[]).map((item) => uiText(item, i18n));
  }
  return entry(params, backendFormat(i18n));
}
