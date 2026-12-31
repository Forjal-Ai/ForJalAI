/**
 * Lo que se dice de una aplicación en una línea (T9, fase 2): qué ve, si sale a Internet
 * y cuántas herramientas puede pedirle el modelo. Lógica pura.
 */
import { ES, type I18n } from "../../i18n";
import { numberFormat } from "../../i18n/format";
import {
  folderName,
  isUsable,
  READY_APPS,
  toolsSize,
  type AppDto,
  type AppFolderDto,
  type AppOrigin,
  type MissingDto,
  type ToolSizesDto,
} from "../../lib/apps";
import { formatSize } from "../workspace/attachments";

/** Un modelo cargado y lo que le cabe. */
export interface Room {
  readonly model: string;
  readonly tokens: number;
}

/** «Contratos, solo leer», «3 carpetas» o «No ve tus archivos». */
export function foldersText(folders: readonly AppFolderDto[], i18n: I18n): string {
  const t = i18n.t.apps;
  const [only] = folders;
  if (only === undefined) return t.seesNothing;
  return folders.length === 1
    ? t.seesOne(folderName(only.path), t.lower[only.access])
    : t.seesMany(folders.length);
}

/** Lo que puede tocar, en dos trozos: sus carpetas e Internet. */
export function reach(app: Pick<AppDto, "caged" | "folders" | "internet">, i18n: I18n) {
  const t = i18n.t.apps;
  return app.caged
    ? {
        files: foldersText(app.folders, i18n),
        internet: app.internet ? t.usesInternet : t.noInternet,
      }
    : { files: t.seesAll, internet: t.canInternet };
}

/** Las que puede pedir el modelo. */
export const chosenTools = (app: AppDto) =>
  app.tools.filter(({ chosen, changed }) => chosen && changed === null);

/** Lo que ocupan en el modelo las de varias aplicaciones, estimado. */
export const sizeOf = (apps: readonly AppDto[]): number =>
  toolsSize(
    apps.filter(isUsable).flatMap(chosenTools),
    null,
  );

/** Cuánto ocupan unas herramientas elegidas, y si es demasiado. En Avanzado, en tokens;
 *  en Sencillo, en parte de lo que le cabe al modelo cargado. */
export function sizeText(
  {
    used,
    sizes,
    room,
    advanced,
  }: { used: number; sizes: ToolSizesDto | null; room: Room | null; advanced: boolean },
  i18n: I18n,
): string | null {
  const t = i18n.t.apps;
  const count = (value: number) =>
    numberFormat(i18n.language, { maximumFractionDigits: 0 }).format(value);
  if (advanced) {
    return sizes !== null && room !== null
      ? t.pickedTokens(count(used), count(room.tokens), room.model)
      : t.pickedAbout(count(used));
  }
  return room === null ? null : t.pickedShare(count(percentOf(used, room)), room.model);
}

/** Un tanto por ciento que nunca dice «0» de algo que ocupa. */
export const percentOf = (used: number, room: Pick<Room, "tokens">): number =>
  Math.max(1, Math.round((used / room.tokens) * 100));

/** Las preparadas se guardan con su nombre en español. Si no se lo han cambiado, se dice
 *  en el idioma de la interfaz. */
export function appName(name: string, i18n: I18n): string {
  const which = READY_APPS.find((one) => ES.t.apps.ready[one].name === name);
  return which === undefined ? name : i18n.t.apps.ready[which].name;
}

/** De dónde sale un paquete: «@upstash/context7-mcp 4.9.19 en npm». */
export function originText(origin: AppOrigin, i18n: I18n): string {
  const t = i18n.t.apps.from;
  return origin.kind === "here" ? t.here : t[origin.kind](`${origin.package} ${origin.version}`);
}

/** Lo que hay que bajar además, dicho con su tamaño. */
export const missingText = (missing: MissingDto, i18n: I18n): string =>
  i18n.t.apps.missing[missing.runtime](formatSize(missing.downloadBytes, i18n.language));
