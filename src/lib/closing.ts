/**
 * Por qué se cerró ForJalAI la vez anterior, si fue por un fallo, y volver a abrirla (T16).
 * Espejo de `src-tauri/src/closing.rs`.
 */
import { invoke } from "@tauri-apps/api/core";
import { isNullableUiText, isUiText, type UiTextDto } from "./uiText";

export interface ClosingDto {
  atMs: number;
  reason: UiTextDto;
  /** Avanzado: qué y dónde. */
  detail: UiTextDto | null;
}

export function isClosing(value: unknown): value is ClosingDto {
  if (typeof value !== "object" || value === null) return false;
  const { atMs, reason, detail } = value as Partial<ClosingDto>;
  return (
    typeof atMs === "number" &&
    Number.isFinite(atMs) &&
    isUiText(reason) &&
    isNullableUiText(detail)
  );
}

/** `null` = se cerró bien, o no se sabe. */
export async function closingLast(): Promise<ClosingDto | null> {
  const last = await invoke("closing_last");
  return isClosing(last) ? last : null;
}

/** Apunta que ha fallado lo que se ve en la ventana. */
export const closingScreenFailed = (message: string): Promise<void> =>
  invoke("closing_screen_failed", { message });

/** Cierra ForJalAI y la vuelve a abrir. El motor se para con ella. */
export const appReopen = (): Promise<void> => invoke("app_reopen");
