/**
 * Leer los archivos que se adjuntan, y preparar las imágenes (T13). Cada uno va por su cuenta: su
 * ficha sale en el acto y dice cómo va; si no se puede leer, se quita y se dice por qué.
 *
 * Lo que se está leyendo sigue aunque se cambie de sección: el resultado llega al borrador,
 * que vive por encima de las páginas (`useDrafts`).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { I18n } from "../../i18n";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import {
  dropFile,
  keepImage,
  loadImage,
  readFile,
  readLetters,
  readProgress,
  stopReading,
  type ReadProgress,
} from "../../lib/attachments";
import { isUiText, uiText } from "../../lib/uiText";
import { formatSize } from "./attachments";
import { MAX_FILES, MAX_READ_BYTES, type DraftFile } from "./files";
import { grayOf, isHeic, preparePicture } from "./picture";
import type { Draft, DraftStore } from "./useDrafts";

/** Cada cuánto se pregunta cómo va. Solo mientras se lee algo. */
const ASK_EVERY_MS = 400;

let seq = 0;
const newTicket = (): string => `lectura-${Date.now().toString(36)}-${(seq += 1)}`;

export interface FileToRead {
  readonly name: string;
  readonly size: number;
  arrayBuffer(): Promise<ArrayBuffer>;
}

type Ready = Extract<DraftFile, { state: "ready" }>;

interface Task {
  readonly name: string;
  readonly work: (ticket: string) => Promise<Omit<Ready, "state" | "ticket">>;
  /** Lo que vuelve a su sitio si sale mal. */
  readonly instead?: DraftFile;
}

export interface FileReader {
  /** Empieza a leerlos y los pone en ese borrador. */
  readonly add: (key: string, files: readonly FileToRead[]) => void;
  /** Lo mismo con imágenes. */
  readonly addPictures: (key: string, files: readonly File[]) => void;
  /** Cambia una imagen por lo que tenga escrito: para un modelo que no ve. */
  readonly readLettersOf: (key: string, file: DraftFile, conversationId: string | null) => void;
  /** Lo quita: si se está leyendo, se para; si ya se leyó, se borra lo leído. */
  readonly remove: (key: string, file: DraftFile) => void;
  /** Cómo va cada uno, por su número. */
  readonly progress: ReadonlyMap<string, ReadProgress>;
}

const NOTHING: ReadonlyMap<string, ReadProgress> = new Map();

/** La ventana no sabe abrir esa imagen. */
class UnknownPicture extends Error {}

/** Por qué no se ha podido, en palabras. */
function reasonOf(rejection: unknown, name: string, i18n: I18n): string {
  if (isUiText(rejection)) return uiText(rejection, i18n);
  if (rejection instanceof UnknownPicture) {
    const t = i18n.t.files.picture;
    return isHeic(name) ? t.heic(name) : t.unknown(name);
  }
  return i18n.t.chat.rejected.unreadable(name);
}

const bytesOf = async (file: { arrayBuffer(): Promise<ArrayBuffer> }): Promise<Uint8Array> =>
  new Uint8Array(await file.arrayBuffer());

async function keepPicture(name: string, original: Blob): Promise<Omit<Ready, "state" | "ticket">> {
  const { blob } = await preparePicture(original).catch(() => {
    throw new UnknownPicture();
  });
  const attachment = await keepImage(name, await bytesOf(blob));
  return { attachment, picture: { shown: blob, original } };
}

