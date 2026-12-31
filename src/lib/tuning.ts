/**
 * Ajustes finos de un perfil (espejo de `engines/tuning.rs`).
 *
 * Rust dice qué se puede tocar en cada modelo, con qué límites y cómo se
 * elige; aquí solo se guarda lo elegido. Un ajuste ausente es «automático».
 * Los textos salen del diccionario (`t.tuning`), por identificador.
 */
import { invoke } from "@tauri-apps/api/core";
import type { KvCacheDto } from "./profiles";

export type TuningValue = string | number | boolean | number[];
/** Identificador del ajuste → valor elegido. */
export type Tuning = Readonly<Record<string, TuningValue>>;

export type KnobGroup = "context" | "experts" | "hardware" | "speed" | "service";
export const KNOB_GROUPS: readonly KnobGroup[] = ["context", "experts", "hardware", "speed", "service"];

export type KnobControl =
  | { kind: "choice"; options: string[] }
  | { kind: "number"; min: number; max: number; decimals: boolean; unit: string }
  | { kind: "switch" }
  | { kind: "cards"; max: number };

export interface KnobDto {
  id: string;
  group: KnobGroup;
  control: KnobControl;
  /** Cambia las respuestas (precisión), no solo velocidad o memoria. */
  changesAnswers: boolean;
  /** Solo vale con estas opciones de otro ajuste (`""` = sin elegir). */
  onlyWith: { id: string; options: string[] } | null;
  required: boolean;
  /** Lo que usa hoy la configuración de partida, si lo dice. */
  current: unknown;
}

/** Lo que se puede ajustar en un modelo de Basalt. */
export interface BasaltTuningDto {
  /** Modelo reconocido por el nombre del archivo; `null` = ninguno. */
  model: string | null;
  knobs: KnobDto[];
  /** Formatos de caché que admite; `null` = no se sabe. */
  kv: KvCacheDto[] | null;
  pleIo: boolean;
  maxContext: number | null;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isStrings = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

function isControl(value: unknown): value is KnobControl {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "choice":
      return isStrings(value.options);
    case "number":
      return (
        typeof value.min === "number" &&
        typeof value.max === "number" &&
        typeof value.decimals === "boolean" &&
        typeof value.unit === "string"
      );
    case "switch":
      return true;
    case "cards":
      return typeof value.max === "number";
    default:
      return false;
  }
}

export function isKnob(value: unknown): value is KnobDto {
  return (
    isRecord(value) &&
    typeof value.id === "string" &&
    KNOB_GROUPS.includes(value.group as KnobGroup) &&
    isControl(value.control) &&
    typeof value.changesAnswers === "boolean" &&
    typeof value.required === "boolean" &&
    (value.onlyWith === null ||
      (isRecord(value.onlyWith) && typeof value.onlyWith.id === "string" && isStrings(value.onlyWith.options)))
  );
}

export function isBasaltTuning(value: unknown): value is BasaltTuningDto {
  return (
    isRecord(value) &&
    (value.model === null || typeof value.model === "string") &&
    Array.isArray(value.knobs) &&
    value.knobs.every(isKnob) &&
    (value.kv === null || isStrings(value.kv)) &&
    typeof value.pleIo === "boolean" &&
    (value.maxContext === null || typeof value.maxContext === "number")
  );
}

/** Ajustes que admite un modelo de Basalt (solo mira el nombre del archivo).
 *  `null` = no se han podido consultar: el formulario sigue sin ellos. */
export async function basaltTuningOptions(modelPath: string): Promise<BasaltTuningDto | null> {
  try {
    const response: unknown = await invoke("basalt_tuning_options", { modelPath });
    return isBasaltTuning(response) ? response : null;
  } catch {
    return null;
  }
}

/** ¿Vale con el resto de lo elegido? */
export function knobApplies(knob: KnobDto, tuning: Tuning): boolean {
  if (knob.onlyWith === null) return true;
  const chosen = tuning[knob.onlyWith.id];
  return knob.onlyWith.options.includes(typeof chosen === "string" ? chosen : "");
}

/** Quita lo que ese modelo no ofrece. Si no sobra nada, devuelve el mismo
 *  objeto. */
export function keepOffered(tuning: Tuning, knobs: readonly KnobDto[]): Tuning {
  const entries = Object.entries(tuning);
  const kept = entries.filter(([id]) => knobs.some((knob) => knob.id === id && knobApplies(knob, tuning)));
  return kept.length === entries.length ? tuning : Object.fromEntries(kept);
}

/** Cambia un ajuste (`undefined` = automático) y quita los que con eso dejan
 *  de valer. Claves en orden, como las guarda Rust. */
export function setTuning(
  tuning: Tuning,
  knobs: readonly KnobDto[],
  id: string,
  value: TuningValue | undefined,
): Tuning {
  const entries = Object.entries(tuning).filter(([key]) => key !== id);
  if (value !== undefined) entries.push([id, value]);
  entries.sort(([a], [b]) => (a < b ? -1 : 1));
  return keepOffered(Object.fromEntries(entries), knobs);
}

export const sameTuning = (a: Tuning, b: Tuning): boolean =>
  JSON.stringify(Object.entries(a).sort()) === JSON.stringify(Object.entries(b).sort());

/** Para guardar: sin ajustes no se escribe la clave, como en Rust. */
export const storedTuning = (tuning: Tuning): Tuning | undefined =>
  Object.keys(tuning).length === 0 ? undefined : tuning;

/** Cifra escrita a mano: admite coma decimal y miles separados. Si no es una
 *  cifra devuelve el texto, y la validación de Rust lo rechaza. */
export function parseAmount(text: string, decimals: boolean): number | string | undefined {
  const trimmed = text.trim();
  if (trimmed === "") return undefined;
  if (decimals) {
    const plain = trimmed.replace(",", ".");
    return /^\d+(\.\d+)?$/.test(plain) ? Number(plain) : trimmed;
  }
  if (/^\d+$/.test(trimmed)) return Number(trimmed);
  return /^\d{1,3}([.,\s]\d{3})+$/.test(trimmed) ? Number(trimmed.replace(/\D/g, "")) : trimmed;
}
