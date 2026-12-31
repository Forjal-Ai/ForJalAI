/**
 * Cuánto se le pide a cada modelo que piense (T8, fase 1a). Se recuerda por
 * configuración, porque lo que admite uno no lo admite otro, y viaja con cada
 * pregunta: cambiarlo no reinicia el motor.
 *
 * Es solo un recuerdo de la interfaz. Qué se puede ofrecer lo dice el motor; si
 * lo guardado ya no se ofrece, vale lo normal.
 */
import { useCallback, useMemo, useState } from "react";
import type { ThinkingDto } from "./inference";

export const THINKING_STORAGE_KEY = "law.thinking.v1";

interface Remembered {
  /** Ausente = lo normal. */
  readonly level?: ThinkingDto;
  /** Se le pidió que no pensara y pensó: no se vuelve a ofrecer. */
  readonly ignoresOff?: boolean;
}
type Store = Readonly<Record<string, Remembered>>;

const isLevel = (value: unknown): value is ThinkingDto => value === "off" || value === "deep";

function read(): Store {
  try {
    const parsed: unknown = JSON.parse(window.localStorage.getItem(THINKING_STORAGE_KEY) ?? "{}");
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return {};
    return Object.fromEntries(
      Object.entries(parsed).flatMap(([id, value]: [string, unknown]): [string, Remembered][] => {
        if (typeof value !== "object" || value === null) return [];
        const { level, ignoresOff } = value as Record<string, unknown>;
        return [
          [id, { ...(isLevel(level) ? { level } : {}), ...(ignoresOff === true ? { ignoresOff } : {}) }],
        ];
      }),
    );
  } catch {
    return {};
  }
}

export interface ThinkingChoice {
  /** Lo que se ofrece además de lo normal; vacío = el control no sale. */
  readonly options: readonly ThinkingDto[];
  /** Lo que viajará con la próxima pregunta; `null` = lo normal, no se manda nada. */
  readonly level: ThinkingDto | null;
  readonly choose: (level: ThinkingDto | null) => void;
  /** Ese modelo ha pensado aunque se le pidió que no. */
  readonly ignoredOff: (profileId: string) => void;
}

export function useThinking(
  profileId: string | null,
  offered: readonly ThinkingDto[],
): ThinkingChoice {
  const [store, setStore] = useState<Store>(read);
  const change = useCallback((id: string, next: (current: Remembered) => Remembered) => {
    // Se relee: otra parte de la app pudo guardar mientras tanto.
    const all = read();
    const changed = { ...all, [id]: next(all[id] ?? {}) };
    setStore(changed);
    try {
      window.localStorage.setItem(THINKING_STORAGE_KEY, JSON.stringify(changed));
    } catch {
      // Sin almacén disponible: el recuerdo es comodidad, no un requisito.
    }
  }, []);
  const mine = profileId === null ? undefined : store[profileId];
  const options = useMemo(
    () => offered.filter((level) => isLevel(level) && !(level === "off" && mine?.ignoresOff)),
    [offered, mine?.ignoresOff],
  );
  return {
    options,
    level: mine?.level !== undefined && options.includes(mine.level) ? mine.level : null,
    choose: (level) => {
      if (profileId === null) return;
      change(profileId, ({ ignoresOff }) => ({
        ...(level === null ? {} : { level }),
        ...(ignoresOff ? { ignoresOff } : {}),
      }));
    },
    ignoredOff: useCallback((id) => change(id, () => ({ ignoresOff: true })), [change]),
  };
}
