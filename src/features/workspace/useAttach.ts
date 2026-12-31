/**
 * Adjuntar archivos a lo que se escribe. Un texto o un código cortos van dentro del mensaje,
 * como siempre; lo demás (un PDF, un Excel, un texto que no cabe) lo lee Rust (T13). La ventana
 * experimental solo sabe lo primero.
 */
import { useEffect, useMemo } from "react";
import { useI18n } from "../../i18n/I18nProvider";
import type { ReadProgress } from "../../lib/attachments";
import {
  MAX_FILE_BYTES,
  MAX_MESSAGE_CHARS,
  attachmentBudgetChars,
  attachmentsChars,
  isRejection,
  readAttachment,
  rejectionMessage,
  type Attachment,
  type AttachmentRejectionKind,
} from "./attachments";
import { isForRust, type DraftFile } from "./files";
import { isPicture } from "./picture";
import { newAttachmentId, type Draft, type DraftStore } from "./useDrafts";
import { useFileReader, type FileToRead } from "./useFileReader";

export interface Attaching {
  /** Lo que pueden ocupar los que van dentro del mensaje. */
  readonly budget: number;
  readonly add: (files: readonly File[]) => void;
  /** Quita uno de los que van dentro del mensaje. */
  readonly remove: (id: string) => void;
  /** Quita uno de los que lee Rust. */
  readonly removeFile: (file: DraftFile) => void;
  /** Cambia una imagen por lo que tenga escrito. */
  readonly readLettersOf: (file: DraftFile, conversationId: string | null) => void;
  /** Cómo va cada uno de los que se están leyendo. */
  readonly progress: ReadonlyMap<string, ReadProgress>;
}

/** Los que no pueden ir dentro del mensaje, pero Rust quizá sepa leer. */
const FOR_RUST: ReadonlySet<AttachmentRejectionKind> = new Set([
  "binary",
  "overBudget",
  "tooLargeFile",
]);

/** Un adjunto del mensaje, como archivo. */
function asFile({ name, content }: Attachment): FileToRead {
  const bytes = new TextEncoder().encode(content);
  return { name, size: bytes.length, arrayBuffer: () => Promise.resolve(bytes.buffer) };
}

export function useAttach({
  drafts,
  draftKey,
  draft,
  contextTokens,
  canRead,
}: {
  drafts: DraftStore;
  draftKey: string;
  draft: Draft;
  /** Lo que le cabe al modelo cargado. */
  contextTokens: number | null;
  /** Hay quien lea documentos: la ruta protegida. */
  canRead: boolean;
}): Attaching {
  const i18n = useI18n();
  const reader = useFileReader(drafts, draft);
  const budget = attachmentBudgetChars(contextTokens);

  const add = (files: readonly File[]): void => {
    const key = draftKey;
    const startingWith = draft.attachments;
    const pictures = canRead ? files.filter(isPicture) : [];
    const documents = canRead
      ? files.filter(
          (file) =>
            !pictures.includes(file) && (isForRust(file.name) || file.size > MAX_FILE_BYTES),
        )
      : [];
    drafts.change(key, (current) => ({ ...current, notices: [], reading: current.reading + 1 }));
    reader.addPictures(key, pictures);
    reader.add(key, documents);
    void (async () => {
      const added: Attachment[] = [];
      const notices: string[] = [];
      const toRead: File[] = [];
      const texts = files.filter((file) => !documents.includes(file) && !pictures.includes(file));
      for (const file of texts) {
        const result = await readAttachment(
          file,
          [...startingWith, ...added],
          budget,
          newAttachmentId,
        );
        if (!isRejection(result)) added.push(result);
        else if (canRead && FOR_RUST.has(result.kind)) toRead.push(file);
        else notices.push(rejectionMessage(result, budget, i18n));
      }
      drafts.change(key, (current) => ({
        ...current,
        attachments: [...current.attachments, ...added],
        notices: [...current.notices, ...notices],
        reading: Math.max(0, current.reading - 1),
      }));
      reader.add(key, toRead);
    })();
  };

  // Se adjuntaron para un modelo con más memoria, o sin ninguno cargado, y ya no caben en el
  // mensaje: los más largos los lee Rust, y el modelo busca en ellos.
  const taken = useMemo(() => attachmentsChars(draft.attachments), [draft.attachments]);
  const roomWith = (text: string): number =>
    Math.min(budget, MAX_MESSAGE_CHARS - text.trim().length);
  const overflows = canRead && draft.attachments.length > 0 && taken > roomWith(draft.text);
  useEffect(() => {
    if (!overflows) return;
    let moved: Attachment[] = [];
    drafts.change(draftKey, (current) => {
      const kept: Attachment[] = [];
      const shortest = [...current.attachments].sort((a, b) => a.content.length - b.content.length);
      for (const one of shortest) {
        if (attachmentsChars([...kept, one]) <= roomWith(current.text)) kept.push(one);
      }
      moved = current.attachments.filter((one) => !kept.includes(one));
      return { ...current, attachments: current.attachments.filter((one) => kept.includes(one)) };
    });
    reader.add(draftKey, moved.map(asFile));
    // Solo cuando dejan de caber: `drafts` y `reader` son otro objeto en cada cambio.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [overflows, draftKey]);

  return {
    budget,
    add,
    remove: (id) =>
      drafts.change(draftKey, (current) => ({
        ...current,
        attachments: current.attachments.filter((item) => item.id !== id),
        notices: [],
      })),
    removeFile: (file) => reader.remove(draftKey, file),
    readLettersOf: (file, conversationId) => reader.readLettersOf(draftKey, file, conversationId),
    progress: reader.progress,
  };
}
