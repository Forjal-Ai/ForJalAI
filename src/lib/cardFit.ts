/**
 * ¿Aprovecha el motor instalado la tarjeta de este equipo? (T11, fase 2). Espejo de
 * `src-tauri/src/engines/card_fit.rs`: solo lectura y sin red.
 */
import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";
import { engineCatalogGet, engineCatalogRefresh } from "./engineCatalog";

const PROBLEMS = ["unused", "slower", "missing"] as const;

export interface CardFitDto {
  engineId: string;
  version: string;
  installationId: string;
  /** `unused`: es para otra tarjeta y trabaja con el procesador. `slower`: la usa, pero hay uno
   *  hecho para ella. `missing`: le falta la parte que es para ella y no arranca (Strata). */
  problem: (typeof PROBLEMS)[number];
  /** La tarjeta de este equipo; `null` = no dice su nombre. */
  card: string | null;
  /** Para qué tarjetas es el instalado; `null` = para ninguna en concreto. */
  madeFor: string | null;
  /** Lo que se descarga para cambiarlo; `null` = sin consultar el catálogo. */
  downloadBytes: number | null;
}

/** Exportada para probarla con lo que escribe Rust. */
export function isCardFit(value: unknown): value is CardFitDto {
  if (typeof value !== "object" || value === null) return false;
  const item = value as Record<string, unknown>;
  const text = (field: unknown) => typeof field === "string" && field !== "";
  return (
    text(item.engineId) &&
    text(item.version) &&
    text(item.installationId) &&
    PROBLEMS.some((problem) => problem === item.problem) &&
    (item.card === null || typeof item.card === "string") &&
    (item.madeFor === null || typeof item.madeFor === "string") &&
    (item.downloadBytes === null ||
      (typeof item.downloadBytes === "number" && item.downloadBytes >= 0))
  );
}

/** Los motores instalados que tienen otro paquete mejor para este equipo. */
export async function engineCardFit(): Promise<CardFitDto[]> {
  const response = await invoke("engine_card_fit");
  if (!Array.isArray(response) || !response.every(isCardFit)) {
    throw new ContractShapeError("cardFit");
  }
  return response;
}

/** Rust baja el paquete de lo último que se consultó. Si la versión instalada no está ahí, se
 *  pregunta: es lo único que hace red antes de descargar, y solo tras pulsar el botón. */
export async function readyToSwap({ engineId, version }: CardFitDto): Promise<void> {
  const known = await engineCatalogGet(engineId);
  if (known.releases.some((release) => release.version === version)) return;
  await engineCatalogRefresh(engineId);
}
