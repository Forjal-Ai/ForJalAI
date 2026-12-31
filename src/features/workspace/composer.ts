/**
 * Lógica pura del cuadro de escritura (T3, fase 3): altura que crece con el
 * texto, chip con el motor y el modelo, y aviso llano cuando no hay motor.
 *
 * Todo se deriva de fuentes que el chat ya lee (vista del motor y servicio
 * gestionado): ninguna consulta nueva al backend y nada se adivina. Sin
 * motor reconocible o sin modelo resuelto, el chip no los nombra.
 */

import { MANAGED_ENGINE_LABEL, type ManagedEngineKindDto } from "../../lib/supervisor";
import type { WorkspaceEngineStatus } from "./engine-state";
import { ES, type I18n } from "../../i18n";

/* ─────────────── Altura del campo ─────────────── */

/** Alto mínimo del campo (px): dos líneas cómodas. */
export const COMPOSER_MIN_HEIGHT_PX = 56;
/** Fracción del alto de la ventana a partir de la cual el campo desplaza. */
export const COMPOSER_MAX_VIEWPORT_FRACTION = 0.4;

/** Alto máximo del campo para una ventana dada (nunca menor que el mínimo). */
export function composerMaxHeight(viewportHeight: number): number {
  return Math.max(COMPOSER_MIN_HEIGHT_PX, Math.floor(viewportHeight * COMPOSER_MAX_VIEWPORT_FRACTION));
}

/**
 * Alto del campo para su contenido: crece con el texto entre el mínimo y el
 * máximo; pasado el máximo, el propio campo desplaza (`overflow: auto`).
 */
export function composerHeight(
  contentHeight: number,
  maxHeight: number,
  minHeight = COMPOSER_MIN_HEIGHT_PX,
): { height: number; scrolls: boolean } {
  const height = Math.min(Math.max(contentHeight, minHeight), Math.max(maxHeight, minHeight));
  return { height, scrolls: contentHeight > height };
}

/* ─────────────── Chip de motor y modelo ─────────────── */

export interface EngineChipInput {
  /** Motor de la ejecución gestionada (`null` = no reconocible). */
  readonly engineKind: ManagedEngineKindDto | null;
  /** Ventana experimental: su motor es el de pruebas local. */
  readonly experimental: boolean;
  /** Id del modelo verificado por el motor (`null` = sin modelo resuelto). */
  readonly modelId: string | null;
}

export interface EngineChip {
  readonly engineName: string | null;
  readonly modelName: string | null;
}

export function deriveEngineChip(input: EngineChipInput, i18n: I18n = ES): EngineChip {
  const engineName = input.experimental
    ? i18n.t.chat.testEngine
    : input.engineKind === null
      ? null
      : MANAGED_ENGINE_LABEL[input.engineKind];
  return { engineName, modelName: input.modelId };
}

/* ─────────────── Aviso sin motor ─────────────── */

export type EngineNoticeAction = "start" | "engine";

export interface EngineNotice {
  readonly text: string;
  /** Accesos a «Empezar» (`start`) y a «Tu motor» (`engine`). */
  readonly actions: readonly EngineNoticeAction[];
}

/**
 * Aviso llano junto al campo cuando el chat no puede usarse por el motor.
 * `null` mientras se consulta, mientras arranca o carga (eso ya lo dice el
 * chip) y cuando está listo. En la ventana experimental no hay accesos (sus
 * páginas no existen allí).
 */
export function deriveEngineNotice(
  status: WorkspaceEngineStatus,
  experimental: boolean,
  i18n: I18n = ES,
): EngineNotice | null {
  if (experimental) return null;
  const t = i18n.t.chat;
  switch (status) {
    case "noEngine":
    case "externalOnly":
      return {
        text: t.noticeNoEngine,
        actions: ["start", "engine"],
      };
    case "unreachable":
    case "error":
      return {
        text: t.noticeUnreachable,
        actions: ["engine"],
      };
    case "unsupported":
      return { text: t.noticeDesktopOnly, actions: [] };
    default:
      return null;
  }
}