export function useFileReader(drafts: DraftStore, visible: Draft): FileReader {
  const i18n = useI18n();
  const [progress, setProgress] = useState<ReadonlyMap<string, ReadProgress>>(NOTHING);
  const latest = useRef({ drafts, i18n });
  latest.current = { drafts, i18n };

  const say = useCallback((key: string, notice: string) => {
    latest.current.drafts.change(key, (draft) => ({
      ...draft,
      notices: draft.notices.includes(notice) ? draft.notices : [...draft.notices, notice],
    }));
  }, []);

  const run = useCallback(
    async (key: string, { name, work, instead }: Task, ticket: string): Promise<void> => {
      let next: DraftFile | null = instead ?? null;
      let done: Ready | null = null;
      let notice: string | null = null;
      try {
        done = { state: "ready", ticket, ...(await work(ticket)) };
        next = done;
      } catch (rejection) {
        notice = reasonOf(rejection, name, latest.current.i18n);
      }
      let kept = false;
      latest.current.drafts.change(key, (draft) => {
        kept = draft.files.some((one) => one.ticket === ticket);
        if (!kept) return draft;
        const files = draft.files.flatMap((one) =>
          one.ticket !== ticket ? [one] : next === null ? [] : [next],
        );
        return { ...draft, files };
      });
      // Si lo han quitado, no hay nada que contar.
      if (kept && notice !== null) say(key, notice);
      // Lo quitaron justo cuando acababa: lo leído no es de nadie. Y si ha cambiado por
      // otro, el de antes tampoco.
      const unused = !kept ? done : done !== null && instead?.state === "ready" ? instead : null;
      if (unused !== null) void dropFile(unused.attachment.id).catch(() => {});
    },
    [say],
  );

  const start = useCallback(
    (key: string, tasks: readonly Task[]) => {
      const { t, language } = latest.current.i18n;
      const started = tasks.map((task) => ({ task, ticket: newTicket() }));
      let taken: typeof started = [];
      latest.current.drafts.change(key, (draft) => {
        taken = started.slice(0, Math.max(0, MAX_FILES - draft.files.length));
        const waiting = taken.map(
          ({ task, ticket }): DraftFile => ({ state: "reading", ticket, name: task.name }),
        );
        return { ...draft, files: [...draft.files, ...waiting] };
      });
      if (taken.length < started.length) {
        say(key, t.files.tooMany(numberFormat(language).format(MAX_FILES)));
      }
      for (const { task, ticket } of taken) void run(key, task, ticket);
    },
    [run, say],
  );

  const add = useCallback(
    (key: string, files: readonly FileToRead[]) => {
      const { t, language } = latest.current.i18n;
      const fine = files.filter((file) => {
        if (file.size <= MAX_READ_BYTES) return true;
        say(key, t.files.tooBig(file.name, formatSize(MAX_READ_BYTES, language)));
        return false;
      });
      start(
        key,
        fine.map((file) => ({
          name: file.name,
          work: async (ticket) => ({
            attachment: await readFile(file.name, await bytesOf(file), ticket),
          }),
        })),
      );
    },
    [start, say],
  );

  const addPictures = useCallback(
    (key: string, files: readonly File[]) =>
      start(
        key,
        files.map((file) => ({ name: file.name, work: () => keepPicture(file.name, file) })),
      ),
    [start],
  );

  const readLettersOf = useCallback(
    (key: string, file: DraftFile, conversationId: string | null) => {
      if (file.state !== "ready" || file.attachment.kind !== "image") return;
      const { attachment: image, picture } = file;
      const ticket = newTicket();
      latest.current.drafts.change(key, (draft) => ({
        ...draft,
        notices: [],
        files: draft.files.map((one) =>
          one.ticket === file.ticket ? { state: "reading", ticket, name: image.name } : one,
        ),
      }));
      const work: Task["work"] = async () => {
        const source = picture?.original ?? (await loadImage(conversationId, image));
        if (source === null) throw new UnknownPicture();
        return { attachment: await readLetters(image.name, await grayOf(source), ticket) };
      };
      void run(key, { name: image.name, work, instead: file }, ticket);
    },
    [run],
  );

  const remove = useCallback((key: string, file: DraftFile) => {
    latest.current.drafts.change(key, (draft) => ({
      ...draft,
      files: draft.files.filter((one) => one.ticket !== file.ticket),
      notices: [],
    }));
    const done = file.state === "ready" ? dropFile(file.attachment.id) : stopReading(file.ticket);
    void done.catch(() => {});
  }, []);

  // Solo se pregunta por los que se ven, y solo mientras se leen.
  const reading = visible.files
    .flatMap((file) => (file.state === "reading" ? [file.ticket] : []))
    .join(" ");
  useEffect(() => {
    if (reading === "") {
      setProgress(NOTHING);
      return undefined;
    }
    let alive = true;
    const ask = async (): Promise<void> => {
      const all = await Promise.all(
        reading.split(" ").map(async (ticket) => {
          const now = await readProgress(ticket).catch(() => null);
          return now === null ? [] : [[ticket, now] as const];
        }),
      );
      if (alive) setProgress(new Map(all.flat()));
    };
    const timer = window.setInterval(() => void ask(), ASK_EVERY_MS);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [reading]);

  return useMemo(
    () => ({ add, addPictures, readLettersOf, remove, progress }),
    [add, addPictures, readLettersOf, remove, progress],
  );
}
