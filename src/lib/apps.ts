/**
 * Aplicaciones de este equipo que un modelo puede usar (T9, fase 2; espejo de
 * `protected/apps.rs`). La interfaz manda el texto que pega el usuario y, a partir de
 * ahí, solo nombra una aplicación por su identificador: quien lee, pregunta, instala y
 * arranca es Rust. Las carpetas salen de una ventana de Windows; las claves entran y no
 * vuelven.
 */
import { invoke } from "@tauri-apps/api/core";
import type { I18n, Language } from "../i18n";
import { isHunk, type HunkDto } from "./changes";
import { ContractShapeError } from "./contractError";
import { isNullableUiText, type UiTextDto } from "./uiText";

/** Lo que puede hacer con una carpeta. */
export type FolderAccess = "read" | "change";
export interface AppFolderDto {
  path: string;
  access: FolderAccess;
}

export type AppOrigin =
  | { kind: "npm" | "pyPi"; package: string; version: string }
  /** Ya estaba en el equipo: no se instaló, ni se borra al quitarla. */
  | { kind: "here" };

/** Las que ForJalAI ofrece ya preparadas. */
export const READY_APPS = ["documents", "internet", "context7"] as const;
export type ReadyApp = (typeof READY_APPS)[number];

export type AppState =
  | "installing"
  /** No se acabó de instalar. */
  | "unfinished"
  /** Falta confirmarla, o ha cambiado algo desde que se confirmó. */
  | "unconfirmed"
  /** Una herramienta elegida ya no es la que se miró. */
  | "changed"
  /** Todavía no se le ha elegido ninguna. */
  | "noTools"
  | "ready";

/** Qué se está bajando: Node o lo que instala las de Python, la aplicación, o lo hacen
 *  npm o uv, que no dicen cuánto falta. */
export type InstallStage = "runtime" | "package" | "installing";

export interface AppVariableDto {
  name: string;
  /** Ya tiene un valor. Cuál, no se dice. */
  filled: boolean;
}

export interface AppToolDto {
  name: string;
  /** Lo que dice de sí misma, escrito por su autor. */
  about: string;
  /** Los datos que pide, como los lee el modelo; vacío si no pide ninguno. */
  inputs: string;
  saysReadOnly: boolean;
  /** El modelo la puede pedir. */
  chosen: boolean;
  /** Viene recomendada. */
  suggested: boolean;
  /** Lo que ocupa, estimado. */
  tokens: number;
  /** No es como cuando se miró. */
  changed: { gone: boolean; hunks: HunkDto[] } | null;
}

export interface AppDto {
  id: string;
  name: string;
  ready: ReadyApp | null;
  origin: AppOrigin;
  state: AppState;
  /** Por qué no se puede usar ahora. */
  problem: UiTextDto | null;
  installing: { stage: InstallStage; received: number; total: number } | null;
  caged: boolean;
  internet: boolean;
  folders: AppFolderDto[];
  needsFolder: boolean;
  args: string[];
  variables: AppVariableDto[];
  tools: AppToolDto[];
  /** La huella de lo que se enseña de sus herramientas: es lo que se acepta. */
  toolsSeen: string;
  /** Lo que ocupa en el disco. */
  bytes: number;
  /** En marcha, y la memoria que usa. */
  ramBytes: number | null;
  conversations: number;
  projects: number;
}

/** Lo que además habría que bajar, porque el equipo no lo tiene. */
export interface MissingDto {
  runtime: "node" | "python";
  downloadBytes: number;
}

export interface ReadyAppDto {
  which: ReadyApp;
  origin: AppOrigin;
  publisher: string;
  licence: string;
  diskBytes: number;
  internet: boolean;
  needsFolder: boolean;
  missing: MissingDto | null;
}

export interface AppsDto {
  /** El interruptor general. */
  on: boolean;
  apps: AppDto[];
  /** Las preparadas que aún no se han añadido. */
  ready: ReadyAppDto[];
}

/** Una de las que hay en un texto pegado. */
export interface FoundAppDto {
  name: string;
  problem: UiTextDto | null;
  /** Su sitio, para añadirla; `null` si no vale. */
  index: number | null;
  kind: "npm" | "pyPi" | "program" | null;
  /** El paquete, o el programa. */
  what: string;
  /** `blank`: su autor dejó un hueco por rellenar. */
  args: { text: string; blank: boolean }[];
  variables: AppVariableDto[];
}

/** Lo que dice su página de un paquete, antes de instalarlo. */
export interface AboutAppDto {
  version: string | null;
  publisher: string | null;
  licence: string | null;
  /** Su autor pide que no se use más. */
  retired: boolean;
  /** La ruta del programa, si ya está en el equipo. */
  path: string | null;
  missing: MissingDto | null;
}

