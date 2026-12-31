/**
 * Memoria en disco (T12, segunda parte; espejo de `protected/disk_memory.rs`): lo que el modelo ya
 * ha leído de cada conversación, guardado para no releerlo al volver. Cuándo se guarda y se
 * recupera lo decide Rust.
 */
import { invoke } from "@tauri-apps/api/core";
import type { Language } from "../i18n";
import { ContractShapeError } from "./contractError";
import { formatDecimal } from "./format";
import { isAmount, isCount, isList, isShape, orNull } from "./speedFigures";

export interface DiskMemoryDto {
  /** Lo que puede ocupar; 0 = apagada. */
  maxGb: number;
  choicesGb: number[];
  bytes: number;
  conversations: number;
  /** Hoy ya no escribe más en el disco. */
  enoughToday: boolean;
  /** Queda tan poco sitio en el disco que no guarda nada. */
  diskIsFull: boolean;
  /** El motor en marcha no sabe guardar. */
  otherEngine: boolean;
  /** Lo que ocupan las que guarda Strata por su cuenta. */
  strataBytes: number;
}

export interface ConversationMemoryDto {
  /** El motor en marcha sabe guardar, y está encendida. */
  works: boolean;
  /** Lo que ocupa en el disco; `null` = no está guardada. */
  bytes: number | null;
  /** Lo que costó recuperarla, y lo que habría costado releerla. */
  recoveredMs: number | null;
  rereadMs: number | null;
}

const isYesOrNo = (value: unknown): boolean => typeof value === "boolean";

export const isDiskMemory = (value: unknown): value is DiskMemoryDto =>
  isShape(value) &&
  [value.maxGb, value.conversations].every(isCount) &&
  isList(value.choicesGb, isCount) &&
  [value.bytes, value.strataBytes].every(isAmount) &&
  [value.enoughToday, value.diskIsFull, value.otherEngine].every(isYesOrNo);

export const isConversationMemory = (value: unknown): value is ConversationMemoryDto =>
  isShape(value) &&
  isYesOrNo(value.works) &&
  [value.bytes, value.recoveredMs, value.rereadMs].every(orNull(isAmount));

async function ask(command: string, args?: Record<string, unknown>): Promise<DiskMemoryDto> {
  const answer: unknown = await invoke(command, args);
  if (!isDiskMemory(answer)) throw new ContractShapeError("diskMemory");
  return answer;
}

export const diskMemoryStatus = (): Promise<DiskMemoryDto> => ask("disk_memory_status");

/** Con 0 se apaga y se borra lo guardado. */
export const diskMemoryLimit = (maxGb: number): Promise<DiskMemoryDto> =>
  ask("disk_memory_limit", { maxGb });

export const diskMemoryClear = (): Promise<DiskMemoryDto> => ask("disk_memory_clear");

/** El usuario tiene delante esa conversación; `null` = una nueva. Contesta al acabar de guardar la
 *  que deja y de recuperar esta. */
export const conversationOpened = (conversationId: string | null): Promise<unknown> =>
  invoke("conversation_opened", { conversationId });

export async function conversationMemory(conversationId: string): Promise<ConversationMemoryDto> {
  const answer: unknown = await invoke("conversation_memory", { conversationId });
  if (!isConversationMemory(answer)) throw new ContractShapeError("diskMemory");
  return answer;
}

/** Lo que se puede elegir: «10 GB». */
export const formatMax = (gb: number): string => `${gb} GB`;

/** «391 MB», «3,2 GB». Con menos de un giga, los megas: «0,4 GB» diría poco. */
export function formatKept(bytes: number, language: Language = "es"): string {
  return bytes < 1e9
    ? `${formatDecimal(bytes / 1e6, 0, language)} MB`
    : `${formatDecimal(bytes / 1e9, 1, language)} GB`;
}
