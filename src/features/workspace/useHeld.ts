/**
 * Algo pedido con el modelo aún cargándose (T6, fase 5d; T8, fase 1c): queda
 * apuntado y se hace, una sola vez, en cuanto se puede.
 *
 * Vive en `keptState`: cambiar de sección no lo anula, y si el modelo está listo
 * antes de volver al chat, se hace al volver.
 */
import { useEffect, useRef } from "react";
import { useKeptState } from "../../lib/keptState";

/** Entre «arranca», «comprobando» y «listo» hay lecturas sueltas que no dicen
 *  nada: hasta aquí no se da por perdido. */
const GRACE_MS = 2_000;

export interface Held<T> {
  readonly item: T | null;
  readonly hold: (item: T) => void;
  readonly drop: () => void;
}

export function useHeld<T extends object>(
  key: string,
  {
    wanted,
    coming,
    ready,
    lost,
    act,
  }: {
    /** ¿Sigue teniendo sentido lo que se apuntó? */
    wanted: (item: T) => boolean;
    /** El motor está en camino. */
    coming: boolean;
    /** Ya se puede hacer. */
    ready: (item: T) => boolean;
    /** El modelo que se esperaba no ha podido cargarse. */
    lost: boolean;
    act: (item: T) => void;
  },
): Held<T> {
  const [item, setItem] = useKeptState<T | null>(key, null);
  const latest = useRef(act);
  latest.current = act;
  const gone = item !== null && (lost || !wanted(item));
  const now = item !== null && !gone && ready(item);

  useEffect(() => {
    if (item === null) return undefined;
    if (gone) {
      setItem(null);
      return undefined;
    }
    if (now) {
      // Quien lo quita de la espera lo hace: una sola vez aunque el efecto se
      // repita al volver a la página.
      let mine = false;
      setItem((current) => {
        mine = current === item;
        return mine ? null : current;
      });
      if (mine) latest.current(item);
      return undefined;
    }
    if (coming) return undefined;
    const timer = window.setTimeout(() => setItem(null), GRACE_MS);
    return () => window.clearTimeout(timer);
  }, [item, gone, now, coming, setItem]);

  return { item: gone ? null : item, hold: setItem, drop: () => setItem(null) };
}
