/**
 * Qué versión de llama.cpp usa cada modelo (T16, decisión 204). Espejo de
 * `src-tauri/src/engines/llama/versions.rs`: al cargar un modelo se prueba con la más nueva, y si no
 * arranca sigue con la suya.
 */
import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";
import { asStrataCommandError } from "./strataModels";

const NEWER = ["next", "failed", "chosen"] as const;

export interface InstalledVersionDto {
  installationId: string;
  version: string;
  /** Lo que ocupa en el disco. */
  bytes: number;
}

export interface ModelVersionDto {
  profileId: string;
  version: string;
  /** Qué pasa con la más nueva. `next`: se probará al cargarlo. `failed`: no arrancó con ella.
   *  `chosen`: el usuario no la quiere. `null`: ya la usa. */
  newer: (typeof NEWER)[number] | null;
  /** Falta contárselo al usuario. */
  news: boolean;
}

export interface LlamaVersionsDto {
  /** De la más nueva a la más antigua. */
  installed: InstalledVersionDto[];
  models: ModelVersionDto[];
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isText = (value: unknown): value is string => typeof value === "string" && value !== "";

/** Exportada para probarla con lo que escribe Rust. */
export function isLlamaVersions(value: unknown): value is LlamaVersionsDto {
  return (
    isRecord(value) &&
    Array.isArray(value.installed) &&
    value.installed.every(
      (one) =>
        isRecord(one) &&
        isText(one.installationId) &&
        isText(one.version) &&
        typeof one.bytes === "number" &&
        one.bytes >= 0,
    ) &&
    Array.isArray(value.models) &&
    value.models.every(
      (one) =>
        isRecord(one) &&
        isText(one.profileId) &&
        isText(one.version) &&
        (one.newer === null || NEWER.some((state) => state === one.newer)) &&
        typeof one.news === "boolean",
    )
  );
}

async function ask(command: string, args?: Record<string, unknown>): Promise<LlamaVersionsDto> {
  const answer = await invoke(command, args).catch((rejection: unknown) => {
    throw asStrataCommandError(rejection);
  });
  if (!isLlamaVersions(answer)) throw new ContractShapeError("llamaVersions");
  return answer;
}

export const llamaVersions = (): Promise<LlamaVersionsDto> => ask("llama_versions");

/** Con la más nueva, se vuelve a probar. Con otra, se queda con ella. */
export const chooseLlamaVersion = (profileId: string, version: string): Promise<LlamaVersionsDto> =>
  ask("llama_version_choose", { profileId, version });

/** El usuario ya sabe que ese modelo no arranca con la más nueva. */
export async function seenLlamaVersion(profileId: string): Promise<void> {
  await invoke("llama_version_seen", { profileId });
}
