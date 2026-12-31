/**
 * Prueba de velocidad (T7, fase 3; espejo de `engines/speed_test.rs`). Rust
 * arranca el motor, mide y hace las cuentas; aquí se comprueba la forma y se
 * decide qué comparar. Solo llama.cpp, por ahora.
 */
import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";
import type { LlamaProfileDto } from "./llamaService";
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
import type { SupervisorStatusDto } from "./supervisor";
import { isRunningTune, isTuneUp, type RunningTuneDto, type TuneUpDto } from "./tuneUp";
import { storedTuning, type Tuning } from "./tuning";
import { isNullableUiText, type UiTextDto } from "./uiText";

export type { FigureDto, FiguresDto, SpeedMeasure } from "./speedFigures";

/** Con qué identificador corre el motor de una prueba: no es un perfil. */
export const SPEED_TEST_RUN_ID = "speed-test:llama-cpp";

/** ¿Lo que está en marcha es una prueba, y no un motor con el que hablar? */
export const isSpeedTestRun = (status: Pick<SupervisorStatusDto, "active" | "profileId"> | null): boolean =>
  status !== null && status.active && status.profileId === SPEED_TEST_RUN_ID;

export type Side = "a" | "b";
export type SpeedTestStep = "starting" | "warmup" | "measuring" | "stopping";

export interface RoundDto {
  promptTokens: number;
  cachedTokens: number;
  promptMs: number;
  writtenTokens: number;
  writtenMs: number;
}

/** Un reparto medido. */
export interface MeasurementDto {
  tuning: Tuning;
  /** Con qué se arrancó, tal cual. */
  args: string[];
  contextTokens: number | null;
  /** Libre justo antes de arrancar. */
  freeRamBytes: number | null;
  freeVramBytes: number | null;
  /** ¿Tenía ya leído el texto? Lo dice el motor. */
  cache: "cold" | "warm" | "mixed";
  rounds: RoundDto[];
  /** Reescribir un archivo, una vez por vuelta. Falta en las pruebas de antes. */
  rewrites?: RoundDto[];
}

export interface VerdictDto {
  /** `null` = no hay diferencia clara. */
  winner: Side | null;
  by: SpeedMeasure | null;
  gainPercent: number | null;
  /** En qué es claramente más lento el que gana. */
  slower: SpeedMeasure[];
}

export interface SpeedTestDto {
  id: string;
  finishedAtMs: number;
  method: number;
  /** Se hizo como las de ahora: sus cifras se pueden comparar con ellas. */
  currentMethod: boolean;
  profile: { id: string; name: string };
  engine: { id: string; version: string | null; build: string | null };
  system: {
    cpu: string | null;
    ramTotalBytes: number | null;
    cards: { name: string | null; driver: string | null; memoryTotalBytes: number | null }[];
  };
  model: {
    file: string;
    name: string | null;
    architecture: string;
    quantization: string | null;
    sizeBytes: number;
  };
  a: MeasurementDto;
  b: MeasurementDto | null;
  figuresA: FiguresDto;
  figuresB: FiguresDto | null;
  verdict: VerdictDto | null;
}

export interface RunningTestDto {
  profileId: string;
  profileName: string;
  comparing: boolean;
  side: Side;
  step: SpeedTestStep;
  /** 0 = ninguna todavía. */
  round: number;
  rounds: number;
  startedAtMs: number;
  cancelling: boolean;
  /** Se está afinando: qué se prueba ahora. `null` = es una prueba de velocidad. */
  tune: RunningTuneDto | null;
}

export interface FinishedTestDto {
  outcome: "completed" | "cancelled" | "failed";
  profileName: string;
  /** Era una de afinar. */
  tuning: boolean;
  /** El resultado, también si no se pudo guardar. */
  result: SpeedTestDto | null;
  /** El de afinar. */
  tuneUp: TuneUpDto | null;
  saved: boolean;
  message: UiTextDto | null;
  finishedAtMs: number;
}

export interface SpeedTestStatusDto {
  running: RunningTestDto | null;
  /** Cómo acabó la última de esta sesión. */
  last: FinishedTestDto | null;
}

export interface SpeedTestRequestDto {
  profileId: string;
  /** El otro reparto; `null` = medir solo el perfil. */
  compareWith: Tuning | null;
  /** Medir con el texto ya leído (caché caliente). */
  reuse: boolean;
}

const isSide = isOneOf(["a", "b"]);

const isRound = (value: unknown): boolean =>
  isShape(value) &&
  [value.promptTokens, value.cachedTokens, value.writtenTokens].every(isCount) &&
  [value.promptMs, value.writtenMs].every(isAmount);

const isMeasurement = (value: unknown): boolean =>
  isShape(value) &&
  isShape(value.tuning) &&
  isList(value.args, (arg) => typeof arg === "string") &&
  [value.contextTokens, value.freeRamBytes, value.freeVramBytes].every(orNull(isCount)) &&
  isOneOf(["cold", "warm", "mixed"])(value.cache) &&
  isList(value.rounds, isRound) &&
  (value.rewrites === undefined || isList(value.rewrites, isRound));

const isVerdict = (value: unknown): boolean =>
  isShape(value) &&
  orNull(isSide)(value.winner) &&
  orNull(isMeasure)(value.by) &&
  orNull(isAmount)(value.gainPercent) &&
  // Si gana alguien, se sabe en qué y por cuánto; si no, nada de eso.
  (value.winner === null) === (value.by === null) &&
  (value.winner === null) === (value.gainPercent === null) &&
  isList(value.slower, isMeasure);

