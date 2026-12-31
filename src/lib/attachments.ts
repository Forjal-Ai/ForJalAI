/**
 * Los archivos adjuntos que lee Rust (T13): PDF, Word, Excel, PowerPoint, OpenDocument,
 * CSV y ZIP. La ventana manda los bytes y Rust los abre en otro proceso, encerrado; aquí
 * solo vuelve la ficha: cuántas páginas, qué hojas, qué no se ha podido leer. Un texto o
 * un código cortos siguen yendo dentro del mensaje (`features/workspace/attachments.ts`).
 *
 * Y las imágenes, que prepara la ventana (`features/workspace/picture.ts`) y Rust guarda.
 */
import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";

export type DocumentFormat = "pdf" | "word" | "sheet" | "slides" | "text";
/** En qué se divide: páginas, diapositivas o trozos. */
export type DocumentUnit = "page" | "slide" | "part";

export interface TableFactsDto {
  readonly name: string;
  readonly rows: number;
  readonly columns: number;
}

export interface DocumentFactsDto {
  /** Su nombre, o su ruta dentro del `.zip`. */
  readonly name: string;
  readonly format: DocumentFormat;
  readonly unit: DocumentUnit;
  readonly parts: number;
  /** Cuánto hay escrito: así se sabe si le cabe a un modelo. */
  readonly letters: number;
  /** Páginas leídas de una imagen: puede haber fallado alguna palabra. */
  readonly scanned: number;
  /** Páginas con una imagen que no se ha podido leer. */
  readonly unread: number;
  /** Era demasiado largo y falta el final. */
  readonly cut: boolean;
  readonly tables: readonly TableFactsDto[];
}

export interface AttachmentFactsDto {
  readonly documents: readonly DocumentFactsDto[];
  /** Lo que iba en un `.zip` y no se ha leído. */
  readonly skipped: readonly { readonly name: string; readonly why: string }[];
}

interface AttachmentCard {
  readonly id: string;
  readonly name: string;
  /** Lo que pesaba el archivo; de una imagen, lo que pesa ya preparada. */
  readonly bytes: number;
}

export interface FileDto extends AttachmentCard {
  readonly kind: "document";
  /** Uno de `DocumentFormat`, o `zip`. */
  readonly format: string;
  readonly facts: AttachmentFactsDto;
}

export interface ImageDto extends AttachmentCard {
  readonly kind: "image";
  /** `png` o `jpeg`. */
  readonly format: string;
  readonly facts: { readonly width: number; readonly height: number };
}

export type AttachmentDto = FileDto | ImageDto;

export const isImage = (attachment: AttachmentDto): attachment is ImageDto =>
  attachment.kind === "image";
export const isFile = (attachment: AttachmentDto): attachment is FileDto =>
  attachment.kind === "document";

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isText = (value: unknown): value is string => typeof value === "string";
const isCount = (value: unknown): value is number => Number.isInteger(value) && Number(value) >= 0;

function isDocument(value: unknown): value is DocumentFactsDto {
  return (
    isRecord(value) &&
    isText(value.name) &&
    isText(value.format) &&
    isText(value.unit) &&
    isCount(value.parts) &&
    isCount(value.letters) &&
    isCount(value.scanned) &&
    isCount(value.unread) &&
    typeof value.cut === "boolean" &&
    Array.isArray(value.tables) &&
    value.tables.every(
      (table) =>
        isRecord(table) && isText(table.name) && isCount(table.rows) && isCount(table.columns),
    )
  );
}

function isFacts(facts: unknown): facts is AttachmentFactsDto {
  return (
    isRecord(facts) &&
    Array.isArray(facts.documents) &&
    facts.documents.every(isDocument) &&
    Array.isArray(facts.skipped) &&
    facts.skipped.every((one) => isRecord(one) && isText(one.name) && isText(one.why))
  );
}

const isSize = (facts: unknown): facts is ImageDto["facts"] =>
  isRecord(facts) && isCount(facts.width) && isCount(facts.height);

/** Lo que hay guardado de uno. Lo que se cuenta de él puede faltar: se guarda como texto, y
 *  uno dañado no impide abrir la conversación. */
export interface StoredAttachmentDto extends AttachmentCard {
  readonly kind: AttachmentDto["kind"];
  readonly format: string;
  readonly facts: unknown;
}

export function isStoredAttachment(value: unknown): value is StoredAttachmentDto {
  return (
    isRecord(value) &&
    (value.kind === "document" || value.kind === "image") &&
    isText(value.id) &&
    isText(value.name) &&
    isText(value.format) &&
    isCount(value.bytes)
  );
}

export const isAttachmentDto = (value: unknown): value is AttachmentDto =>
  isStoredAttachment(value) &&
  (value.kind === "image" ? isSize(value.facts) : isFacts(value.facts));

const NO_FACTS: AttachmentFactsDto = { documents: [], skipped: [] };
const NO_SIZE: ImageDto["facts"] = { width: 0, height: 0 };

