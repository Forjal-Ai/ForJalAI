/**
 * Proyectos de Programar (T8, fase 2; espejo de `protected/projects.rs`). La
 * interfaz nombra un proyecto por su identificador: las rutas del equipo solo
 * salen de la ventana de Windows que abre Rust. Las de dentro son relativas.
 */
import { invoke } from "@tauri-apps/api/core";
import type { I18n } from "../i18n";
import { ContractShapeError } from "./contractError";
import { isWorking, type WorkingDto } from "./inference";
import type { Tuning } from "./tuning";
import { asStrataCommandError } from "./strataModels";
import { isUiText, type UiTextDto } from "./uiText";

export interface ProjectRecordDto {
  id: string;
  name: string;
  kind: "folder" | "zip";
  /** Dónde está, para enseñarla. El modelo no la ve. */
  path: string;
  createdAtMs: number;
  openedAtMs: number;
}

export interface ProjectDto extends ProjectRecordDto {
  /** Por qué no se puede leer ahora; sus conversaciones siguen ahí. */
  problem: UiTextDto | null;
}

export interface ProjectsDto {
  projects: ProjectRecordDto[];
  openId: string | null;
}

/** Una línea del árbol de archivos. */
export interface TreeItemDto {
  name: string;
  path: string;
  folder: boolean;
  lock: "hidden" | "link" | "cloud" | null;
  /** Estaba oculto y lo ha enseñado el usuario. */
  shown: boolean;
}