export function isSpeedTest(value: unknown): value is SpeedTestDto {
  if (!isShape(value)) return false;
  const { profile, engine, system, model } = value;
  return (
    isText(value.id) &&
    isCount(value.finishedAtMs) &&
    isCount(value.method) &&
    typeof value.currentMethod === "boolean" &&
    isShape(profile) &&
    isText(profile.id) &&
    typeof profile.name === "string" &&
    isShape(engine) &&
    isText(engine.id) &&
    [engine.version, engine.build].every(orNull(isText)) &&
    isShape(system) &&
    orNull(isText)(system.cpu) &&
    orNull(isCount)(system.ramTotalBytes) &&
    isList(
      system.cards,
      (card) =>
        isShape(card) &&
        [card.name, card.driver].every(orNull(isText)) &&
        orNull(isCount)(card.memoryTotalBytes),
    ) &&
    isShape(model) &&
    [model.file, model.architecture].every((text) => typeof text === "string") &&
    [model.name, model.quantization].every(orNull((text) => typeof text === "string")) &&
    isCount(model.sizeBytes) &&
    isMeasurement(value.a) &&
    isFigures(value.figuresA) &&
    orNull(isMeasurement)(value.b) &&
    orNull(isFigures)(value.figuresB) &&
    orNull(isVerdict)(value.verdict) &&
    (value.b === null) === (value.figuresB === null) &&
    (value.b === null) === (value.verdict === null)
  );
}

export function isSpeedTestStatus(value: unknown): value is SpeedTestStatusDto {
  if (!isShape(value)) return false;
  const { running, last } = value;
  return (
    (running === null ||
      (isShape(running) &&
        isText(running.profileId) &&
        typeof running.profileName === "string" &&
        typeof running.comparing === "boolean" &&
        isSide(running.side) &&
        isOneOf(["starting", "warmup", "measuring", "stopping"])(running.step) &&
        [running.round, running.rounds, running.startedAtMs].every(isCount) &&
        typeof running.cancelling === "boolean" &&
        orNull(isRunningTune)(running.tune))) &&
    (last === null ||
      (isShape(last) &&
        isOneOf(["completed", "cancelled", "failed"])(last.outcome) &&
        typeof last.profileName === "string" &&
        typeof last.tuning === "boolean" &&
        orNull(isSpeedTest)(last.result) &&
        orNull(isTuneUp)(last.tuneUp) &&
        typeof last.saved === "boolean" &&
        isNullableUiText(last.message) &&
        isCount(last.finishedAtMs)))
  );
}

async function status(command: string, args?: Record<string, unknown>): Promise<SpeedTestStatusDto> {
  const response: unknown = await invoke(command, args);
  if (!isSpeedTestStatus(response)) throw new ContractShapeError("speedTest");
  return response;
}

/** Empieza una prueba. La respuesta es la prueba aceptada, no el resultado. */
export const speedTestStart = (request: SpeedTestRequestDto) => status("speed_test_start", { request });
export const speedTestStatus = () => status("speed_test_status");
export const speedTestCancel = () => status("speed_test_cancel");
/** Empieza a afinar una configuración. Se sigue como una prueba. */
export const tuneUpStart = (profileId: string) => status("tune_up_start", { profileId });

/** Resultados guardados, del más nuevo al más antiguo. */
export async function speedTestResults(): Promise<SpeedTestDto[]> {
  const response: unknown = await invoke("speed_test_results");
  if (!Array.isArray(response) || !response.every(isSpeedTest)) throw new ContractShapeError("speedTest");
  return response;
}

export async function speedTestDelete(id: string): Promise<void> {
  await invoke("speed_test_delete", { id });
}

/* ─────────────── Qué se compara ─────────────── */

/** Ajustes que reparten el modelo entre la tarjeta y la RAM. */
const SPLIT = new Set([
  "gpuLayers",
  "moeStore",
  "moeLayers",
  "moeCacheMib",
  "moeCacheCpuShare",
  "kvOffload",
  "vramReserveMib",
]);

/** El mismo perfil con el reparto que elija el motor. `null` = ya es así. */
export function automaticSplit(tuning: Tuning): Tuning | null {
  const entries = Object.entries(tuning);
  const rest = entries.filter(([id]) => !SPLIT.has(id));
  return rest.length === entries.length ? null : Object.fromEntries(rest);
}

/** ¿Difieren en algo más que el reparto (formato o tamaño de la conversación,
 *  otros ajustes)? Entonces el más rápido no hace exactamente lo mismo. */
export function differsBeyondSplit(a: MeasurementDto, b: MeasurementDto): boolean {
  const other = (tuning: Tuning) =>
    JSON.stringify(Object.entries(tuning).filter(([id]) => !SPLIT.has(id)).sort());
  return a.contextTokens !== b.contextTokens || other(a.tuning) !== other(b.tuning);
}

/** El perfil con otros ajustes, listo para guardar. */
export function withTuning(profile: LlamaProfileDto, tuning: Tuning): LlamaProfileDto {
  const { tuning: _before, ...rest } = profile;
  const kept = storedTuning(tuning);
  return kept === undefined ? rest : { ...rest, tuning: kept };
}

/** A partir de aquí las repeticiones no se parecen (criterio propio). */
export const UNSTEADY_PERCENT = 10;
