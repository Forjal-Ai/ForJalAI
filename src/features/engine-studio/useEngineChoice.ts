/**
 * Motor que se está mirando en Motores (T6, ajuste del selector): el que
 * eligió el usuario, que se recuerda, o uno de partida mientras no elija.
 *
 * De partida: el último que se arrancó; si no, uno instalado; si no, uno que
 * este equipo admita. Se fija con la primera lectura: instalar o desinstalar
 * no cambia de motor a quien lo está mirando.
 *
 * Cuál admite este equipo puede tardar: lo dice el catálogo, que la primera vez
 * llega de Internet. Mientras no se sepa no se elige ninguno, en vez de cambiarlo
 * después.
 */

import { useCallback, useRef, useState } from "react";
import { readLastLaunch } from "../../lib/lastLaunch";
import type { EngineRow } from "./useEngineRows";

export const ENGINE_CHOICE_STORAGE_KEY = "law.engineStudio.engine.v1";

function readChoice(): string | null {
  try {
    return window.localStorage.getItem(ENGINE_CHOICE_STORAGE_KEY);
  } catch {
    return null;
  }
}

function startingEngine(rows: readonly EngineRow[]): string | null {
  const last = readLastLaunch()?.engine;
  const used =
    rows.find(({ engine }) => engine.id === last) ??
    rows.find(({ installation }) => installation !== null);
  if (used !== undefined) return used.engine.id;
  for (const { engine, offerPending, incompatibility } of rows) {
    // Podría ser este: hasta saberlo no se pasa al siguiente.
    if (offerPending) return null;
    if (incompatibility === null) return engine.id;
  }
  return rows[0]?.engine.id ?? null;
}

export interface EngineChoice {
  /** `null` = todavía no se sabe cuál enseñar. */
  selectedId: string | null;
  select: (engineId: string) => void;
}

export function useEngineChoice(rows: readonly EngineRow[] | null): EngineChoice {
  const [chosen, setChosen] = useState(readChoice);
  const starting = useRef<string | null>(null);
  if (starting.current === null && rows !== null) starting.current = startingEngine(rows);

  const select = useCallback((engineId: string) => {
    setChosen(engineId);
    try {
      window.localStorage.setItem(ENGINE_CHOICE_STORAGE_KEY, engineId);
    } catch {
      // Sin almacén: la elección vale mientras se mira la página.
    }
  }, []);

  const known = rows?.some(({ engine }) => engine.id === chosen) === true;
  return { selectedId: known ? chosen : rows === null ? null : starting.current, select };
}
