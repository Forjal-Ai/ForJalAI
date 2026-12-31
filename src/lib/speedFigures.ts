/**
 * Cifras de las pruebas de velocidad y de «Afinar» (espejo de `FiguresDto`), y las
 * comprobaciones de forma que comparten sus dos contratos.
 */

/** Tokens por segundo: mediana y cuánto cambió entre repeticiones. */
export interface FigureDto {
  median: number;
  min: number;
  max: number;
  variationPercent: number;
}

export interface FiguresDto {
  /** `null` = ya tenía leído el texto: no hay lectura que medir. */
  read: FigureDto | null;
  write: FigureDto;
  /** Reescribir un archivo. `null` = una prueba anterior a esta medida. */
  rewrite: FigureDto | null;
}

/** Lo que se mide. */
export type SpeedMeasure = "write" | "rewrite" | "read";

export type Shape = Record<string, unknown>;
export const isShape = (value: unknown): value is Shape =>
  typeof value === "object" && value !== null && !Array.isArray(value);
export const isCount = (value: unknown): value is number => Number.isInteger(value) && (value as number) >= 0;
export const isText = (value: unknown): value is string => typeof value === "string" && value !== "";
export const isAmount = (value: unknown): value is number =>
  typeof value === "number" && Number.isFinite(value) && value >= 0;
export const orNull = (check: (value: unknown) => boolean) => (value: unknown) => value === null || check(value);
export const isOneOf = (options: readonly unknown[]) => (value: unknown) => options.includes(value);
export const isList = (value: unknown, check: (item: unknown) => boolean) =>
  Array.isArray(value) && value.every(check);

const isFigure = (value: unknown): boolean =>
  isShape(value) && [value.median, value.min, value.max, value.variationPercent].every(isAmount);

export const isFigures = (value: unknown): boolean =>
  isShape(value) && orNull(isFigure)(value.read) && isFigure(value.write) && orNull(isFigure)(value.rewrite);

export const isMeasure = isOneOf(["write", "rewrite", "read"]);
