/**
 * Lecturas en vivo mientras alguien las mira (T6): una cada 2 s, la siguiente
 * solo cuando ha terminado la anterior. Al salir de la pestaña, o con la
 * ventana oculta, cesan y el backend suelta lo que tenía abierto.
 */

import { useEffect, useState } from "react";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import {
  systemLiveGet,
  systemLiveStop,
  type ReadingDto,
  type SystemLiveDto,
} from "../../lib/systemLive";

export const LIVE_INTERVAL_MS = 2_000;
/** Las que se recuerdan de cada uso: un minuto. */
export const RECENT_READINGS = 31;

/** Los últimos usos (0–100) de cada cosa, del más antiguo al de ahora; `null` = no se pudo leer. */
export type Recent = ReadonlyMap<string, readonly (number | null)[]>;

function remember(before: Recent, live: SystemLiveDto): Recent {
  const next = new Map<string, readonly (number | null)[]>();
  const add = (key: string, { value }: ReadingDto) =>
    next.set(key, [...(before.get(key) ?? []), value].slice(-RECENT_READINGS));
  for (const gpu of live.gpus) add(`gpu:${gpu.index}`, gpu.loadPercent);
  add("cpu", live.cpu.loadPercent);
  for (const disk of live.disks) add(`disk:${disk.mount}`, disk.activePercent);
  return next;
}

interface Live {
  live: SystemLiveDto | null;
  error: unknown;
  recent: Recent;
}
const NOTHING: Recent = new Map();

/** Una vez que alguien empieza a mirar. */
interface Watch {
  timer?: ReturnType<typeof setTimeout>;
}

/** Las órdenes van en fila: «soltar» nunca adelanta a una lectura en curso ni
 *  corta la de quien vuelve a entrar. */
let queue: Promise<unknown> = Promise.resolve();
function inOrder<T>(task: () => Promise<T>): Promise<T> {
  const next = queue.then(task, task);
  queue = next.catch(() => undefined);
  return next;
}

export function useSystemLive(): Live {
  const [state, setState] = useState<Live>({ live: null, error: null, recent: NOTHING });

  useEffect(() => {
    if (!isTauriRuntime()) return;
    /** Cada vez que se empieza a mirar; `null` = nadie mira. */
    let watch = null as Watch | null;

    const start = () => {
      if (watch !== null || document.visibilityState === "hidden") return;
      const mine: Watch = {};
      watch = mine;
      // Lo de antes de dejar de mirar no es «el último minuto».
      let recent = NOTHING;
      const read = async () => {
        try {
          const live = await inOrder(async () => (watch === mine ? systemLiveGet() : null));
          if (watch === mine && live !== null) {
            recent = remember(recent, live);
            setState({ live, error: null, recent });
          }
        } catch (error) {
          // Lo último leído ya no es «ahora»: se retira y se dice qué pasó.
          recent = NOTHING;
          if (watch === mine) setState({ live: null, error, recent });
        }
        if (watch === mine) mine.timer = setTimeout(() => void read(), LIVE_INTERVAL_MS);
      };
      void read();
    };
    const stop = () => {
      if (watch === null) return;
      clearTimeout(watch.timer);
      watch = null;
      // Si no se pudo soltar, no hay nada que el usuario pueda hacer.
      inOrder(systemLiveStop).catch(() => undefined);
    };
    const onVisibility = () => (document.visibilityState === "hidden" ? stop() : start());

    start();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      stop();
    };
  }, []);

  return state;
}

/** Texto del fallo de lectura, en el idioma activo. */
export function useLiveError(error: unknown): string | null {
  const i18n = useI18n();
  return error === null ? null : errorText(error, i18n);
}
