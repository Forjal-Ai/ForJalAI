/**
 * Lo que está a medio escribir en el chat (T6, fase 5): texto, adjuntos y, si
 * no se pudo enviar, el motivo. Un borrador por conversación y otro para la
 * que aún no existe (`NEW_CHAT`): se escribe sin crear nada y la conversación
 * nace al enviar.
 *
 * Vive en `keptState`: sigue ahí al cambiar de sección y volver, y se pierde
 * al cerrar la app. Se puede escribir aunque el chat ya no esté a la vista (la
 * respuesta a una creación llega cuando llega).
 */

import { useCallback, useMemo } from "react";
import { useKeptState } from "../../lib/keptState";
import type { SwitchDto } from "../../lib/skills";
import type { Attachment } from "./attachments";
import type { DraftFile } from "./files";

/** Borrador de la conversación nueva. No choca con ninguna: los ids son UUID. */
export const NEW_CHAT = "nueva";

export interface Draft {
  readonly text: string;
  /** Textos y códigos cortos: van dentro del mensaje. */
  readonly attachments: readonly Attachment[];
  /** Los que lee Rust: documentos, y lo que no cabe en un mensaje (T13). */
  readonly files: readonly DraftFile[];
  /** Archivos que no se pudieron adjuntar, cada uno con su motivo. */
  readonly notices: readonly string[];
  /** Textos cortos que se están abriendo: el envío los espera. */
  readonly reading: number;
  /** Por qué no se pudo enviar. */
  readonly error: string | null;
  /** Título que le puso la app al crearla. Mientras no tenga preguntas, puede
   *  cambiarlo; uno puesto por el usuario, nunca. */
  readonly autoTitle: string | null;
  /** Instrucciones de la conversación que aún no existe. Las de una que ya
   *  existe están guardadas con ella. */
  readonly instructions: string;
  /** Lo que se está escribiendo en el panel de instrucciones; `null` = nada. */
  readonly instructionsEdit: string | null;
  /** Habilidades que se llaman en esta pregunta, por su nombre (T9, fase 1b). */
  readonly calls: readonly string[];
  /** Las que se encienden en la conversación que aún no existe: se guardan con su
   *  primera pregunta. */
  readonly skills: readonly SwitchDto[];
  /** La aplicación que se elige para esta pregunta, y las que se encienden en la
   *  conversación que aún no existe (T9, fase 2c). */
  readonly app: string | null;
  readonly apps: readonly string[];
}

export const EMPTY_DRAFT: Draft = {
  text: "",
  attachments: [],
  files: [],
  notices: [],
  reading: 0,
  error: null,
  autoTitle: null,
  instructions: "",
  instructionsEdit: null,
  calls: [],
  skills: [],
  app: null,
  apps: [],
};

type Drafts = Readonly<Record<string, Draft>>;
const NONE: Drafts = {};

let attachmentSeq = 0;
/** Id de un adjunto, único mientras la app esté abierta. */
export const newAttachmentId = (): string => `adjunto-${(attachmentSeq += 1)}`;

export interface DraftStore {
  of: (key: string) => Draft;
  change: (key: string, next: (draft: Draft) => Draft) => void;
  drop: (key: string) => void;
}

export function useDrafts(): DraftStore {
  const [drafts, setDrafts] = useKeptState<Drafts>("chat.drafts", NONE);
  const change = useCallback(
    (key: string, next: (draft: Draft) => Draft) =>
      setDrafts((all) => ({ ...all, [key]: next(all[key] ?? EMPTY_DRAFT) })),
    [setDrafts],
  );
  const drop = useCallback(
    (key: string) =>
      setDrafts((all) => {
        const { [key]: _dropped, ...rest } = all;
        return rest;
      }),
    [setDrafts],
  );
  return useMemo(
    () => ({ of: (key) => drafts[key] ?? EMPTY_DRAFT, change, drop }),
    [drafts, change, drop],
  );
}

/**
 * Un envío a la vez. `take` se decide en el acto (sin esperar a que se
 * repinte), así que un doble clic o dos Intro seguidos no crean dos
 * conversaciones; y sigue cerrado aunque se cambie de sección a mitad.
 */
export function useSendLock(): {
  /** Borrador que se está enviando; `null` si ninguno. */
  held: string | null;
  take: (key: string) => boolean;
  release: () => void;
} {
  const [held, setHeld] = useKeptState<string | null>("chat.sending", null);
  const take = useCallback(
    (key: string) => {
      let taken = false;
      setHeld((current) => {
        taken = current === null;
        return taken ? key : current;
      });
      return taken;
    },
    [setHeld],
  );
  const release = useCallback(() => setHeld(null), [setHeld]);
  return { held, take, release };
}
