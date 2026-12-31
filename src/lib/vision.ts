/**
 * Qué modelos del usuario ven imágenes, y si ya se ha bajado el archivo con el que lo hacen (T13):
 * espejo de `src-tauri/src/engines/llama/vision.rs`. Solo con llama.cpp.
 */
import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";

export interface ProfileVisionDto {
  readonly profileId: string;
  /** Cómo se llama el modelo: «Ornith 1.5 9B». */
  readonly modelName: string;
  /** Con este nombre se pide la descarga de lo que le falta. */
  readonly packId: string;
  /** Lo que pesa. */
  readonly bytes: number;
  /** Ya está bajado. */
  readonly ready: boolean;
  /** Lee bien la letra pequeña. */
  readonly smallPrint: boolean;
}

export function isProfileVision(value: unknown): value is ProfileVisionDto {
  if (typeof value !== "object" || value === null) return false;
  const { profileId, modelName, packId, bytes, ready, smallPrint } = value as Record<
    string,
    unknown
  >;
  return (
    typeof profileId === "string" &&
    typeof modelName === "string" &&
    typeof packId === "string" &&
    typeof bytes === "number" &&
    typeof ready === "boolean" &&
    typeof smallPrint === "boolean"
  );
}

/** Los que ven. Los que no salen aquí, o no ven, o no se sabe. */
export async function visionProfiles(): Promise<ProfileVisionDto[]> {
  const found: unknown = await invoke("llama_vision_profiles");
  if (!Array.isArray(found) || !found.every(isProfileVision)) {
    throw new ContractShapeError("vision");
  }
  return found;
}
