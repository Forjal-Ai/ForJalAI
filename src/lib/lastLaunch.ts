/**
 * Último perfil arrancado (Engine Studio · «Tu motor»): motor + id del
 * perfil, recordados en `localStorage` para ofrecer «Arrancar de nuevo».
 *
 * Es solo una preferencia de la interfaz: el perfil vive en su almacén del
 * backend (cada motor tiene el suyo) y, al leerlo, quien lo usa
 * comprueba que siga existiendo; si no, se descarta (nunca se ofrece
 * arrancar un perfil borrado).
 */

/** Motores que ForJalAI sabe arrancar. */
export const LAUNCH_ENGINES = ["basalt", "strata", "llama-cpp"] as const;
export type LastLaunchEngine = (typeof LAUNCH_ENGINES)[number];

export interface LastLaunch {
  engine: LastLaunchEngine;
  profileId: string;
}

export const LAST_LAUNCH_STORAGE_KEY = "law.lastLaunch.v1";

/** Guarda estricta: cualquier otra forma se trata como «sin recuerdo». */
export function isLastLaunch(value: unknown): value is LastLaunch {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    (LAUNCH_ENGINES as readonly unknown[]).includes(candidate.engine) &&
    typeof candidate.profileId === "string" &&
    candidate.profileId !== ""
  );
}

export function readLastLaunch(): LastLaunch | null {
  try {
    const raw = window.localStorage.getItem(LAST_LAUNCH_STORAGE_KEY);
    if (raw === null) return null;
    const parsed: unknown = JSON.parse(raw);
    return isLastLaunch(parsed) ? { engine: parsed.engine, profileId: parsed.profileId } : null;
  } catch {
    // Almacén ilegible o contenido corrupto: sin recuerdo (nunca se adivina).
    return null;
  }
}

export function writeLastLaunch(value: LastLaunch): void {
  try {
    window.localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify(value));
  } catch {
    // Sin almacén disponible: el recuerdo es comodidad, no un requisito.
  }
}

export function clearLastLaunch(): void {
  try {
    window.localStorage.removeItem(LAST_LAUNCH_STORAGE_KEY);
  } catch {
    // Ídem.
  }
}
