/**
 * Alertas de las respuestas de Rust con forma inesperada (T3b).
 *
 * Cuando una respuesta no pasa la guarda TS de su contrato, la llamada
 * lanza un error cuyo mensaje es el texto español del diccionario
 * (`contract.shape.<clave>`): los registros y las pruebas de siempre lo
 * siguen leyendo igual. Al pintarlo, `localizeAppMessage` lo cambia por el
 * del idioma de la interfaz; cualquier otro mensaje (el de Rust, el del
 * sistema) pasa tal cual.
 */
import { ES, type I18n } from "../i18n";
import { isUiText, uiText, type UiTextDto } from "./uiText";

export type ContractKey = keyof typeof ES.t.contract.shape;

/** Mensaje (en español, el de los registros) de una forma inesperada. */
export function contractShapeMessage(contract: ContractKey): string {
  return ES.t.contract.shape[contract];
}

/** Error de una respuesta que no pasa la guarda de su contrato. */
export class ContractShapeError extends Error {
  readonly contract: ContractKey;

  constructor(contract: ContractKey) {
    super(contractShapeMessage(contract));
    this.name = "ContractShapeError";
    this.contract = contract;
  }
}

const KEYS = Object.keys(ES.t.contract.shape) as ContractKey[];

/** Mensaje en el idioma de la interfaz si es una de estas alertas de la
 *  app; si no, tal cual. */
export function localizeAppMessage(message: string, i18n: I18n): string {
  for (const key of KEYS) {
    if (ES.t.contract.shape[key] === message) return i18n.t.contract.shape[key];
  }
  if (message === ES.t.contract.noResponse) return i18n.t.contract.noResponse;
  if (message === ES.t.contract.rejected) return i18n.t.contract.rejected;
  if (message === ES.t.contract.rejectedStrata) return i18n.t.contract.rejectedStrata;
  return message;
}

/** Mensaje de un error o aviso de Rust: texto con código (T3b 4b-3/4b-4) o,
 *  en los errores que crea la propia app, una frase (las alertas de forma
 *  inesperada, en español, que `localizeAppMessage` traduce). */
export type BackendMessage = UiTextDto | string;

export function isBackendMessage(value: unknown): value is BackendMessage {
  return typeof value === "string" || isUiText(value);
}

/** Un mensaje de Rust en el idioma de la interfaz. */
export function messageText(message: BackendMessage, i18n: I18n): string {
  return typeof message === "string" ? localizeAppMessage(message, i18n) : uiText(message, i18n);
}

/** Error de la app que conserva el mensaje de Rust tal cual llegó. Su
 *  `message` (el de los registros) va en español; la interfaz lo pinta con
 *  `errorText(error, i18n)`. */
export class BackendError extends Error {
  readonly text: BackendMessage;

  constructor(text: BackendMessage) {
    super(messageText(text, ES));
    this.name = "BackendError";
    this.text = text;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Texto de un error cualquiera para la interfaz, en su idioma: el de un
 *  `BackendError`; un texto con código (rechazo de un comando de Rust); el
 *  `message` de un error estructurado `{code, message}`; o el de siempre
 *  (`error.message` / `String(error)`), con las alertas de la app traducidas. */
export function errorText(error: unknown, i18n: I18n): string {
  if (error instanceof BackendError) return messageText(error.text, i18n);
  if (isUiText(error)) return uiText(error, i18n);
  if (error instanceof Error) return localizeAppMessage(error.message, i18n);
  if (isRecord(error) && isBackendMessage(error.message)) return messageText(error.message, i18n);
  return localizeAppMessage(String(error), i18n);
}
