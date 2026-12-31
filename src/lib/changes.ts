/**
 * Los cambios que propone el modelo en un proyecto (T8, fase 3; espejo de
 * `storage/types.rs` y `protected/changes.rs`). La interfaz los enseña y dice qué
 * se decide; quien escribe en el disco es Rust, que vuelve a comprobarlo todo.
 */
import { invoke } from "@tauri-apps/api/core";
import type { I18n } from "../i18n";
import { ContractShapeError } from "./contractError";
import { isUiText, type UiTextDto } from "./uiText";

/** Un trozo que cambia. Cada línea lleva delante lo que le pasa: un espacio si
 *  sigue igual, `-` si se quita, `+` si se pone, y `\` si la de encima se queda sin
 *  salto de línea. */
export interface HunkDto {
  oldStart: number;
  newStart: number;
  lines: string[];
}

export type ChangeStateDto = "proposed" | "applied" | "rejected" | "undone";

export interface ChangeDto {
  /** Su número dentro de la respuesta. */
  position: number;
  path: string;
  state: ChangeStateDto;
  /** El archivo es nuevo. */
  creates: boolean;
  added: number;
  removed: number;
  hunks: HunkDto[];
  /** Huella de cómo queda el archivo: es lo que se acepta al aplicarlo. */
  result: string;
  /** Se ha rehecho porque el archivo cambió después de leerlo el modelo. */
  moved: boolean;
  /** Por qué no se puede aplicar, o deshacer; ausente = aún no se ha mirado. */
  problem?: UiTextDto | null;
  /** Ya no se puede deshacer, pero queda la copia de lo que había. */
  copyLeft?: boolean;
}

/** Lo que el modelo va escribiendo para proponerlo. */
export interface WritingDto {
  tool: string;
  /** El archivo, en cuanto se sabe. */
  target: string | null;
  lines: number;
  /** Las últimas líneas. */
  tail: string;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

export const isHunk = (value: unknown): value is HunkDto =>
  isRecord(value) &&
  Number.isInteger(value.oldStart) &&
  Number.isInteger(value.newStart) &&
  Array.isArray(value.lines) &&
  value.lines.every((line) => typeof line === "string" && /^[ +\-\\]/.test(line));

const STATES: readonly unknown[] = ["proposed", "applied", "rejected", "undone"];

export function isChange(value: unknown): value is ChangeDto {
  return (
    isRecord(value) &&
    ["position", "added", "removed"].every((key) => Number.isInteger(value[key])) &&
    ["path", "result"].every((key) => typeof value[key] === "string") &&
    ["creates", "moved"].every((key) => typeof value[key] === "boolean") &&
    STATES.includes(value.state) &&
    Array.isArray(value.hunks) &&
    value.hunks.every(isHunk)
  );
}

/** Uno que Rust acaba de comparar con el disco. */
const isChecked = (value: unknown): value is ChangeDto =>
  isChange(value) &&
  (value.problem === null || isUiText(value.problem)) &&
  typeof value.copyLeft === "boolean";

async function call<T>(
  command: string,
  args: Record<string, unknown>,
  valid: (value: unknown) => value is T,
): Promise<T> {
  const answer: unknown = await invoke(command, args);
  if (!valid(answer)) throw new ContractShapeError("change");
  return answer;
}

export type ChangesByMessage = Record<string, ChangeDto[]>;

/** Cómo están ahora los cambios de una conversación, por su respuesta. */
export const changesCheck = (conversationId: string): Promise<ChangesByMessage> =>
  call(
    "changes_check",
    { conversationId },
    (value): value is ChangesByMessage =>
      isRecord(value) &&
      Object.values(value).every((all) => Array.isArray(all) && all.every(isChecked)),
  );

/** Escribe el cambio que se ve. `written: false` = ya no saldría eso y no se ha
 *  tocado nada; `change` trae lo que saldría ahora. */
export const changeApply = (
  messageId: string,
  position: number,
  seen: string,
): Promise<{ change: ChangeDto; written: boolean }> =>
  call(
    "change_apply",
    { messageId, position, seen },
    (value): value is { change: ChangeDto; written: boolean } =>
      isRecord(value) && isChecked(value.change) && typeof value.written === "boolean",
  );

export const changeReject = (messageId: string, position: number): Promise<ChangeDto> =>
  call("change_reject", { messageId, position }, isChecked);

export const changeUndo = (messageId: string, position: number): Promise<ChangeDto> =>
  call("change_undo", { messageId, position }, isChecked);

/** Guarda en otro sitio lo que había antes. `null` = se canceló. */
export const changeSaveCopy = (
  messageId: string,
  position: number,
  i18n: I18n,
): Promise<string | null> =>
  call(
    "change_save_copy",
    { messageId, position, dialogTitle: i18n.t.coding.changes.saveCopyTitle },
    (value): value is string | null => value === null || typeof value === "string",
  );
