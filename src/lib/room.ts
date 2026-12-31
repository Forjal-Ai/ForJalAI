/**
 * «Hacer sitio» (T12; espejo de `system/room.rs`): los programas abiertos que más memoria ocupan,
 * y pedir a uno que se cierre. Qué se puede cerrar lo decide Rust; aquí se comprueba la forma.
 */
import { invoke } from "@tauri-apps/api/core";
import { BackendError, ContractShapeError } from "./contractError";
import { isAmount, isCount, isList, isOneOf, isShape, isText, orNull } from "./speedFigures";
import { isUiText, type UiTextDto } from "./uiText";

export interface ProgramDto {
  id: string;
  name: string;
  /** Lo que quedaría libre al cerrarlo. */
  ramBytes: number;
  /** `null` = Windows no lo ha dicho. */
  cardBytes: number | null;
  /** Ventanas que se cerrarían. 0 = ninguna: no se puede cerrar desde aquí. */
  windows: number;
}

export interface RoomDto {
  /** Del que más ocupa al que menos. */
  programs: ProgramDto[];
  freeRamBytes: number | null;
  /** Lo que usan Windows, los servicios y los controladores. */
  systemRamBytes: number | null;
}

/** `asking` = su ventana sigue ahí; `background` = sigue en marcha sin ventana; `refused` =
 *  Windows no deja pedírselo. */
export type CloseOutcomeDto = "closed" | "asking" | "background" | "refused";

export interface CloseDto {
  outcome: CloseOutcomeDto;
  freeRamBytes: number | null;
}

const isProgram = (value: unknown): boolean =>
  isShape(value) &&
  isText(value.id) &&
  typeof value.name === "string" &&
  isAmount(value.ramBytes) &&
  orNull(isAmount)(value.cardBytes) &&
  isCount(value.windows);

export const isRoom = (value: unknown): value is RoomDto =>
  isShape(value) &&
  isList(value.programs, isProgram) &&
  [value.freeRamBytes, value.systemRamBytes].every(orNull(isAmount));

export const isClose = (value: unknown): value is CloseDto =>
  isShape(value) &&
  isOneOf(["closed", "asking", "background", "refused"])(value.outcome) &&
  orNull(isAmount)(value.freeRamBytes);

export async function roomPrograms(): Promise<RoomDto> {
  const response: unknown = await invoke("room_programs");
  if (!isRoom(response)) throw new ContractShapeError("room");
  return response;
}

/** Se lo pide a uno, como al pulsar su X. Puede tardar unos segundos en contestar. */
export async function roomClose(id: string): Promise<CloseDto> {
  const response: unknown = await invoke("room_close", { id });
  if (!isClose(response)) throw new ContractShapeError("room");
  return response;
}

/** Los fallos por falta de memoria, con lo que hace falta y lo que hay, en GB. */
const SHORTAGES: Readonly<Record<string, readonly [string, string | null]>> = {
  "strataServe.error.insufficientMemory": ["neededGb", "freeGb"],
  "strataServe.error.expertRam": ["wantedGb", "freeGb"],
  "strataServe.error.ramShort": ["neededGb", "freeGb"],
  "strataServe.slow.tightRam": ["neededGb", "freeGb"],
  "recommender.exclusion.needsRoom": ["missingGb", null],
};

/** ¿Alguno de estos avisos dice que un modelo cabe, pero dejando poca memoria para lo demás? */
export const isTight = (cautions: readonly UiTextDto[]): boolean =>
  cautions.some(({ code }) => code === "recommender.caution.tightRam");

/** Los bytes que faltan, si lo que ha fallado es que no hay memoria libre. `null` = es otra cosa. */
export function shortageOf(failure: unknown): number | null {
  const message =
    failure instanceof BackendError
      ? failure.text
      : isShape(failure) && isUiText(failure.message)
        ? failure.message
        : failure;
  if (!isUiText(message)) return null;
  const { code, params }: UiTextDto = message;
  const names = SHORTAGES[code];
  if (names === undefined) return null;
  const figure = (name: string | null) => (name === null ? 0 : params[name]);
  const [needed, free] = names.map(figure);
  return typeof needed === "number" && typeof free === "number" && needed > free ? (needed - free) * 1e9 : null;
}