export type AddAppInput =
  | { kind: "ready"; which: ReadyApp }
  | {
      kind: "found";
      index: number;
      name: string;
      args: readonly string[];
      /** Las claves que se han escrito; las demás, las del texto. */
      values: Readonly<Record<string, string>>;
    };

/** Lo que cambia de sus ajustes; lo que no viene se queda como está. */
export interface AppChange {
  name?: string;
  caged?: boolean;
  internet?: boolean;
  args?: readonly string[];
  variables?: readonly string[];
}

/** Lo que ocupa cada herramienta, contado por el motor en marcha. */
export interface ToolSizesDto {
  tokens: Record<string, number>;
  /** Lo que ocupa que haya alguna, sea cual sea: está contado en cada una. */
  shared: number;
}

/** Lo que se pregunta antes de una llamada (espejo de `apps/turn.rs`). */
export interface PermissionDto {
  /** El número de la llamada: con él se contesta. */
  id: string;
  /** `app`, usar una aplicación; `run`, ejecutar algo del proyecto (T10, fase 1);
   *  `install`, instalar paquetes en él (fase 2). */
  kind: "app" | "run" | "install";
  app: string;
  name: string;
  tool: string;
  /** Todo lo que se le va a enviar. */
  arguments: Record<string, unknown>;
  /** Se puede permitir para toda la conversación, o para el proyecto si es de ejecutar. */
  canLast: boolean;
  caged: boolean;
  /** Lo que se le envía puede salir del equipo. */
  canSend: boolean;
  folders: AppFolderDto[];
  /** La conversación ya ha leído algo del usuario o de fuera. */
  hasRead: boolean;
}
export type PermitReply = "once" | "conversation" | "no";

/** Lo que una pregunta dice de las aplicaciones. */
export interface TurnAppsDto {
  /** Las que se encendieron antes de que existiera la conversación. */
  switchOn: readonly string[];
  /** La que ha elegido el usuario para esta pregunta. */
  call: string | null;
}

/* ─────────────── Lo que llega se comprueba ─────────────── */

type Shape = Record<string, unknown>;
const isRecord = (value: unknown): value is Shape =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const texts = (value: Shape, keys: readonly string[]): boolean =>
  keys.every((key) => typeof value[key] === "string");
const flags = (value: Shape, keys: readonly string[]): boolean =>
  keys.every((key) => typeof value[key] === "boolean");
const isCount = (value: unknown): boolean => Number.isInteger(value) && (value as number) >= 0;
const counts = (value: Shape, keys: readonly string[]): boolean =>
  keys.every((key) => isCount(value[key]));
const isNullableText = (value: unknown): boolean => value === null || typeof value === "string";
const all = (value: unknown, valid: (item: unknown) => boolean): boolean =>
  Array.isArray(value) && value.every(valid);
const oneOf = (values: readonly unknown[]) => (value: unknown) => values.includes(value);

const isText = (value: unknown): boolean => typeof value === "string";
const isFolder = (value: unknown): boolean =>
  isRecord(value) && texts(value, ["path"]) && oneOf(["read", "change"])(value.access);
const isVariable = (value: unknown): boolean =>
  isRecord(value) && texts(value, ["name"]) && flags(value, ["filled"]);
const isMissing = (value: unknown): boolean =>
  value === null ||
  (isRecord(value) &&
    oneOf(["node", "python"])(value.runtime) &&
    counts(value, ["downloadBytes"]));
const isOrigin = (value: unknown): boolean =>
  isRecord(value) &&
  (value.kind === "here" ||
    (oneOf(["npm", "pyPi"])(value.kind) && texts(value, ["package", "version"])));
const isReadyApp = oneOf(READY_APPS);
const isTool = (value: unknown): boolean =>
  isRecord(value) &&
  texts(value, ["name", "about", "inputs"]) &&
  flags(value, ["saysReadOnly", "chosen", "suggested"]) &&
  counts(value, ["tokens"]) &&
  (value.changed === null ||
    (isRecord(value.changed) &&
      flags(value.changed, ["gone"]) &&
      all(value.changed.hunks, isHunk)));
const STATES = ["installing", "unfinished", "unconfirmed", "changed", "noTools", "ready"];
const STAGES = ["runtime", "package", "installing"];

