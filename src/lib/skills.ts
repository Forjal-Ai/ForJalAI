/**
 * Habilidades (T9, fase 1; espejo de `protected/skills.rs`): instrucciones que el
 * modelo carga cuando una tarea las necesita. La interfaz nombra una por su nombre y
 * su huella; las rutas del equipo solo se enseñan. Se añade y se enciende exactamente
 * lo que el usuario ha visto: lo comprueba Rust.
 */
import { invoke } from "@tauri-apps/api/core";
import type { I18n } from "../i18n";
import { isHunk, type HunkDto } from "./changes";
import { ContractShapeError } from "./contractError";
import { isNullableUiText, type UiTextDto } from "./uiText";

/** Lo que conviene saber antes de usarla. No impide hacerlo. */
export const SKILL_WARNINGS = [
  "runs",
  "asksTools",
  "invisible",
  "renamed",
  "longDescription",
  "leftOut",
  "long",
] as const;
export type SkillWarning = (typeof SKILL_WARNINGS)[number];

export type SkillOrigin =
  | { kind: "written" }
  | { kind: "folder"; path: string }
  | { kind: "zip"; path: string; inside: string };

/** Cómo está la de la que salió; `unknown` = no se ha mirado. */
export type OriginalState = "own" | "same" | "changed" | "gone" | "unknown";

export interface SkillDto {
  name: string;
  /** Cuándo usarla: es lo que ve el modelo hasta que la carga. */
  description: string;
  compatibility: string | null;
  origin: SkillOrigin;
  files: string[];
  warnings: SkillWarning[];
  /** Archivos ocultos que no se copiaron. */
  leftOut: number;
  fingerprint: string;
  /** Lo que ocupa cargada, estimado. */
  tokens: number;
  /** La copia de ForJalAI está como se guardó. Si no, no se usa hasta que se mire. */
  whole: boolean;
  original: OriginalState;
  /** En cuántas conversaciones y proyectos está encendida. */
  conversations: number;
  projects: number;
}

/** Una de las que hay en el sitio que se ha mirado. */
export interface FoundSkillDto {
  name: string;
  description: string;
  from: string;
  /** Ya se tiene, igual. */
  known: boolean;
  /** Por qué no se puede añadir. */
  problem: UiTextDto | null;
}

export interface SkillFileDto {
  path: string;
  bytes: number;
  /** Lo que dice: el modelo puede leerlo, así que el usuario también. `null` = no es
   *  texto. */
  text: string | null;
  /** Es más largo: solo va el principio. */
  cut: boolean;
}

/** Una habilidad entera, para mirarla. */
export interface SkillViewDto {
  name: string;
  description: string;
  compatibility: string | null;
  /** Su `SKILL.md` tal cual, con la cabecera y los comentarios. */
  text: string;
  /** Solo las instrucciones. */
  body: string;
  files: SkillFileDto[];
  warnings: SkillWarning[];
  leftOut: number;
  fingerprint: string;
  tokens: number;
  from: string | null;
  /** Ya hay una con ese nombre: al añadirla, la sustituye. */
  replaces: boolean;
}

export interface SkillFileChangeDto {
  path: string;
  change: "added" | "removed" | "changed";
  /** Vacío si no es texto. */
  hunks: HunkDto[];
}

/** En qué se diferencia la de ForJalAI de la original. */
export interface SkillChangesDto {
  name: string;
  fingerprint: string;
  from: string;
  files: SkillFileChangeDto[];
}

/** Dónde se enciende: una conversación del Chat o un proyecto entero. */
export type SkillPlace = { kind: "conversation" | "project"; id: string };

/** Algo encendido: una de ForJalAI, o una que trae el proyecto. */
export interface SwitchDto {
  kind: "skill" | "projectSkill";
  name: string;
  fingerprint: string;
}

