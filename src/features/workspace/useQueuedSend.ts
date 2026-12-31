/**
 * Enviar con el modelo aún cargándose (T6, fase 5d) o con los archivos aún leyéndose (T13): el
 * mensaje queda apuntado y sale en cuanto se puede (`useHeld`). Cualquier cambio en lo
 * escrito, abrir otra conversación, un archivo que no se ha podido leer o que el motor deje
 * de venir lo anulan, y el texto se queda en el cuadro: nunca se envía algo distinto de lo que
 * se pidió.
 */
import { EMPTY_DRAFT, type Draft } from "./useDrafts";
import { useHeld } from "./useHeld";

export interface QueuedSend {
  readonly waiting: boolean;
  readonly queue: () => void;
  readonly cancel: () => void;
}

interface Queued {
  /** De qué conversación es. */
  readonly key: string;
  readonly draft: Draft;
}

const tickets = ({ files }: Draft): string => files.map(({ ticket }) => ticket).join(" ");

/** Es lo mismo que se pidió enviar: de los archivos solo ha podido cambiar que ya están leídos. */
export const isSameRequest = (before: Draft, now: Draft): boolean =>
  (Object.keys(EMPTY_DRAFT) as (keyof Draft)[]).every(
    (field) => field === "files" || before[field] === now[field],
  ) && tickets(before) === tickets(now);

export function useQueuedSend({
  scope = "",
  key,
  draft,
  coming,
  ready,
  lost,
  send,
}: {
  /** De quién es lo que espera: el Chat, o un proyecto. */
  scope?: string;
  key: string;
  draft: Draft;
  /** El motor está en camino, o los archivos se están leyendo. */
  coming: boolean;
  /** Este mismo borrador ya se puede enviar. */
  ready: boolean;
  /** El modelo que se esperaba no ha podido cargarse. */
  lost: boolean;
  send: () => void;
}): QueuedSend {
  const held = useHeld<Queued>(`${scope}chat.queued`, {
    wanted: (item) => item.key === key && isSameRequest(item.draft, draft),
    coming,
    ready: () => ready,
    lost,
    act: send,
  });
  return {
    waiting: held.item !== null,
    queue: () => held.hold({ key, draft }),
    cancel: held.drop,
  };
}