const isApp = (value: unknown): boolean =>
  isRecord(value) &&
  texts(value, ["id", "name", "toolsSeen"]) &&
  (value.ready === null || isReadyApp(value.ready)) &&
  isOrigin(value.origin) &&
  oneOf(STATES)(value.state) &&
  isNullableUiText(value.problem) &&
  (value.installing === null ||
    (isRecord(value.installing) &&
      oneOf(STAGES)(value.installing.stage) &&
      counts(value.installing, ["received", "total"]))) &&
  flags(value, ["caged", "internet", "needsFolder"]) &&
  all(value.folders, isFolder) &&
  all(value.args, isText) &&
  all(value.variables, isVariable) &&
  all(value.tools, isTool) &&
  counts(value, ["bytes", "conversations", "projects"]) &&
  (value.ramBytes === null || isCount(value.ramBytes));

const isReady = (value: unknown): boolean =>
  isRecord(value) &&
  isReadyApp(value.which) &&
  isOrigin(value.origin) &&
  texts(value, ["publisher", "licence"]) &&
  counts(value, ["diskBytes"]) &&
  flags(value, ["internet", "needsFolder"]) &&
  isMissing(value.missing);

export const isApps = (value: unknown): value is AppsDto =>
  isRecord(value) && flags(value, ["on"]) && all(value.apps, isApp) && all(value.ready, isReady);

const isFound = (value: unknown): boolean =>
  isRecord(value) &&
  texts(value, ["name", "what"]) &&
  isNullableUiText(value.problem) &&
  (value.index === null || isCount(value.index)) &&
  (value.kind === null || oneOf(["npm", "pyPi", "program"])(value.kind)) &&
  all(
    value.args,
    (arg) => isRecord(arg) && texts(arg, ["text"]) && flags(arg, ["blank"]),
  ) &&
  all(value.variables, isVariable);
const isFoundList = (value: unknown): value is FoundAppDto[] => all(value, isFound);

const isAbout = (value: unknown): value is AboutAppDto =>
  isRecord(value) &&
  [value.version, value.publisher, value.licence, value.path].every(isNullableText) &&
  flags(value, ["retired"]) &&
  isMissing(value.missing);

const isAdded = (value: unknown): value is { id: string; apps: AppsDto } =>
  isRecord(value) && texts(value, ["id"]) && isApps(value.apps);

const isSizes = (value: unknown): value is ToolSizesDto | null =>
  value === null ||
  (isRecord(value) &&
    counts(value, ["shared"]) &&
    isRecord(value.tokens) &&
    Object.values(value.tokens).every(isCount));

const isTexts = (value: unknown): value is string[] => all(value, isText);
const isMaybeApps = (value: unknown): value is AppsDto | null => value === null || isApps(value);
/** Una orden que no devuelve nada. */
const isNothing = (value: unknown): value is null | undefined => value == null;

export const isPermission = (value: unknown): value is PermissionDto =>
  isRecord(value) &&
  texts(value, ["id", "app", "name", "tool"]) &&
  oneOf(["app", "run", "install"])(value.kind) &&
  isRecord(value.arguments) &&
  flags(value, ["canLast", "caged", "canSend", "hasRead"]) &&
  all(value.folders, isFolder);

/* ─────────────── Órdenes ─────────────── */

async function call<T>(
  command: string,
  args: Record<string, unknown>,
  valid: (value: unknown) => value is T,
): Promise<T> {
  const answer: unknown = await invoke(command, args);
  if (!valid(answer)) throw new ContractShapeError("app");
  return answer;
}

export const appsList = (): Promise<AppsDto> => call("apps_list", {}, isApps);
/** Apagado, se cierran todas y no arranca ninguna. */
export const appsSwitchAll = (on: boolean): Promise<AppsDto> =>
  call("apps_switch_all", { on }, isApps);

/** Lee lo que se ha pegado. No añade ni arranca nada. */
export const appRead = (text: string): Promise<FoundAppDto[]> =>
  call("app_read", { text }, isFoundList);
export interface HandWritten {
  name: string;
  program: string;
  args: readonly string[];
  variables: readonly string[];
}
export const appWrite = (input: HandWritten): Promise<FoundAppDto[]> =>
  call("app_write", { ...input }, isFoundList);
/** Qué dice su página oficial de una de las encontradas. */
export const appAbout = (index: number): Promise<AboutAppDto> =>
  call("app_about", { index }, isAbout);
/** La añade y, si hace falta, empieza a instalarla: cómo va, en `appsList`. */
export const appAdd = (input: AddAppInput): Promise<{ id: string; apps: AppsDto }> =>
  call("app_add", { input }, isAdded);
export const appInstall = (id: string): Promise<AppsDto> => call("app_install", { id }, isApps);
export const appInstallCancel = (id: string): Promise<void> =>
  call("app_install_cancel", { id }, isNothing).then(() => undefined);

