/**
 * Adjuntos de texto y código del chat (T3 · fase 4). Lógica pura, sin React.
 *
 * - Solo texto, sea cual sea la extensión (así entran `Dockerfile`,
 *   `.env.example` o `.ps1`) y esté escrito como lo escriba Windows
 *   (`decodeText`). Imágenes, PDF y documentos de oficina no van por aquí: los lee
 *   Rust (T13), y donde no puede, en la ventana experimental, se dice.
 * - El contenido viaja como TEXTO dentro del propio mensaje del usuario, con
 *   un formato fijo (`formatMessage`) que el modelo lee como bloques de código
 *   y que `splitMessage` sabe volver a separar para mostrar fichas. La base
 *   guarda el mensaje tal cual: nada nuevo en Rust ni en el esquema.
 * - Límite declarado (`attachmentBudgetChars`): la mitad del contexto del
 *   modelo cargado, estimando 3 caracteres por token, y nunca más de lo que el
 *   backend acepta en un mensaje (32 000 caracteres, `chat.rs`) menos una
 *   reserva para lo que escribe el usuario.
 */

import { ES, type I18n, type Language } from "../../i18n";

/** Máximo de caracteres por mensaje que acepta el backend (`MAX_MESSAGE_CHARS`, `chat.rs`). */
export const MAX_MESSAGE_CHARS = 32_000;
/** Reserva para el texto que escribe el usuario junto a los adjuntos. */
export const TEXT_RESERVE_CHARS = 4_000;
/** Estimación prudente de caracteres por token (código y español). */
export const CHARS_PER_TOKEN_ESTIMATE = 3;
/** Parte del contexto del modelo que pueden ocupar los adjuntos de un mensaje. */
export const ATTACHMENT_CONTEXT_SHARE = 0.5;
/** Un archivo mayor no se llega a leer (protege memoria y tiempo). */
export const MAX_FILE_BYTES = 1024 * 1024;

export interface Attachment {
  readonly id: string;
  readonly name: string;
  /** Tamaño del archivo en disco (bytes), para la ficha. */
  readonly sizeBytes: number;
  /** Texto del archivo (saltos de línea normalizados a `\n`). */
  readonly content: string;
}

export type AttachmentRejectionKind =
  | "unsupportedKind"
  | "binary"
  | "empty"
  | "tooLargeFile"
  | "overBudget"
  | "unreadable";

export interface AttachmentRejection {
  readonly kind: AttachmentRejectionKind;
  readonly name: string;
}

/* ─────────────── Límite ─────────────── */

/**
 * Caracteres que pueden ocupar los adjuntos de un mensaje (contando su
 * formato). Sin contexto conocido, el máximo del backend menos la reserva.
 */
export function attachmentBudgetChars(contextTokens: number | null): number {
  const hard = MAX_MESSAGE_CHARS - TEXT_RESERVE_CHARS;
  if (contextTokens === null || !Number.isFinite(contextTokens) || contextTokens <= 0) {
    return hard;
  }
  const byContext = Math.floor(contextTokens * ATTACHMENT_CONTEXT_SHARE * CHARS_PER_TOKEN_ESTIMATE);
  return Math.max(0, Math.min(hard, byContext));
}

/** Caracteres que ocupan los adjuntos ya formateados (con la cabecera más
 *  larga, la española: el límite no depende del idioma). */
export function attachmentsChars(attachments: readonly Attachment[]): number {
  return attachments.reduce((total, item) => total + formatBlock(item, "es").length + 2, 0);
}

/* ─────────────── Tamaños legibles ─────────────── */

function decimal(value: number, language: Language): string {
  const rounded = Math.round(value * 10) / 10;
  const text = Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
  return language === "es" ? text.replace(".", ",") : text;
}

/** «512 B», «1,5 KB», «2 MB» (base 1024, sin agrupar miles). Coma decimal en
 *  español y punto en inglés (T3b · fase 4a); sin depender del equipo. */
