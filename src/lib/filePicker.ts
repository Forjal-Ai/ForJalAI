/**
 * Selección gráfica de rutas (Fase 2.1E.1A; endurecida en 2.1E.2B).
 *
 * Usa el diálogo nativo de Windows del plugin oficial de Tauri
 * (`tauri-plugin-dialog`, permiso mínimo `dialog:allow-open`). El diálogo lo
 * pinta el sistema operativo y no concede al webview acceso de lectura al
 * sistema de archivos: la UI solo recibe la ruta que el usuario eligió.
 *
 * BUG-001: sin `defaultPath` el diálogo de Windows abre en «Ubicaciones
 * recientes», donde el filtro `*.exe` no muestra nada y el usuario Interpreta
 * que el binario «no aparece». Además, si un único filtro no casa con la vista
 * del diálogo, el usuario queda sin salida. Correcciones:
 * - El diálogo abre en la carpeta del valor actual del campo (si lo hay).
 * - Se añade siempre un filtro «Todos los archivos» como respaldo, de modo
 *   que el archivo buscado pueda elegirse en cualquier vista del diálogo.
 *
 * Contrato: `pickPath` resuelve a `null` si el usuario cancela o cierra el
 * diálogo, y a la ruta elegida en caso contrario. El llamador no debe tocar
 * el valor anterior cuando el resultado es `null`. Los fallos del plugin
 * viajan como rechazo (el diálogo nativo no distingue error de cancelación).
 */

import { open } from "@tauri-apps/plugin-dialog";
import { isTauriRuntime } from "./engine";
import { ES, type I18n } from "../i18n";

/** Tipo de archivo que se va a elegir; determina el filtro nativo. */
export type PathPickerKind =
  | "engineExe"
  | "basaltModel"
  | "python"
  | "strataFolder"
  | "strataConfig"
  | "llamaExe"
  | "ggufModel";

interface PickerSpec {
  readonly title: string;
  readonly name: string;
  /** `null` = se elige una carpeta, no un archivo. */
  readonly extensions: readonly string[] | null;
}

/** Filtros y títulos por tipo (extensiones sin punto, formato del plugin);
 *  los títulos, en el idioma dado (T3b, fase 4a-2). */
function pickerSpecs(i18n: I18n): Record<PathPickerKind, PickerSpec> {
  const t = i18n.t.guided.picker;
  return {
    engineExe: { title: t.engineExeTitle, name: t.engineExeName, extensions: ["exe"] },
    basaltModel: { title: t.basaltModelTitle, name: t.basaltModelName, extensions: ["basalt"] },
    python: { title: t.pythonTitle, name: t.pythonName, extensions: ["exe"] },
    strataFolder: { title: t.strataFolderTitle, name: "", extensions: null },
    strataConfig: { title: t.strataConfigTitle, name: t.strataConfigName, extensions: ["json"] },
    llamaExe: { title: t.llamaExeTitle, name: t.llamaExeName, extensions: ["exe"] },
    ggufModel: { title: t.ggufModelTitle, name: t.ggufModelName, extensions: ["gguf"] },
  };
}

/** El selector solo existe en la app de escritorio (necesita el plugin). */
export function filePickerSupported(): boolean {
  return isTauriRuntime();
}

/**
 * Carpeta o ruta inicial para el diálogo, derivada del valor actual del campo.
 * El plugin acepta una ruta de archivo completa (abre en su carpeta con el
 * nombre preseleccionado) o de directorio. Un valor vacío o solo espacios
 * devuelve `undefined` (el diálogo decide su ubicación por defecto).
 */
export function initialPathFor(currentValue: string | undefined): string | undefined {
  const trimmed = currentValue?.trim();
  return trimmed && trimmed.length > 0 ? trimmed : undefined;
}

/**
 * Abre el diálogo nativo y devuelve la ruta elegida, o `null` si se cancela.
 * Nunca lanza para cancelaciones; los fallos del diálogo viajan como rechazo.
 * `currentValue` (el valor actual del campo) solo se usa como punto de partida.
 */
export async function pickPath(
  kind: PathPickerKind,
  currentValue?: string,
  i18n: I18n = ES,
): Promise<string | null> {
  const spec = pickerSpecs(i18n)[kind];
  const selection = await open({
    multiple: false,
    directory: spec.extensions === null,
    title: spec.title,
    defaultPath: initialPathFor(currentValue),
    filters: spec.extensions === null ? undefined : [
      { name: spec.name, extensions: [...spec.extensions] },
      // Respaldo (BUG-001): si el filtro específico no muestra lo buscado en
      // la vista actual del diálogo, el usuario siempre puede elegir el
      // archivo con «Todos los archivos». La validación posterior de la ruta
      // (paths_check) sigue avisando del tipo inesperado.
      { name: i18n.t.guided.picker.allFiles, extensions: ["*"] },
    ],
  });
  // El plugin devuelve string | string[] según `multiple`; con false es
  // string | null. Se normaliza por seguridad tipada, sin `any`.
  if (selection === null) return null;
  if (Array.isArray(selection)) {
    const first = selection[0];
    return typeof first === "string" && first.trim() !== "" ? first : null;
  }
  return selection.trim() === "" ? null : selection;
}

/**
 * Selección múltiple de carpetas donde buscar archivos de modelo (T1.6): el
 * mismo diálogo seguro y permiso mínimo (`dialog:allow-open`), en modo
 * directorio: el webview solo recibe la ruta elegida. El backend valida cada ruta (absoluta, no
 * de red, acotada) antes de escanearla y nunca desciende por puntos de
 * reanálisis.
 *
 * Devuelve la lista de carpetas elegidas (`[]` si el diálogo confirmó sin
 * selección) o `null` si se cancela. Los fallos del plugin viajan como rechazo.
 */
export async function pickModelDirectories(i18n: I18n = ES): Promise<string[] | null> {
  const selection = await open({
    multiple: true,
    directory: true,
    title: i18n.t.guided.picker.modelDirsTitle,
  });
  if (selection === null) return null;
  const list = Array.isArray(selection) ? selection : [selection];
  return list.filter(
    (path): path is string => typeof path === "string" && path.trim() !== "",
  );
}