export const appChange = (id: string, change: AppChange): Promise<AppsDto> =>
  call("app_change", { id, change }, isApps);
/** Guarda una clave, o la quita. No se puede volver a leer. */
export const appKey = (id: string, name: string, value: string | null): Promise<AppsDto> =>
  call("app_key", { id, name, value }, isApps);
/** `null` = se cerró la ventana sin elegir. */
export const appFolderAdd = (
  id: string,
  access: FolderAccess,
  i18n: I18n,
): Promise<AppsDto | null> =>
  call("app_folder_add", { id, access, dialogTitle: i18n.t.apps.folderDialog }, isMaybeApps);
export const appFolderSet = (
  id: string,
  path: string,
  access: FolderAccess | null,
): Promise<AppsDto> => call("app_folder_set", { id, path, access }, isApps);

/** La arranca y mira qué sabe hacer. Si hay algo que confirmar, sale antes la ventana de
 *  Windows; `null` = se ha dicho que no. */
export const appOpen = (id: string, language: Language): Promise<AppsDto | null> =>
  call("app_open", { id, language }, isMaybeApps);
export const appStop = (id: string): Promise<AppsDto> => call("app_stop", { id }, isApps);
/** `seen`: la huella de lo que se tenía delante al elegir. */
export const appChoose = (id: string, tools: readonly string[], seen: string): Promise<AppsDto> =>
  call("app_choose", { id, tools, seen }, isApps);
export const appRemove = (id: string): Promise<AppsDto> => call("app_remove", { id }, isApps);
/** Lo último que ha escrito en su registro, sin claves. */
export const appLog = (id: string): Promise<string[]> => call("app_log", { id }, isTexts);
/** `null` = no hay ningún motor en marcha que sepa contar. */
export const appSizes = (id: string): Promise<ToolSizesDto | null> =>
  call("app_sizes", { id }, isSizes);

/** Las encendidas en una conversación. */
export const appsHere = (conversationId: string): Promise<string[]> =>
  call("apps_here", { conversationId }, isTexts);
export const appSwitch = (conversationId: string, id: string, on: boolean): Promise<string[]> =>
  call("app_switch", { conversationId, id, on }, isTexts);
/** Contesta a una llamada que espera. Vale para esa y nada más. */
export const appPermit = (callId: string, reply: PermitReply): Promise<void> =>
  call("app_permit", { call: callId, reply }, isNothing).then(() => undefined);

/* ─────────────── Lógica pura ─────────────── */

/** Por qué una pregunta no ha llegado a empezar: se arregla antes de volver a enviarla,
 *  así que lo escrito vuelve al cuadro. */
const PROBLEMS: readonly string[] = ["appNotReady", "appsOff", "appNoTools"];
export const isAppProblem = (code: string): boolean => PROBLEMS.includes(code);

/** El modelo la puede usar. Si ha cambiado una herramienta, las demás siguen valiendo. */
export const isUsable = ({ state, tools }: AppDto): boolean =>
  (state === "ready" || state === "changed") &&
  tools.some(({ chosen, changed }) => chosen && changed === null);

/** Lo que ocupan unas herramientas en lo que le cabe al modelo. */
export function toolsSize(
  tools: readonly Pick<AppToolDto, "name" | "tokens">[],
  sizes: ToolSizesDto | null,
): number {
  const total = tools.reduce((sum, { name, tokens }) => sum + (sizes?.tokens[name] ?? tokens), 0);
  // Lo que cuesta que haya alguna está contado en cada una: solo se paga una vez.
  return total - (sizes?.shared ?? 0) * Math.max(0, tools.length - 1);
}

/** Desde qué parte de lo que le cabe al modelo se avisa. */
export const MUCH_ROOM = 0.25;

/** El último trozo de una ruta: es el nombre con el que se conoce la carpeta. */
export const folderName = (path: string): string =>
  path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || path;

/** Un dato de una llamada, para enseñarlo entero. */
export interface ShownArg {
  readonly name: string;
  readonly value: string;
}
/** Los datos que se envían, uno por línea: los textos tal cual, y lo demás en JSON. */
export const shownArgs = (args: Readonly<Record<string, unknown>>): ShownArg[] =>
  Object.entries(args).map(([name, value]) => ({
    name,
    value: typeof value === "string" ? value : JSON.stringify(value, null, 2),
  }));
/** Los de un paso guardado; `null` si no se entienden. */
export function storedArgs(text: string | null | undefined): Record<string, unknown> | null {
  if (text == null) return null;
  try {
    const value: unknown = JSON.parse(text);
    return isRecord(value) ? value : null;
  } catch {
    return null;
  }
}
