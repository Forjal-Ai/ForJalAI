/**
 * Utilidades de las pruebas de pantallas en inglés (T3b, fase 4a-2).
 *
 * Los textos que compone Rust siguen en español hasta que su bloque de la
 * fase 4b los pasa a códigos (4b-1: el recomendador; 4b-2: los asistentes de
 * Basalt y Strata; quedan en el DTO sus datos —nombres, rutas— y las citas:
 * `evidence` y `source`). Para comprobar que lo que pone el
 * front ya no arrastra español, se quitan del texto visible todos los
 * textos de los DTO de la prueba y se buscan letras del español en el resto.
 */
import type { UiTextDto } from "../../lib/uiText";

/** Texto del backend para los DTO de prueba: código registrado + datos. */
export function ui(code: string, params: UiTextDto["params"] = {}): UiTextDto {
  return { code, params };
}

/** Solo las citas de un DTO: lo único que sigue en español. Hasta la 4b-2,
 *  las cadenas de `evidence` y `source`; desde la 4b-3/4b-4 las fuentes son
 *  textos con código y lo literal son sus datos: los de las fuentes
 *  documentales (`cite.*`) y los datos tal cual (`common.data.literal`:
 *  citas, mensajes del sistema, nombres ficticios de las pruebas). */
export function citations(value: unknown): string[] {
  if (Array.isArray(value)) return value.flatMap(citations);
  if (value === null || typeof value !== "object") return [];
  const record = value as Record<string, unknown>;
  if (typeof record.code === "string" && /^(cite\.|common\.data\.literal$)/.test(record.code)) {
    return Object.values((record.params ?? {}) as Record<string, unknown>).filter(
      (item): item is string => typeof item === "string",
    );
  }
  return Object.entries(record).flatMap(([key, item]) =>
    (key === "evidence" || key === "source") && typeof item === "string" ? [item] : citations(item),
  );
}

/** Todas las cadenas de un DTO de al menos dos letras. */
export function backendTexts(value: unknown): string[] {
  if (typeof value === "string") return value.length >= 2 ? [value] : [];
  if (Array.isArray(value)) return value.flatMap(backendTexts);
  if (value !== null && typeof value === "object") return Object.values(value).flatMap(backendTexts);
  return [];
}

/** Texto visible sin los textos de los DTO dados. */
export function frontText(...dtos: unknown[]): string {
  let text = document.body.textContent ?? "";
  const known = dtos.flatMap(backendTexts).sort((a, b) => b.length - a.length);
  for (const piece of known) text = text.split(piece).join(" ");
  return text;
}

/** Fragmentos con letras del español (para que el fallo diga dónde). */
export function spanishBits(text: string): string[] {
  return [...text.matchAll(/.{0,40}[áéíóúñ¿¡«»].{0,40}/gi)].map((match) => match[0]);
}
