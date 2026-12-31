/**
 * Preparar una imagen antes de adjuntarla (T13): se abre, se endereza, se reduce si es muy
 * grande y se escribe de nuevo. Así llega al motor en un formato que entiende y no se guardan
 * ni la fecha ni el sitio en que se hizo la foto.
 */
import type { I18n } from "../../i18n";
import type { GrayImage } from "../../lib/attachments";

/** Una captura de pantalla completa (1920 × 1080) entra entera. Con la mitad, la letra pequeña
 *  empezaba a leerse mal: 12 aciertos de 13 en vez de 13 (Ornith 9B, 2026-12-27). */
export const MAX_PIXELS = 2_100_000;
/** Por lado, lo que admite Rust (`documents/picture.rs`). */
const MAX_SIDE = 8_192;
/** Para leer sus letras, lo que se mira como mucho (`documents/read/photo.rs`). */
const MAX_LETTERS_SIDE = 2_600;
/** Una foto guardada como PNG pesa muchísimo, y como JPG se ve igual. */
const MAX_PNG_BYTES = 4 * 1024 * 1024;
const JPEG_QUALITY = 0.92;

const PICTURES = new Set([
  "png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "avif", "ico",
  // Estas no las abre la ventana: se dice qué hacer.
  "heic", "heif", "tif", "tiff",
]);

const ending = (name: string): string => name.slice(name.lastIndexOf(".") + 1).toLowerCase();

export const isPicture = ({ name, type }: { name: string; type: string }): boolean =>
  (type.startsWith("image/") && type !== "image/svg+xml") || PICTURES.has(ending(name));

/** Las del iPhone: la ventana no las abre. */
export const isHeic = (name: string): boolean => /^hei[cf]$/.test(ending(name));

/** Una captura pegada se llama siempre «image.png»: con otro nombre se sabe cuál es. */
export function namedPaste(file: File, number: number, { t }: I18n): File {
  if (file.name !== "image.png") return file;
  const name = `${t.files.picture.pasted}${number > 1 ? ` ${number}` : ""}.png`;
  return new File([file], name, { type: file.type });
}

/** Cuánto hay que reducir para no pasar de esos límites; nunca se agranda. */
export function fitScale(
  { width, height }: { width: number; height: number },
  { pixels = Infinity, side }: { pixels?: number; side: number },
): number {
  return Math.min(1, Math.sqrt(pixels / (width * height)), side / Math.max(width, height));
}

export interface Prepared {
  readonly blob: Blob;
  readonly width: number;
  readonly height: number;
}

/** Pinta la imagen ya derecha y reducida. Se rechaza si no se puede abrir. */
async function paint(
  source: Blob,
  limits: { pixels?: number; side: number },
): Promise<{ canvas: OffscreenCanvas; context: OffscreenCanvasRenderingContext2D }> {
  // Una foto hecha de lado lo dice en sus datos: así sale derecha.
  const bitmap = await createImageBitmap(source, { imageOrientation: "from-image" });
  try {
    const scale = fitScale(bitmap, limits);
    const side = (long: number) => Math.max(1, Math.round(long * scale));
    const canvas = new OffscreenCanvas(side(bitmap.width), side(bitmap.height));
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (context === null) throw new Error("sin lienzo");
    // Lo transparente, sobre blanco: si no, el modelo lo ve negro. No es un color de la interfaz.
    context.fillStyle = "white";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    return { canvas, context };
  } finally {
    bitmap.close();
  }
}

/** La imagen, lista para adjuntarla. */
export async function preparePicture(source: Blob): Promise<Prepared> {
  const { canvas } = await paint(source, { pixels: MAX_PIXELS, side: MAX_SIDE });
  const { width, height } = canvas;
  const written = (type: string) => canvas.convertToBlob({ type, quality: JPEG_QUALITY });
  // Una captura tiene que quedar exacta; una foto ya venía comprimida.
  if (!/jpe?g|webp|avif/.test(source.type)) {
    const blob = await written("image/png");
    if (blob.size <= MAX_PNG_BYTES) return { blob, width, height };
  }
  return { blob: await written("image/jpeg"), width, height };
}

/** Sus puntos en grises, para leer lo que tiene escrito. */
export async function grayOf(source: Blob): Promise<GrayImage> {
  const { canvas, context } = await paint(source, { side: MAX_LETTERS_SIDE });
  const { width, height } = canvas;
  const { data } = context.getImageData(0, 0, width, height);
  const gray = new Uint8Array(width * height);
  for (let at = 0; at < gray.length; at += 1) {
    const from = at * 4;
    gray[at] = (data[from]! * 77 + data[from + 1]! * 150 + data[from + 2]! * 29) >> 8;
  }
  return { width, height, gray };
}
