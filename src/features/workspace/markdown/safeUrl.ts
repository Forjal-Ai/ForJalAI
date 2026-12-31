/**
 * Filtro de URLs del contenido del modelo (T3, fase 1).
 *
 * Solo se aceptan `http:` y `https:` con host. La URL se ANALIZA con `URL`
 * (no se compara un prefijo de texto): el analizador quita tabuladores y
 * saltos incrustados y normaliza mayúsculas, así que `java\tscript:`,
 * `JaVaScRiPt:` o `data:` acaban con su protocolo real y se rechazan.
 * Las relativas (sin base) no se pueden analizar y también se rechazan.
 *
 * Aunque la URL pase el filtro, la interfaz NUNCA la convierte en un enlace
 * navegable (ver `SafeLink`): pulsar un `<a href>` navegaría la ventana
 * principal fuera de la app y el vigilante de carga de página invalidaría la
 * sesión protegida (T0.I6-B).
 */

/** URL `http(s)` normalizada, o `null` si no es segura de mostrar/copiar. */
export function safeHttpUrl(raw: string | null | undefined): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (trimmed === "") return null;
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  if (url.hostname === "") return null;
  return url.href;
}

/** Host visible de una URL ya filtrada por `safeHttpUrl`. */
export function urlHost(safeUrl: string): string {
  return new URL(safeUrl).host;
}