/** El guardado, para enseñarlo. */
export const fromStored = ({ facts, ...card }: StoredAttachmentDto): AttachmentDto =>
  card.kind === "image"
    ? { ...card, kind: "image", facts: isSize(facts) ? facts : NO_SIZE }
    : { ...card, kind: "document", facts: isFacts(facts) ? facts : NO_FACTS };

/** No ha llegado a preguntarse, y se arregla quitando el archivo o volviendo a adjuntarlo. */
export const isAttachmentProblem = (code: string): boolean =>
  code === "attachmentGone" || code === "tooManyAttachments";

async function sent(
  command: string,
  bytes: Uint8Array,
  headers: Record<string, string>,
): Promise<AttachmentDto> {
  const read: unknown = await invoke(command, bytes, { headers });
  if (!isAttachmentDto(read)) throw new ContractShapeError("attachment");
  return read;
}

/** Una cabecera no admite tildes: el nombre va escrito como en una dirección. */
const named = (name: string) => ({ "x-name": encodeURIComponent(name) });

/** Lee un archivo. Se rechaza con un `UiTextDto` que dice por qué. `ticket` lo pone quien
 *  llama, y con él pregunta cómo va o lo para. */
export const readFile = (
  name: string,
  bytes: Uint8Array,
  ticket: string,
): Promise<AttachmentDto> => sent("attachment_read", bytes, { ...named(name), "x-ticket": ticket });

/** Una imagen en grises, un byte por punto. */
export interface GrayImage {
  readonly width: number;
  readonly height: number;
  readonly gray: Uint8Array;
}

/** Lee las letras de una imagen: lo que se le puede dar a un modelo que no ve. */
export const readLetters = (
  name: string,
  { width, height, gray }: GrayImage,
  ticket: string,
): Promise<AttachmentDto> =>
  sent("attachment_read", gray, {
    ...named(name),
    "x-ticket": ticket,
    "x-size": `${width}x${height}`,
  });

/** Guarda una imagen que ha preparado la ventana. */
export const keepImage = (name: string, bytes: Uint8Array): Promise<AttachmentDto> =>
  sent("attachment_image", bytes, named(name));

/** Una imagen guardada; `null` = ya no está. */
export async function loadImage(
  conversationId: string | null,
  { id, format }: ImageDto,
): Promise<Blob | null> {
  const bytes: unknown = await invoke("attachment_picture", { conversationId, id });
  if (!(bytes instanceof ArrayBuffer)) throw new ContractShapeError("attachment");
  return bytes.byteLength === 0 ? null : new Blob([bytes], { type: `image/${format}` });
}

export interface ReadProgress {
  readonly done: number;
  readonly total: number;
}

/** Cómo va; `null` = ya no se está leyendo. */
export async function readProgress(ticket: string): Promise<ReadProgress | null> {
  const now: unknown = await invoke("attachment_progress", { ticket });
  if (now === null) return null;
  if (isRecord(now) && isCount(now.done) && isCount(now.total)) {
    return { done: now.done, total: now.total };
  }
  throw new ContractShapeError("attachment");
}

export const stopReading = (ticket: string): Promise<unknown> =>
  invoke("attachment_stop", { ticket });

/** El usuario lo quita antes de enviar: lo leído se borra. */
export const dropFile = (id: string): Promise<unknown> => invoke("attachment_drop", { id });

/** Una celda; `null` = vacía. */
export type CellDto = string | number | null;

/** Lo que se ha leído de un documento, para poder comprobarlo. */
export interface ReadDocumentDto {
  readonly name: string;
  readonly unit: DocumentUnit;
  /** En un texto, la línea en la que empieza cada trozo. */
  readonly lines: readonly number[];
  readonly parts: readonly string[];
  readonly tables: readonly {
    readonly name: string;
    readonly title: string;
    readonly columns: readonly string[];
    readonly rows: readonly (readonly CellDto[])[];
    /** Las que hay: se enseñan las primeras. */
    readonly total: number;
  }[];
  /** No se enseña entero. */
  readonly cut: boolean;
}

const isTexts = (value: unknown): value is string[] => Array.isArray(value) && value.every(isText);
const isRow = (value: unknown): value is CellDto[] =>
  Array.isArray(value) &&
  value.every((cell) => cell === null || isText(cell) || Number.isFinite(cell));

function isReadDocument(value: unknown): value is ReadDocumentDto {
  return (
    isRecord(value) &&
    isText(value.name) &&
    isText(value.unit) &&
    Array.isArray(value.lines) &&
    value.lines.every(isCount) &&
    isTexts(value.parts) &&
    typeof value.cut === "boolean" &&
    Array.isArray(value.tables) &&
    value.tables.every(
      (table) =>
        isRecord(table) &&
        isText(table.name) &&
        isText(table.title) &&
        isTexts(table.columns) &&
        Array.isArray(table.rows) &&
        table.rows.every(isRow) &&
        isCount(table.total),
    )
  );
}

/** `null` = lo leído ya no está. */
export async function readDocument(
  conversationId: string | null,
  id: string,
  document: number,
): Promise<ReadDocumentDto | null> {
  const read: unknown = await invoke("attachment_text", { conversationId, id, document });
  if (read === null) return null;
  if (!isReadDocument(read)) throw new ContractShapeError("attachment");
  return read;
}
