/**
 * Arrancar sabiendo que va a ir muy despacio (decisión 199). Rust no arranca a la primera un modelo
 * de Strata que se va a leer del disco, o que deja el equipo sin memoria: antes dice por qué. Quien
 * lo quiera igual lo acepta una vez, y ese aviso no vuelve a salir con esa configuración.
 */
import { asSupervisorError } from "./supervisor";

const STORAGE_KEY = "law.slowStart.v1";
/** El código con que lo rechaza Rust (`strata_serve::SLOW_START`). */
export const SLOW_START = "slowStart";

export interface SlowStart {
  readonly profileId: string;
  /** Qué aviso: el código de su texto. */
  readonly warning: string;
}

/** De cada configuración, el último aviso aceptado. */
function accepted(): Record<string, unknown> {
  try {
    const parsed: unknown = JSON.parse(window.localStorage.getItem(STORAGE_KEY) ?? "{}");
    return typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

export function acceptedSlowStart(profileId: string): string | null {
  const warning = accepted()[profileId];
  return typeof warning === "string" ? warning : null;
}

export function acceptSlowStart({ profileId, warning }: SlowStart): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify({ ...accepted(), [profileId]: warning }));
  } catch {
    // Sin dónde guardarlo, se volverá a preguntar.
  }
}

/** Si lo que ha contestado Rust es ese aviso, cuál. `null` = es un fallo de verdad. */
export function slowStartOf(rejection: unknown, profileId: string): SlowStart | null {
  const error = asSupervisorError(rejection);
  return error?.code === SLOW_START ? { profileId, warning: error.message.code } : null;
}
