/**
 * Cuánto ha tardado cada perfil en poder usarse en este equipo (T6, fase 5d):
 * los últimos arranques vistos, en `localStorage`. Con eso el chat dice lo que
 * suele tardar mientras se carga un modelo.
 *
 * Es solo un recuerdo de la interfaz: sin arranques anteriores no se estima
 * nada, y lo que se enseña es «suele tardar», nunca un progreso del motor.
 */

export const START_TIMES_STORAGE_KEY = "law.startTimes.v1";
/** Arranques que se recuerdan de cada perfil. */
const KEPT = 5;
/** Más que esto no es un arranque (el equipo se suspendió a mitad): es el
 *  plazo con el que el propio supervisor lo da por fallido. */
const LONGEST_MS = 300_000;

type StartTimes = Record<string, number[]>;

const isDuration = (value: unknown): value is number =>
  typeof value === "number" && value > 0 && value <= LONGEST_MS;

function read(): StartTimes {
  try {
    const parsed: unknown = JSON.parse(window.localStorage.getItem(START_TIMES_STORAGE_KEY) ?? "{}");
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    return Object.fromEntries(
      Object.entries(parsed).flatMap(([id, times]: [string, unknown]) => {
        const valid = Array.isArray(times) ? times.filter(isDuration).slice(-KEPT) : [];
        return valid.length > 0 ? [[id, valid]] : [];
      }),
    );
  } catch {
    return {};
  }
}

export function recordStart(profileId: string, durationMs: number): void {
  if (!isDuration(durationMs)) return;
  const times = read();
  times[profileId] = [...(times[profileId] ?? []), Math.round(durationMs)].slice(-KEPT);
  try {
    window.localStorage.setItem(START_TIMES_STORAGE_KEY, JSON.stringify(times));
  } catch {
    // Sin almacén disponible: el recuerdo es comodidad, no un requisito.
  }
}

/** Lo que suele tardar (la mediana); `null` = no se ha visto arrancar. */
export function expectedStart(profileId: string): number | null {
  const times = [...(read()[profileId] ?? [])].sort((a, b) => a - b);
  return times[Math.floor(times.length / 2)] ?? null;
}
