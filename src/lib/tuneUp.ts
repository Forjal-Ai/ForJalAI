/**
 * «Afinar para este equipo» (T12; espejo de `engines/speed_test/tune_up.rs`). Rust prueba, mide y
 * decide; aquí se comprueba la forma. Se sigue y se cancela con las órdenes de la prueba de
 * velocidad (`speedTest.ts`): es el mismo motor, y solo puede haber una cosa a la vez.
 */
import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";
import {
  isAmount,
  isCount,
  isFigures,
  isList,
  isMeasure,
  isOneOf,
  isShape,
  isText,
  orNull,
  type FiguresDto,
  type SpeedMeasure,
} from "./speedFigures";
import type { Tuning, TuningValue } from "./tuning";

/** Cómo fue un intento. */
export type AttemptOutcome = "better" | "same" | "worse" | "slow" | "failed";

export interface AttemptDto {
  /** El ajuste que se cambió, y con qué valor. */
  knob: string;
  value: TuningValue;
  outcome: AttemptOutcome;
  /** Lo que cambia, en tanto por ciento, frente a lo mejor hasta ese momento y con las mismas
   *  vueltas. `null` = no se pudo medir: no arrancó así, o tardaba demasiado. */
  changes: { read: number | null; write: number | null; rewrite: number | null } | null;
}

export interface TuneUpDto {
  id: string;
  finishedAtMs: number;
  profile: { id: string; name: string };
  engine: { id: string; version: string | null; build: string | null };
  machine: { cpu: string; cards: string[] } | null;
  model: { file: string; name: string | null };
  before: Tuning;
  /** `null` = no se ha encontrado nada mejor. */
  after: Tuning | null;
  figuresBefore: FiguresDto;
  figuresAfter: FiguresDto | null;
  /** En qué va más rápido lo propuesto, y cuánto. */
  gains: { measure: SpeedMeasure; gainPercent: number }[];
  attempts: AttemptDto[];
  /** Ajustes que no dio tiempo a probar. */
  skipped: string[];
  decision: "pending" | "kept" | "undone";
  /** ¿Se hizo en el equipo de ahora? `null` = no se sabe. */
  here: boolean | null;
}

export interface RunningTuneDto {
  stage: "before" | "trying" | "final";
  knob: string | null;
  value: TuningValue | null;
  /** Qué intento es (0 = ninguno todavía) y cuántos puede llegar a haber. */
  attempt: number;
  attempts: number;
  limitMs: number;
}

const isChanges = (value: unknown): boolean =>
  isShape(value) && [value.read, value.write, value.rewrite].every(orNull(Number.isFinite));

const isAttempt = (value: unknown): boolean =>
  isShape(value) &&
  isText(value.knob) &&
  value.value !== undefined &&
  isOneOf(["better", "same", "worse", "slow", "failed"])(value.outcome) &&
  orNull(isChanges)(value.changes);

export function isTuneUp(value: unknown): value is TuneUpDto {
  if (!isShape(value)) return false;
  const { profile, engine, machine, model } = value;
  return (
    isText(value.id) &&
    isCount(value.finishedAtMs) &&
    isShape(profile) &&
    isText(profile.id) &&
    typeof profile.name === "string" &&
    isShape(engine) &&
    isText(engine.id) &&
    [engine.version, engine.build].every(orNull(isText)) &&
    orNull((it) => isShape(it) && typeof it.cpu === "string" && isList(it.cards, isText))(machine) &&
    isShape(model) &&
    typeof model.file === "string" &&
    isShape(value.before) &&
    orNull(isShape)(value.after) &&
    isFigures(value.figuresBefore) &&
    orNull(isFigures)(value.figuresAfter) &&
    // Lo propuesto siempre viene medido.
    (value.after === null) === (value.figuresAfter === null) &&
    isList(value.gains, (it) => isShape(it) && isMeasure(it.measure) && isAmount(it.gainPercent)) &&
    isList(value.attempts, isAttempt) &&
    isList(value.skipped, isText) &&
    isOneOf(["pending", "kept", "undone"])(value.decision) &&
    isOneOf([true, false, null])(value.here)
  );
}

export const isRunningTune = (value: unknown): value is RunningTuneDto =>
  isShape(value) &&
  isOneOf(["before", "trying", "final"])(value.stage) &&
  orNull(isText)(value.knob) &&
  (value.stage === "trying") === (value.knob !== null) &&
  [value.attempt, value.attempts, value.limitMs].every(isCount);

/** Lo afinado, del más nuevo al más antiguo. */
export async function tuneUps(): Promise<TuneUpDto[]> {
  const response: unknown = await invoke("tune_ups");
  if (!Array.isArray(response) || !response.every(isTuneUp)) throw new ContractShapeError("speedTest");
  return response;
}

/** Pone en su configuración lo que se propuso. */
export async function tuneUpKeep(id: string): Promise<void> {
  await invoke("tune_up_keep", { id });
}

/** Deja la configuración como estaba antes de guardarlo. */
export async function tuneUpUndo(id: string): Promise<void> {
  await invoke("tune_up_undo", { id });
}
