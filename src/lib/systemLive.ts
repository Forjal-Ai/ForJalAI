/**
 * Datos en vivo del equipo (T6, contrato 4.2; espejo de `system/live.rs`).
 *
 * Cada cifra llega con su valor o con el motivo por el que falta: nunca se
 * enseña un cero por algo que no se pudo leer.
 */

import { LAUNCH_ENGINES, type LastLaunchEngine } from "./lastLaunch";
import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";
import { isNullableUiText, isUiText, type UiTextDto } from "./uiText";

/** Valor leído o motivo de su ausencia (uno de los dos, siempre). */
export interface ReadingDto {
  value: number | null;
  reason: UiTextDto | null;
}

export interface LiveGpuDto {
  index: number;
  name: string | null;
  loadPercent: ReadingDto;
  memoryUsedBytes: ReadingDto;
  memoryTotalBytes: ReadingDto;
  temperatureC: ReadingDto;
  powerW: ReadingDto;
}

export type DiskUseDto = "engines" | "models" | "conversations";

export interface LiveDiskDto {
  mount: string;
  freeBytes: ReadingDto;
  totalBytes: ReadingDto;
  /** Parte del tiempo ocupado desde la lectura anterior (0–100). */
  activePercent: ReadingDto;
  readBytesPerSecond: ReadingDto;
  writtenBytesPerSecond: ReadingDto;
  uses: DiskUseDto[];
}

export interface LiveEngineDto {
  engine: LastLaunchEngine | null;
  state: string;
  ramBytes: ReadingDto;
  vramBytes: ReadingDto;
}

export interface SystemLiveDto {
  takenAtMs: number;
  gpus: LiveGpuDto[];
  gpusReason: UiTextDto | null;
  cpu: { name: string | null; loadPercent: ReadingDto };
  ram: { usedBytes: ReadingDto; totalBytes: ReadingDto };
  disks: LiveDiskDto[];
  engine: LiveEngineDto | null;
}

const DISK_USES: readonly unknown[] = ["engines", "models", "conversations"];
const ENGINES: readonly unknown[] = [...LAUNCH_ENGINES, null];

type Shape = Record<string, unknown>;

function isShape(value: unknown): value is Shape {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Valor finito no negativo sin motivo, o motivo sin valor. */
export function isReading(value: unknown): value is ReadingDto {
  if (!isShape(value)) return false;
  return value.value === null
    ? isUiText(value.reason)
    : typeof value.value === "number" &&
        Number.isFinite(value.value) &&
        value.value >= 0 &&
        value.reason === null;
}

const isName = (value: unknown) => value === null || typeof value === "string";

function isGpu(value: unknown): boolean {
  return (
    isShape(value) &&
    Number.isInteger(value.index) &&
    isName(value.name) &&
    [
      value.loadPercent,
      value.memoryUsedBytes,
      value.memoryTotalBytes,
      value.temperatureC,
      value.powerW,
    ].every(isReading)
  );
}

function isDisk(value: unknown): boolean {
  return (
    isShape(value) &&
    typeof value.mount === "string" &&
    isReading(value.freeBytes) &&
    isReading(value.totalBytes) &&
    isReading(value.activePercent) &&
    isReading(value.readBytesPerSecond) &&
    isReading(value.writtenBytesPerSecond) &&
    Array.isArray(value.uses) &&
    value.uses.every((use) => DISK_USES.includes(use))
  );
}

function isEngine(value: unknown): boolean {
  return (
    isShape(value) &&
    ENGINES.includes(value.engine) &&
    typeof value.state === "string" &&
    isReading(value.ramBytes) &&
    isReading(value.vramBytes)
  );
}

export function isSystemLive(value: unknown): value is SystemLiveDto {
  return (
    isShape(value) &&
    typeof value.takenAtMs === "number" &&
    Array.isArray(value.gpus) &&
    value.gpus.every(isGpu) &&
    isNullableUiText(value.gpusReason) &&
    // Sin tarjetas hay que decir por qué.
    (value.gpus.length > 0 || value.gpusReason !== null) &&
    isShape(value.cpu) &&
    isName(value.cpu.name) &&
    isReading(value.cpu.loadPercent) &&
    isShape(value.ram) &&
    isReading(value.ram.usedBytes) &&
    isReading(value.ram.totalBytes) &&
    Array.isArray(value.disks) &&
    value.disks.every(isDisk) &&
    (value.engine === null || isEngine(value.engine))
  );
}

/** Una lectura del equipo en este instante. */
export async function systemLiveGet(): Promise<SystemLiveDto> {
  const response = await invoke("system_live_get");
  if (!isSystemLive(response)) throw new ContractShapeError("systemLive");
  return response;
}

/** Nadie mira ya: el backend suelta lo que tenía abierto. */
export async function systemLiveStop(): Promise<void> {
  await invoke("system_live_stop");
}
