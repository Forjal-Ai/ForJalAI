/**
 * «Reparto propuesto» de llama.cpp (T7, fase 3b; espejo de
 * `engines/split_proposal.rs`). Rust hace la cuenta con la herramienta del
 * propio motor y la memoria libre de ese momento; aquí no se calcula ninguna
 * cifra. Pedirla no guarda ni arranca nada.
 */
import { invoke } from "@tauri-apps/api/core";
import { contractShapeMessage } from "./contractError";
import { asStrataCommandError, StrataCommandError } from "./strataModels";
import type { Tuning } from "./tuning";

/** Lo que ocupa el modelo en la tarjeta o en la RAM. */
export interface PlaceDto {
  weightsBytes: number;
  conversationBytes: number;
  /** Memoria de trabajo del motor. */
  workingBytes: number;
  leftBytes: number;
  /** Lo que no cabe en lo que hay libre. */
  missingBytes: number;
}

export interface SplitDto {
  /** `null` = no se sabe con cuánto arrancará. */
  contextTokens: number | null;
  card: PlaceDto;
  ram: PlaceDto;
}

export interface SplitProposalDto {
  freeCardBytes: number;
  freeRamBytes: number;
  readAtStartBytes: number;
  now: SplitDto;
  /** `null` = no hay nada mejor que proponer. */
  proposed: { tuning: Tuning; reserveMib: number; split: SplitDto } | null;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isCount = (value: unknown): value is number => Number.isInteger(value) && (value as number) >= 0;

const isPlace = (value: unknown): value is PlaceDto =>
  isRecord(value) &&
  [value.weightsBytes, value.conversationBytes, value.workingBytes, value.leftBytes, value.missingBytes].every(isCount);

const isSplit = (value: unknown): value is SplitDto =>
  isRecord(value) &&
  (value.contextTokens === null || isCount(value.contextTokens)) &&
  isPlace(value.card) &&
  isPlace(value.ram);

export function isSplitProposal(value: unknown): value is SplitProposalDto {
  if (!isRecord(value)) return false;
  const { proposed } = value;
  return (
    [value.freeCardBytes, value.freeRamBytes, value.readAtStartBytes].every(isCount) &&
    isSplit(value.now) &&
    (proposed === null ||
      (isRecord(proposed) && isRecord(proposed.tuning) && isCount(proposed.reserveMib) && isSplit(proposed.split)))
  );
}

export async function splitPropose(exePath: string, modelPath: string, tuning: Tuning): Promise<SplitProposalDto> {
  let response: unknown;
  try {
    response = await invoke("llama_split_propose", { exePath, modelPath, tuning });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  if (!isSplitProposal(response)) throw new StrataCommandError("ipcRejected", contractShapeMessage("llamaProfile"));
  return response;
}
