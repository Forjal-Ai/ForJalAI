/**
 * Última vez que se vio en marcha cada perfil (T1.8, ajuste 12): motor + id
 * → instante (ms del epoch), en `localStorage`. Lo anota «Tu motor» cuando
 * observa una ejecución activa de ese perfil, y lo muestra la sección
 * «Perfiles» de Avanzado.
 *
 * Es solo un recuerdo de la interfaz: lo anterior a esta versión no consta
 * («sin registro»), y borrar los datos del navegador lo olvida. Nunca se
 * inventa una fecha.
 */

import { LAUNCH_ENGINES, type LastLaunchEngine } from "./lastLaunch";

export const PROFILE_USAGE_STORAGE_KEY = "law.profileUsage.v1";

/** Clave de un perfil en el registro. */
export function usageKey(engine: LastLaunchEngine, profileId: string): string {
  return `${engine}:${profileId}`;
}

/** Registro completo (tolerante: lo que no tenga forma válida se ignora). */
export function readProfileUsage(): Record<string, number> {
  try {
    const raw = window.localStorage.getItem(PROFILE_USAGE_STORAGE_KEY);
    if (raw === null) return {};
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    const usage: Record<string, number> = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      const known = LAUNCH_ENGINES.some((engine) => key.startsWith(`${engine}:`) && key.length > engine.length + 1);
      if (known && typeof value === "number" && Number.isFinite(value)) {
        usage[key] = value;
      }
    }
    return usage;
  } catch {
    return {};
  }
}

/** Anota que el perfil se vio en marcha en `atMs`. */
export function recordProfileUsage(
  engine: LastLaunchEngine,
  profileId: string,
  atMs: number,
): void {
  try {
    const usage = readProfileUsage();
    usage[usageKey(engine, profileId)] = atMs;
    window.localStorage.setItem(PROFILE_USAGE_STORAGE_KEY, JSON.stringify(usage));
  } catch {
    // Sin almacén disponible: el recuerdo es comodidad, no un requisito.
  }
}