/** Una de las que trae el proyecto abierto. Es texto suyo: no se copia. */
export interface ProjectSkillDto {
  name: string;
  description: string;
  path: string;
  fingerprint: string;
  warnings: SkillWarning[];
}

export interface SkillsHereDto {
  on: SwitchDto[];
  fromProject: ProjectSkillDto[];
}

/** Lo que una pregunta dice de las habilidades. */
export interface TurnSkillsDto {
  /** Lo que se encendió antes de que existiera la conversación. */
  switchOn: readonly SwitchDto[];
  /** Las que llama el usuario por su nombre. */
  call: readonly string[];
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const texts = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  keys.every((key) => typeof value[key] === "string");
const counts = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  keys.every((key) => Number.isInteger(value[key]) && (value[key] as number) >= 0);
const isNullableText = (value: unknown): boolean => value === null || typeof value === "string";
const listOf =
  <T>(item: (value: unknown) => value is T) =>
  (value: unknown): value is T[] =>
    Array.isArray(value) && value.every(item);

/** Un aviso de un Rust más nuevo no estropea la pantalla: se deja pasar. */
const isWarnings = (value: unknown): value is SkillWarning[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

const isOrigin = (value: unknown): value is SkillOrigin =>
  isRecord(value) &&
  (value.kind === "written" ||
    (value.kind === "folder" && texts(value, ["path"])) ||
    (value.kind === "zip" && texts(value, ["path", "inside"])));

const ORIGINALS: readonly unknown[] = ["own", "same", "changed", "gone", "unknown"];

export const isSkill = (value: unknown): value is SkillDto =>
  isRecord(value) &&
  texts(value, ["name", "description", "fingerprint"]) &&
  counts(value, ["leftOut", "tokens", "conversations", "projects"]) &&
  isNullableText(value.compatibility) &&
  isOrigin(value.origin) &&
  Array.isArray(value.files) &&
  value.files.every((path) => typeof path === "string") &&
  isWarnings(value.warnings) &&
  typeof value.whole === "boolean" &&
  ORIGINALS.includes(value.original);

const isFound = (value: unknown): value is FoundSkillDto =>
  isRecord(value) &&
  texts(value, ["name", "description", "from"]) &&
  typeof value.known === "boolean" &&
  isNullableUiText(value.problem);

const isView = (value: unknown): value is SkillViewDto =>
  isRecord(value) &&
  texts(value, ["name", "description", "text", "body", "fingerprint"]) &&
  counts(value, ["leftOut", "tokens"]) &&
  isNullableText(value.compatibility) &&
  isNullableText(value.from) &&
  typeof value.replaces === "boolean" &&
  isWarnings(value.warnings) &&
  Array.isArray(value.files) &&
  value.files.every(
    (file) =>
      isRecord(file) &&
      texts(file, ["path"]) &&
      counts(file, ["bytes"]) &&
      isNullableText(file.text) &&
      typeof file.cut === "boolean",
  );

const FILE_CHANGES: readonly unknown[] = ["added", "removed", "changed"];
const isChanges = (value: unknown): value is SkillChangesDto =>
  isRecord(value) &&
  texts(value, ["name", "fingerprint", "from"]) &&
  Array.isArray(value.files) &&
  value.files.every(
    (file) =>
      isRecord(file) &&
      texts(file, ["path"]) &&
      FILE_CHANGES.includes(file.change) &&
      Array.isArray(file.hunks) &&
      file.hunks.every(isHunk),
  );

const isSwitch = (value: unknown): value is SwitchDto =>
  isRecord(value) && texts(value, ["kind", "name", "fingerprint"]);
const isProjectSkill = (value: unknown): value is ProjectSkillDto =>
  isRecord(value) &&
  texts(value, ["name", "description", "path", "fingerprint"]) &&
  isWarnings(value.warnings);
const isHere = (value: unknown): value is SkillsHereDto =>
  isRecord(value) && listOf(isSwitch)(value.on) && listOf(isProjectSkill)(value.fromProject);

const isSkills = listOf(isSkill);

async function call<T>(
  command: string,
  args: Record<string, unknown>,
  valid: (value: unknown) => value is T,
): Promise<T> {
  const answer: unknown = await invoke(command, args);
  if (!valid(answer)) throw new ContractShapeError("skill");
  return answer;
}

/** `compare`: también se mira si las originales han cambiado. Solo al entrar en la
 *  sección: pueden estar en otro disco. */
export const skillsList = (compare: boolean): Promise<SkillDto[]> =>
  call("skills_list", { compare }, isSkills);

/** Busca en una carpeta o un `.zip` que se eligen en una ventana de Windows, o donde
 *  las guardan otros programas. No añade nada. `null` = se canceló. */
export const skillsLook = (
  place: "folder" | "zip" | "known",
  i18n: I18n,
): Promise<FoundSkillDto[] | null> => {
  const { dialog } = i18n.t.skills;
  return call(
    "skills_look",
    {
      place,
      dialogTitle: place === "zip" ? dialog.zip : dialog.folder,
      fileType: i18n.t.coding.dialog.zipType,
    },
    (value): value is FoundSkillDto[] | null => value === null || listOf(isFound)(value),
  );
};

/** Enseña entera una de las encontradas: lo que se enseña es lo que se añadirá. */
export const skillPreview = (index: number): Promise<SkillViewDto> =>
  call("skill_preview", { index }, isView);
export const skillAdd = (fingerprint: string): Promise<SkillDto[]> =>
  call("skill_add", { fingerprint }, isSkills);

export interface SkillText {
  name: string;
  description: string;
  body: string;
}
/** Escribe una nueva, o cambia una que se escribió aquí (`editing`). */
export const skillWrite = (text: SkillText, editing: boolean): Promise<SkillDto[]> =>
  call("skill_write", { input: { ...text, editing } }, isSkills);

/** Una guardada, como está ahora en el disco. */
export const skillView = (name: string): Promise<SkillViewDto> =>
  call("skill_view", { name }, isView);
/** Una de las que trae el proyecto abierto, por su carpeta. */
export const projectSkillView = (projectId: string, path: string): Promise<SkillViewDto> =>
  call("project_skill_view", { projectId, path }, isView);

export const skillCompare = (name: string): Promise<SkillChangesDto> =>
  call("skill_compare", { name }, isChanges);
/** Traer la original (`update`), quedarse con la de ForJalAI (`keep`) o dar por buena
 *  una que han tocado por fuera (`accept`). Vale solo sobre la versión que se ha visto. */
export const skillSettle = (
  name: string,
  fingerprint: string,
  how: "update" | "keep" | "accept",
): Promise<SkillDto[]> => call("skill_settle", { name, fingerprint, how }, isSkills);
export const skillRemove = (name: string): Promise<SkillDto[]> =>
  call("skill_remove", { name }, isSkills);

export const skillsHere = (place: SkillPlace): Promise<SkillsHereDto> =>
  call("skills_here", { place }, isHere);
export const skillSwitch = (
  place: SkillPlace,
  { kind, name, fingerprint }: SwitchDto,
  on: boolean,
): Promise<SkillsHereDto> =>
  call("skill_switch", { place, switch: { kind, name, fingerprint }, on }, isHere);

/* ─────────────── Lógica pura ─────────────── */

/** Por qué una pregunta no ha llegado a empezar: se arregla en el cuadro de escribir,
 *  así que lo escrito vuelve ahí. */
const PROBLEMS: readonly string[] = ["skillChanged", "skillOff", "skillTooLong"];
export const isSkillProblem = (code: string): boolean => PROBLEMS.includes(code);

/** El máximo del estándar para «cuándo usarla». */
export const MAX_SKILL_DESCRIPTION = 1_024;
/** Con más encendidas se pregunta antes al modelo, y cada respuesta tarda algo más. */
export const MANY_SKILLS = 15;
/** La misma cuenta prudente que hace Rust. */
const CHARS_PER_TOKEN = 3;
export const estimatedTokens = (text: string): number =>
  Math.ceil(Array.from(text).length / CHARS_PER_TOKEN);

/** Lo que pueden ocupar las habilidades cargadas en un modelo: la mitad de lo que le
 *  cabe, quitado el sitio de la respuesta. La cuenta de `skills/turn.rs`. */
export const roomForSkills = (contextTokens: number): number =>
  Math.floor((contextTokens - Math.min(Math.floor(contextTokens / 4), 4_096)) / 2);

/** Un nombre que vale: minúsculas, cifras y guiones, de 1 a 64. */
export const isSkillName = (name: string): boolean =>
  name.length <= 64 && /^[a-z0-9]+(-[a-z0-9]+)*$/.test(name);

/** De lo que se escribe a un nombre que vale, mientras se escribe: «Acta Reunión» →
 *  `acta-reunion`. Un guion al final se deja: quizá se siga escribiendo. */
export const toSkillName = (text: string): string =>
  text
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-/, "")
    .slice(0, 64);

/** Los que no se ven. Los mismos que en `skills/mod.rs`. */
const HIDDEN_CHARS =
  "\\u00AD\\u034F\\u061C\\u115F\\u1160\\u17B4\\u17B5\\u180B-\\u180F\\u200B\\u200C\\u200E\\u200F\\u202A-\\u202E\\u2060-\\u206F\\u3164\\uFE00-\\uFE0E\\uFEFF\\uFFA0\\uFFF0-\\uFFFB\\u{1D173}-\\u{1D17A}\\u{E0000}-\\u{E0FFF}\\u0000-\\u0008\\u000B\\u000C\\u000E-\\u001F\\u007F-\\u009F";
const HIDDEN = new RegExp(`^[${HIDDEN_CHARS}]$`, "u");
/** De un vistazo, si puede haber alguno; con los de los emojis, que a veces lo son. */
const MAYBE_HIDDEN = new RegExp(`[${HIDDEN_CHARS}\\uFE0F\\u200D]`, "u");

/** ¿Es un carácter que no se ve y podría esconder una orden? Los de un emoji no
 *  cuentan. */
function isHiddenChar(char: string, before: string | undefined, after: string | undefined): boolean {
  const pictograph = (other: string | undefined): boolean =>
    other !== undefined && /^[\u203C-\u3299\u{1F000}-\u{1FAFF}0-9#*©®\uFE0F]$/u.test(other);
  if (char === "\uFE0F") return !pictograph(before);
  if (char === "\u200D") return !(pictograph(before) && pictograph(after));
  return HIDDEN.test(char);
}

/** Un trozo de texto; `hidden` = lo que no se vería, con su código. */
export interface TextPiece {
  readonly text: string;
  readonly hidden: boolean;
}

/** Parte un texto para poder enseñar lo que no se ve. */
export function showHidden(text: string): TextPiece[] {
  // Lo que contesta una aplicación puede ser largo: letra a letra, solo si hace falta.
  if (!MAYBE_HIDDEN.test(text)) return text === "" ? [] : [{ text, hidden: false }];
  const chars = Array.from(text);
  const pieces: TextPiece[] = [];
  let plain = "";
  chars.forEach((char, at) => {
    // La marca del principio de un archivo no esconde nada.
    if (!isHiddenChar(char, chars[at - 1], chars[at + 1]) || (at === 0 && char === "\uFEFF")) {
      plain += char;
      return;
    }
    if (plain !== "") pieces.push({ text: plain, hidden: false });
    plain = "";
    const code = char.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0");
    pieces.push({ text: `U+${code}`, hidden: true });
  });
  if (plain !== "") pieces.push({ text: plain, hidden: false });
  return pieces;
}