export function formatSize(bytes: number, language: Language = "es"): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${decimal(bytes / 1024, language)} KB`;
  return `${decimal(bytes / (1024 * 1024), language)} MB`;
}

/* ─────────────── Clasificación y lectura ─────────────── */

const UNSUPPORTED_EXTENSIONS = new Set([
  "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "heic",
  "pdf", "doc", "docx", "odt", "rtf", "xls", "xlsx", "ods", "ppt", "pptx", "odp",
]);

function extensionOf(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot <= 0 ? "" : name.slice(dot + 1).toLowerCase();
}

/** Imágenes, PDF y documentos de oficina: no son texto. */
export function isUnsupportedKind(name: string, mimeType: string): boolean {
  if (mimeType.startsWith("image/") && mimeType !== "image/svg+xml") return true;
  return UNSUPPORTED_EXTENSIONS.has(extensionOf(name));
}

/** Caracteres de control que un texto no lleva. */
const isOdd = (byte: number): boolean =>
  (byte >= 0x01 && byte <= 0x08) || (byte >= 0x0e && byte <= 0x1a) || (byte >= 0x1c && byte <= 0x1f);

/** Los mismos criterios que Programar (`projects/text.rs`). */
function decodeBytes(bytes: Uint8Array): string | null {
  // Quita la marca del principio, si la hay.
  const as = (label: string): string | null => {
    try {
      return new TextDecoder(label, { fatal: true }).decode(bytes);
    } catch {
      return null;
    }
  };
  if (bytes[0] === 0xff && bytes[1] === 0xfe) return as("utf-16le");
  if (bytes[0] === 0xfe && bytes[1] === 0xff) return as("utf-16be");
  const marked = bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf;
  const utf8 = as("utf-8");
  if (utf8 !== null || marked) return utf8;
  // Ni UTF-8 ni texto: los controles delatan a un binario sin ceros.
  const odd = bytes.reduce((count, byte) => (isOdd(byte) ? count + 1 : count), 0);
  return odd * 100 > bytes.length ? null : as("windows-1252");
}

/**
 * Texto del archivo o `null` si es binario. Además de UTF-8, lee lo que
 * guardan otros programas de Windows: UTF-16 con su marca (el «Unicode» del
 * Bloc de notas) y «ANSI» (un CSV de Excel). Los saltos de línea quedan en `\n`.
 */
export function decodeText(bytes: Uint8Array): string | null {
  const text = decodeBytes(bytes);
  if (text === null || text.includes("\0")) return null;
  return text.replace(/\r\n?/g, "\n");
}

/** Nombre seguro para la cabecera del bloque: una línea, sin controles. */
export function cleanName(name: string): string {
  const flat = name.replace(/[\u0000-\u001f\u007f]+/g, " ").trim();
  return flat === "" ? "archivo" : flat.slice(0, 200);
}

export interface FileLike {
  readonly name: string;
  readonly size: number;
  readonly type: string;
  arrayBuffer(): Promise<ArrayBuffer>;
}

/**
 * Lee y valida un archivo frente a lo ya adjunto. Devuelve el adjunto o el
 * motivo del rechazo; nunca lanza.
 */
export async function readAttachment(
  file: FileLike,
  current: readonly Attachment[],
  budgetChars: number,
  makeId: () => string,
): Promise<Attachment | AttachmentRejection> {
  const name = cleanName(file.name);
  if (isUnsupportedKind(file.name, file.type)) return { kind: "unsupportedKind", name };
  if (file.size > MAX_FILE_BYTES) return { kind: "tooLargeFile", name };
  let bytes: Uint8Array;
  try {
    bytes = new Uint8Array(await file.arrayBuffer());
  } catch {
    return { kind: "unreadable", name };
  }
  const content = decodeText(bytes);
  if (content === null) return { kind: "binary", name };
  if (content.trim() === "") return { kind: "empty", name };
  const attachment: Attachment = { id: makeId(), name, sizeBytes: file.size, content };
  if (attachmentsChars([...current, attachment]) > budgetChars) {
    return { kind: "overBudget", name };
  }
  return attachment;
}

export function isRejection(value: Attachment | AttachmentRejection): value is AttachmentRejection {
  return "kind" in value;
}

/** Frase llana del rechazo (sin jerga). */
export function rejectionMessage(
  rejection: AttachmentRejection,
  budgetChars: number,
  i18n: I18n = ES,
): string {
  const t = i18n.t.chat.rejected;
  const name = rejection.name;
  switch (rejection.kind) {
    case "unsupportedKind":
      return t.unsupportedKind(name);
    case "binary":
      return t.binary(name);
    case "empty":
      return t.empty(name);
    case "tooLargeFile":
      return t.tooLargeFile(name, formatSize(MAX_FILE_BYTES, i18n.language));
    case "overBudget":
      return t.overBudget(name, formatSize(budgetChars, i18n.language));
    case "unreadable":
      return t.unreadable(name);
  }
}

/* ─────────────── Formato del mensaje ─────────────── */

/** Cabecera de cada adjunto: los mensajes NUEVOS la llevan en el idioma de la
 *  interfaz (T3b 4b-2). Al separar un mensaje se reconocen siempre todas: los
 *  guardados no se tocan y se leen igual al cambiar de idioma. */
const HEADER_PREFIX: Readonly<Record<Language, string>> = {
  es: "Archivo adjunto: ",
  en: "Attached file: ",
};

/** Nombre del adjunto si la línea es una cabecera (en cualquier idioma). */
function headerName(line: string): string | null {
  const prefix = Object.values(HEADER_PREFIX).find((candidate) => line.startsWith(candidate));
  return prefix === undefined ? null : line.slice(prefix.length);
}

const LANGUAGE_BY_EXTENSION: Readonly<Record<string, string>> = {
  ts: "ts", tsx: "tsx", js: "js", jsx: "jsx", mjs: "js", cjs: "js",
  py: "python", rs: "rust", go: "go", java: "java", kt: "kotlin", c: "c", h: "c",
  cpp: "cpp", hpp: "cpp", cc: "cpp", cs: "csharp", rb: "ruby", php: "php",
  swift: "swift", sh: "bash", bash: "bash", ps1: "powershell", bat: "bat",
  sql: "sql", html: "html", htm: "html", css: "css", scss: "scss", xml: "xml",
  json: "json", yaml: "yaml", yml: "yaml", toml: "toml", ini: "ini",
  md: "markdown", csv: "csv", tsv: "tsv", txt: "text", log: "text",
};

/** Valla de código más larga que cualquier racha de comillas del contenido. */
function fenceFor(content: string): string {
  let longest = 0;
  for (const run of content.match(/`+/g) ?? []) longest = Math.max(longest, run.length);
  return "`".repeat(Math.max(3, longest + 1));
}

