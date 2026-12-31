/**
 * Los archivos de un borrador y lo que se cuenta de cada uno (T13). Lógica pura.
 */
import type { I18n } from "../../i18n";
import { numberFormat } from "../../i18n/format";
import {
  isFile,
  isImage,
  type AttachmentDto,
  type DocumentFactsDto,
  type FileDto,
  type ImageDto,
} from "../../lib/attachments";
import { uiText } from "../../lib/uiText";

/** Lo que admite Rust (`documents/mod.rs`). */
export const MAX_READ_BYTES = 100 * 1024 * 1024;
/** Archivos en una pregunta (`storage/attachments.rs`). */
export const MAX_FILES = 20;

/** Un archivo que lee Rust, o una imagen, mientras se escribe la pregunta. */
export type DraftFile =
  | {
      readonly state: "reading";
      /** Con el que se pregunta cómo va y se para. */
      readonly ticket: string;
      readonly name: string;
    }
  | {
      readonly state: "ready";
      readonly ticket: string;
      readonly attachment: AttachmentDto;
      /** De una imagen recién adjuntada: la que se manda, para enseñarla, y la original, que
       *  tiene más detalle para leer sus letras. */
      readonly picture?: { readonly shown: Blob; readonly original: Blob };
    };

/** Los que solo entiende Rust. Un `.csv` es texto, pero sus cuentas las hace él. */
const FOR_RUST = new Set([
  "pdf", "doc", "docx", "docm", "dot", "dotx", "dotm", "odt", "rtf",
  "xls", "xlsx", "xlsm", "xlsb", "xltx", "xltm", "ods", "csv", "tsv",
  "ppt", "pptx", "pptm", "pps", "ppsx", "ppsm", "potx", "odp",
  "zip",
]);

export function isForRust(name: string): boolean {
  const dot = name.lastIndexOf(".");
  return dot > 0 && FOR_RUST.has(name.slice(dot + 1).toLowerCase());
}

export const isReading = (files: readonly DraftFile[]): boolean =>
  files.some((file) => file.state === "reading");

/** Uno que ya se leyó para otra pregunta: al cambiarla, sigue con ella. */
export const asDraftFile = (attachment: AttachmentDto): DraftFile => ({
  state: "ready",
  ticket: attachment.id,
  attachment,
});

/** Lo que se supone que le cabe a un modelo que no lo dice, y la parte de eso que se llena de
 *  archivos si no sabe buscar en ellos: lo mismo que `documents/turn.rs`. */
const UNKNOWN_CONTEXT = 8_192;
const LETTERS_PER_TOKEN = 3;
const SHARE = 0.45;

/** ¿Le caben enteros a un modelo que no sabe buscar en ellos? */
export function fitWhole(files: readonly AttachmentDto[], contextTokens: number | null): boolean {
  const letters = files
    .filter(isFile)
    .flatMap(({ facts }) => facts.documents)
    .reduce((sum, document) => sum + document.letters, 0);
  return letters <= (contextTokens ?? UNKNOWN_CONTEXT) * LETTERS_PER_TOKEN * SHARE;
}

/** Los que ya se pueden enviar. */
export const readyFiles = (files: readonly DraftFile[]): AttachmentDto[] =>
  files.flatMap((file) => (file.state === "ready" ? [file.attachment] : []));

/** Las imágenes que se van a enviar. */
export const draftImages = (files: readonly DraftFile[]): ImageDto[] =>
  readyFiles(files).filter(isImage);

export const nameOf = (file: DraftFile): string =>
  file.state === "ready" ? file.attachment.name : file.name;

/** «98 páginas», «1.200 filas», «3 hojas, 540 filas». */
function documentSize(document: DocumentFactsDto, i18n: I18n): string {
  const t = i18n.t.files;
  const count = (value: number) => numberFormat(i18n.language).format(value);
  if (document.tables.length > 0) {
    const rows = document.tables.reduce((sum, table) => sum + table.rows, 0);
    const text = t.rows(rows, count(rows));
    return document.tables.length === 1
      ? text
      : `${t.sheets(document.tables.length, count(document.tables.length))}, ${text}`;
  }
  // Los trozos los hace ForJalAI: al usuario no le dicen nada.
  if (document.unit === "part") return "";
  return t[document.unit === "slide" ? "slides" : "pages"](document.parts, count(document.parts));
}

/** Lo que se dice de un archivo en su ficha; vacío si no hay nada que contar. */
export function fileSize({ format, facts }: FileDto, i18n: I18n): string {
  const [only, ...others] = facts.documents;
  if (format === "zip" || only === undefined || others.length > 0) {
    const count = facts.documents.length;
    return i18n.t.files.files(count, numberFormat(i18n.language).format(count));
  }
  return documentSize(only, i18n);
}

/** Los que se nombran uno a uno. */
const MAX_NAMED = 5;
const MAX_REASONS = 20;

/** Por qué no se ha leído cada uno de los que iban en un `.zip`. */
export function skippedReasons({ facts }: FileDto, i18n: I18n): string[] {
  const reasons = facts.skipped
    .slice(0, MAX_REASONS)
    .map(({ name, why }) => uiText({ code: `attachment.problem.${why}`, params: { name } }, i18n));
  const more = facts.skipped.length - reasons.length;
  return more === 0
    ? reasons
    : [...reasons, i18n.t.files.moreSkipped(numberFormat(i18n.language).format(more))];
}

/** Lo que hay que saber antes de fiarse: leído de una imagen, cortado, sin leer. `all`:
 *  también lo que no se ha leído. */
export function fileWarnings({ facts }: FileDto, i18n: I18n, all = true): string[] {
  const t = i18n.t.files;
  const count = (value: number) => numberFormat(i18n.language).format(value);
  const sum = (of: (document: DocumentFactsDto) => number) =>
    facts.documents.reduce((total, document) => total + of(document), 0);
  const scanned = sum((document) => document.scanned);
  const unread = sum((document) => document.unread);
  const skipped = all ? facts.skipped.map(({ name }) => name) : [];
  return [
    ...(scanned > 0 ? [t.scanned] : []),
    ...(unread > 0 ? [t.unread(unread, count(unread))] : []),
    ...(facts.documents.some((document) => document.cut) ? [t.cut] : []),
    ...(skipped.length > 0
      ? [
          t.skipped(
            skipped.length,
            skipped.slice(0, MAX_NAMED).join(", ") + (skipped.length > MAX_NAMED ? "…" : ""),
          ),
        ]
      : []),
  ];
}

/** «Leyendo… 12 de 112». */
export function progressText(
  progress: { done: number; total: number } | null,
  i18n: I18n,
): string {
  const t = i18n.t.files;
  if (progress === null || progress.total === 0) return t.reading;
  const count = (value: number) => numberFormat(i18n.language).format(value);
  return t.readingOf(count(Math.min(progress.done + 1, progress.total)), count(progress.total));
}