export interface HiddenCountDto {
  hidden: number;
  cut: boolean;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

function isProjectRecord(value: unknown): value is ProjectRecordDto {
  return (
    isRecord(value) &&
    [value.id, value.name, value.path].every((text) => typeof text === "string") &&
    (value.kind === "folder" || value.kind === "zip") &&
    Number.isInteger(value.createdAtMs) &&
    Number.isInteger(value.openedAtMs)
  );
}

const isProject = (value: unknown): value is ProjectDto =>
  isProjectRecord(value) &&
  ((value as unknown as Record<string, unknown>).problem === null ||
    isUiText((value as unknown as Record<string, unknown>).problem));

const LOCKS: readonly unknown[] = [null, "hidden", "link", "cloud"];
const isTreeItem = (value: unknown): value is TreeItemDto =>
  isRecord(value) &&
  typeof value.name === "string" &&
  typeof value.path === "string" &&
  typeof value.folder === "boolean" &&
  typeof value.shown === "boolean" &&
  LOCKS.includes(value.lock);

async function call<T>(
  command: string,
  args: Record<string, unknown>,
  valid: (value: unknown) => value is T,
): Promise<T> {
  const answer: unknown = await invoke(command, args);
  if (!valid(answer)) throw new ContractShapeError("project");
  return answer;
}

export const projectsList = (): Promise<ProjectsDto> =>
  call(
    "projects_list",
    {},
    (value): value is ProjectsDto =>
      isRecord(value) &&
      Array.isArray(value.projects) &&
      value.projects.every(isProjectRecord) &&
      (value.openId === null || typeof value.openId === "string"),
  );

/** Pregunta con una ventana de Windows. `null` = se canceló. */
export const projectChoose = (
  zip: boolean,
  newId: string,
  i18n: I18n,
): Promise<ProjectDto | null> => {
  const { dialog } = i18n.t.coding;
  return call(
    "project_choose",
    {
      request: {
        zip,
        newId,
        dialogTitle: zip ? dialog.zip : dialog.folder,
        fileType: dialog.zipType,
      },
    },
    (value): value is ProjectDto | null => value === null || isProject(value),
  );
};

export const projectOpen = (projectId: string): Promise<ProjectDto> =>
  call("project_open", { projectId }, isProject);

/** Guarda un proyecto de un `.zip` en una carpeta vacía que se elige en una ventana
 *  de Windows, y sigue con ella (T8, fase 3b). `null` = se canceló. */
export const projectUnpack = (projectId: string, i18n: I18n): Promise<ProjectDto | null> =>
  call(
    "project_unpack",
    { projectId, dialogTitle: i18n.t.coding.changes.unpackTitle },
    (value): value is ProjectDto | null => value === null || isProject(value),
  );

/** Lo quita de la lista. La carpeta no se toca, y sus conversaciones vuelven al abrirla
 *  otra vez. Contesta cuántas son (T9, fase 1c). */
export const projectUnlist = (projectId: string): Promise<number> =>
  call("project_unlist", { projectId }, (value): value is number => Number.isInteger(value));

export const projectClose = (projectId: string): Promise<null> =>
  call("project_close", { projectId }, (value): value is null => value === null);

export const projectTree = (projectId: string, path: string): Promise<TreeItemDto[]> =>
  call(
    "project_tree",
    { projectId, path },
    (value): value is TreeItemDto[] => Array.isArray(value) && value.every(isTreeItem),
  );

/** Enseña un archivo oculto hasta que se cierre el proyecto. */
export const projectShow = (projectId: string, path: string): Promise<null> =>
  call("project_show", { projectId, path }, (value): value is null => value === null);

export const projectHiddenCount = (projectId: string): Promise<HiddenCountDto> =>
  call(
    "project_hidden_count",
    { projectId },
    (value): value is HiddenCountDto =>
      isRecord(value) && Number.isInteger(value.hidden) && typeof value.cut === "boolean",
  );

/** Dónde se creará el siguiente proyecto nuevo (T10, fase 2). */
export interface BirthplaceDto {
  path: string;
  /** La de siempre: `Documentos\ForJalAI`. */
  usual: boolean;
}

/** Se cambia con una ventana de Windows, o se vuelve a la de siempre. Rust la recuerda. */
export const projectBirthplace = (
  action: "see" | "choose" | "reset",
  dialogTitle: string,
): Promise<BirthplaceDto> =>
  call(
    "project_birthplace",
    { action, dialogTitle },
    (value): value is BirthplaceDto =>
      isRecord(value) && typeof value.path === "string" && typeof value.usual === "boolean",
  );

/** Empieza uno de cero: una carpeta vacía en el sitio que diga `projectBirthplace`. */
export const projectCreate = (name: string, newId: string): Promise<ProjectDto> =>
  call("project_create", { name, newId }, isProject);

/* ── Lo que puede hacer el modelo sin preguntar (T10, fase 1) ── */

/** Escribir sus cambios al acabar, o ejecutar en la copia. */
export type Ability = "write" | "run";
/** Con qué se ejecuta: JavaScript y TypeScript, o Python. */
export type LanguageId = "node" | "python";

export interface LanguageDto {
  id: LanguageId;
  ready: boolean;
  /** Lo bajó ForJalAI para esto, y no lo usa ninguna aplicación. */
  canRemove: boolean;
  downloadBytes: number;
}

/** Espejo de `protected/runs.rs`. */
export interface AbilitiesDto {
  write: boolean;
  run: boolean;
  /** En un `.zip` no se escribe. */
  canWrite: boolean;
  languages: LanguageDto[];
  adding: { id: LanguageId; received: number; total: number } | null;
  /** Por qué no se ha podido añadir. */
  problem: UiTextDto | null;
}

const isLanguageId = (value: unknown): value is LanguageId =>
  value === "node" || value === "python";
const isLanguage = (value: unknown): value is LanguageDto =>
  isRecord(value) &&
  isLanguageId(value.id) &&
  typeof value.ready === "boolean" &&
  typeof value.canRemove === "boolean" &&
  Number.isInteger(value.downloadBytes);
export const isAbilities = (value: unknown): value is AbilitiesDto =>
  isRecord(value) &&
  [value.write, value.run, value.canWrite].every((flag) => typeof flag === "boolean") &&
  Array.isArray(value.languages) &&
  value.languages.every(isLanguage) &&
  (value.adding === null ||
    (isRecord(value.adding) &&
      isLanguageId(value.adding.id) &&
      Number.isInteger(value.adding.received) &&
      Number.isInteger(value.adding.total))) &&
  (value.problem === null || isUiText(value.problem));

export const projectAbilities = (projectId: string): Promise<AbilitiesDto> =>
  call("project_abilities", { projectId }, isAbilities);

export const projectAbilitySet = (
  projectId: string,
  ability: Ability,
  on: boolean,
): Promise<AbilitiesDto> => call("project_ability_set", { projectId, ability, on }, isAbilities);

/** Baja Node o Python para ForJalAI, deja de bajarlo o lo quita. */
export const projectLanguage = (
  projectId: string,
  id: LanguageId,
  action: "add" | "cancel" | "remove",
): Promise<AbilitiesDto> => call("project_language", { projectId, id, action }, isAbilities);

/* ── Los paquetes de npm del proyecto (T10, fase 2) ── */

/** Espejo de `protected/packages.rs`. */
export interface PackagesDto {
  /** Los que pide `package.json`; `0` = no lo tiene, o no pide ninguno. */
  asked: number;
  /** Los que no están en la carpeta. */
  missing: number;
  /** Los primeros de esos, por su nombre. */
  names: string[];
  /** Con qué los instala el usuario, si no es con npm: ahí ForJalAI no toca. */
  manager: string | null;
  /** Hay Node con el que instalarlos. */
  canInstall: boolean;
  /** Lo que se está haciendo. */
  working: WorkingDto | null;
  /** Por qué no se ha podido. */
  problem: UiTextDto | null;
}

export const isPackages = (value: unknown): value is PackagesDto =>
  isRecord(value) &&
  Number.isInteger(value.asked) &&
  Number.isInteger(value.missing) &&
  Array.isArray(value.names) &&
  value.names.every((name) => typeof name === "string") &&
  (value.manager === null || typeof value.manager === "string") &&
  typeof value.canInstall === "boolean" &&
  (value.working === null || isWorking(value.working)) &&
  (value.problem === null || isUiText(value.problem));

export const projectPackages = (projectId: string): Promise<PackagesDto> =>
  call("project_packages", { projectId }, isPackages);

/** Instala los que faltan, porque lo pide el usuario, o deja de hacerlo. */
export const projectPackagesDo = (
  projectId: string,
  action: "install" | "cancel",
): Promise<PackagesDto> => call("project_packages_do", { projectId, action }, isPackages);

/** El mayor contexto que cabe en un perfil de llama.cpp. */
export interface ContextProposalDto {
  proposed: { tuning: Tuning; contextTokens: number; eightBits: boolean } | null;
}

export async function contextPropose(
  exePath: string,
  modelPath: string,
  tuning: Tuning,
): Promise<ContextProposalDto> {
  let answer: unknown;
  try {
    answer = await invoke("llama_context_propose", { exePath, modelPath, tuning });
  } catch (rejection) {
    throw asStrataCommandError(rejection);
  }
  const proposed = isRecord(answer) ? answer.proposed : undefined;
  const valid =
    proposed === null ||
    (isRecord(proposed) &&
      isRecord(proposed.tuning) &&
      Number.isInteger(proposed.contextTokens) &&
      typeof proposed.eightBits === "boolean");
  if (!valid) throw new ContractShapeError("project");
  return answer as ContextProposalDto;
}