function formatBlock(attachment: Attachment, language: Language): string {
  const fence = fenceFor(attachment.content);
  const codeLanguage = LANGUAGE_BY_EXTENSION[extensionOf(attachment.name)] ?? "";
  const body = attachment.content.endsWith("\n")
    ? attachment.content.slice(0, -1)
    : attachment.content;
  return `${HEADER_PREFIX[language]}${attachment.name}\n${fence}${codeLanguage}\n${body}\n${fence}`;
}

/** Texto del mensaje que viaja al modelo y se guarda: lo escrito y, detrás, cada adjunto. */
export function formatMessage(
  text: string,
  attachments: readonly Attachment[],
  language: Language = "es",
): string {
  const parts = text === "" ? [] : [text];
  for (const attachment of attachments) parts.push(formatBlock(attachment, language));
  return parts.join("\n\n");
}

export interface SentAttachment {
  readonly name: string;
  readonly content: string;
}

export interface SplitMessage {
  readonly text: string;
  readonly attachments: readonly SentAttachment[];
}

/** Lee bloques desde `start`; `null` si el resto no son exactamente bloques bien formados. */
function parseBlocks(lines: readonly string[], start: number): SentAttachment[] | null {
  const blocks: SentAttachment[] = [];
  let index = start;
  while (index < lines.length) {
    const name = headerName(lines[index]!);
    if (name === null || name === "") return null;
    const open = /^(`{3,})[^`\s]*$/.exec(lines[index + 1] ?? "");
    if (open === null) return null;
    const fence = open[1]!;
    const close = lines.indexOf(fence, index + 2);
    if (close === -1) return null;
    blocks.push({
      name,
      content: lines.slice(index + 2, close).join("\n"),
    });
    index = close + 1;
    if (index === lines.length) return blocks;
    if (lines[index] !== "") return null;
    index += 1;
  }
  return null;
}

/**
 * Separa lo escrito de los adjuntos de un mensaje guardado. Solo reconoce el
 * formato de `formatMessage` cuando ocupa TODO el final del mensaje; si no,
 * el mensaje entero es texto (nunca se pierde nada).
 */
export function splitMessage(content: string): SplitMessage {
  const lines = content.split("\n");
  for (let index = 0; index < lines.length; index += 1) {
    if (headerName(lines[index]!) === null) continue;
    if (index > 0 && lines[index - 1] !== "") continue;
    const blocks = parseBlocks(lines, index);
    if (blocks !== null) {
      return { text: lines.slice(0, Math.max(0, index - 1)).join("\n"), attachments: blocks };
    }
  }
  return { text: content, attachments: [] };
}

/* ─────────────── Soltar archivos fuera del chat ─────────────── */

/**
 * Evita que soltar un archivo fuera de una zona que lo acepte haga que la
 * ventana navegue hasta él (comportamiento por defecto del navegador cuando
 * el arrastre lo gestiona el WebView). Solo actúa si nadie lo gestionó antes.
 * Devuelve la función que lo retira.
 */
export function installFileDropGuard(target: Pick<Window, "addEventListener" | "removeEventListener">): () => void {
  const onDragOver = (event: DragEvent) => {
    if (event.defaultPrevented) return;
    event.preventDefault();
    if (event.dataTransfer !== null) event.dataTransfer.dropEffect = "none";
  };
  const onDrop = (event: DragEvent) => {
    if (event.defaultPrevented) return;
    event.preventDefault();
  };
  target.addEventListener("dragover", onDragOver);
  target.addEventListener("drop", onDrop);
  return () => {
    target.removeEventListener("dragover", onDragOver);
    target.removeEventListener("drop", onDrop);
  };
}
