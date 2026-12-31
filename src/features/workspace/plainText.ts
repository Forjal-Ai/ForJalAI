/**
 * Textos llanos del chat para el modo Sencillo (T3, fase 5).
 *
 * La máquina de estados (`engine-state.ts`) es común a los tres árboles
 * (producción, ruta protegida y ventana experimental) y sus textos son
 * técnicos a propósito: los sigue mostrando el modo técnico (Avanzado y
 * ventana experimental). Aquí solo se traduce lo que ve Sencillo, a partir
 * del MISMO estado: nada se deduce de los textos técnicos ni se inventa.
 *
 * Fuera de esta capa quedan, declarados: los mensajes de error que devuelve
 * el backend con códigos que la interfaz no conoce (en español se muestran tal
 * cual: ocultarlos escondería un fallo real; en otro idioma, su código) y los
 * nombres de modelo que informa el motor. Los que genera el propio controlador
 * y los del motor sí tienen versión llana (`plainErrorMessage`).
 */

import type { AssistantMessageDto } from "../../lib/inferenceController";
import type { WorkspaceRouteStatus } from "../../lib/workspaceIntegration";
import { describeRejection } from "../../lib/profiles";
import type { ComposerContextKind, WorkspaceEngineStatus } from "./engine-state";
import { ES, type I18n } from "../../i18n";

/** Palabras que Sencillo no debe mostrar en el chat (auditoría de la fase 5). */
export const CHAT_JARGON =
  /\btoken|inferencia|\bterminal|petici[oó]n|perfil|generaci[oó]n|supervisor|puerto|base de producci[oó]n|\bIPC\b|fragmento|reconciliaci[oó]n|streaming|SQLite|ruta protegida|autoridad|\bKV\b|venv|jsonl/i;

/**
 * Lo mismo en inglés (T3b, fase 4a): Sencillo en inglés tampoco dice
 * «token», «inference», «prompt», «endpoint», «backend», «runtime»…
 */
export const CHAT_JARGON_EN =
  /\btoken|inference|\bprompt|endpoint|backend|runtime|quantiz|\bterminal\b|request|profile|generation|supervisor|\bport\b|\bIPC\b|chunk|reconcil|streaming|SQLite|protected route|authority|\bKV\b|venv|jsonl|\bworker\b/i;

/* ─────────────── Cabecera ─────────────── */

/** Indicador de turno en curso (desde T3 · fase 4, en el menú del chip). */
export function turnBadgeLabel(technical: boolean, i18n: I18n = ES): string {
  return technical ? i18n.t.plain.turnTechnical : i18n.t.plain.turnSimple;
}

/* ─────────────── Puerta de la ruta protegida ─────────────── */

export interface PlainGate {
  readonly label: string;
  readonly text: string;
}

/**
 * Versión llana de `applyProtectedRouteGate`: mismas condiciones y mismo
 * orden. `null` cuando la puerta no bloquea (manda el estado del motor).
 */
export function plainRouteGate(
  route: WorkspaceRouteStatus | null,
  routeErrored: boolean,
  i18n: I18n = ES,
): PlainGate | null {
  const t = i18n.t.plain;
  if (routeErrored) {
    return { label: t.gateErrorLabel, text: t.gateErrorText };
  }
  if (route === null || (route.document !== "active" && route.document !== "invalidated")) {
    return { label: t.gatePreparingLabel, text: t.gatePreparingText };
  }
  if (route.document === "invalidated") {
    return { label: t.gateRestartLabel, text: t.gateRestartText };
  }
  if (!route.storageAvailable) {
    const code = route.storageError?.code;
    return {
      label: t.gateStorageLabel,
      text:
        code === "upgradeNoSpace"
          ? t.gateUpgradeNoSpace
          : code === "upgradeFailed"
            ? t.gateUpgradeFailed
            : t.gateStorageText,
    };
  }
  return null;
}

/* ─────────────── Bloqueo junto al campo ─────────────── */

/**
 * Por qué no se puede escribir, en llano. `null` cuando ya lo explica el
 * aviso con accesos («No hay ningún motor…», `deriveEngineNotice`) o cuando
 * se puede chatear.
 */
export function plainBlockReason(
  status: WorkspaceEngineStatus,
  canChat: boolean,
  i18n: I18n = ES,
): string | null {
  if (canChat) return null;
  const t = i18n.t.plain;
  switch (status) {
    case "unknown":
    case "verifying":
      return t.blockChecking;
    case "speedTest":
      return i18n.t.engineView.speedTestBlock;
    case "starting":
      return t.blockStarting;
    case "stopping":
      return t.blockStopping;
    case "serviceReady":
      return t.blockNoModel;
    case "modelChoice":
      return t.blockModelChoice;
    case "modelReady":
      return t.blockNotReady;
    case "noEngine":
    case "externalOnly":
    case "unreachable":
    case "error":
    case "unsupported":
      return null;
  }
}

/* ─────────────── Indicación del composer ─────────────── */

export function plainComposerLabel(kind: ComposerContextKind, i18n: I18n = ES): string {
  return i18n.t.plain.composer[kind];
}

/* ─────────────── Estado de cada respuesta ─────────────── */

export function plainPhaseLabel(phase: AssistantMessageDto["phase"], i18n: I18n = ES): string {
  return i18n.t.plain.phase[phase];
}

/* ─────────────── Errores de cada respuesta ─────────────── */

/** Lo que Rust dice con una frase fija, y en español: se usa la nuestra. */
const FIXED_PHRASE: ReadonlySet<string> = new Set([
  "httpStatus",
  "noManagedService",
  "protectedTurnRecoveredRestart",
  "skillChanged",
  "skillOff",
  "appNotReady",
  "appsOff",
  "appNoTools",
]);

/** Estos solo traen datos: en Avanzado van detrás de la frase. */
const WITH_FIGURES: ReadonlySet<string> = new Set([
  "contextFull",
  "questionTooLong",
  "engineRejected",
  "skillTooLong",
  "streamAborted",
]);

/** El mismo error en Avanzado: la frase en el idioma de la interfaz y, si los
 *  trae, los datos. Los demás los explica Rust con más detalle que la frase,
 *  pero solo en español. */
export function technicalErrorMessage(code: string, message: string, i18n: I18n = ES): string {
  const plain = plainErrorMessage(code, message, i18n);
  if (WITH_FIGURES.has(code)) return `${plain} (${message})`;
  return i18n.language === "es" && !FIXED_PHRASE.has(code) ? message : plain;
}

/** Mensaje llano del error, en el idioma de la interfaz. Con un código
 *  desconocido, el del backend; como viene en español, en otro idioma se dice
 *  al menos el código. */
export function plainErrorMessage(code: string, message: string, i18n: I18n = ES): string {
  const known = i18n.t.plain.errors;
  if (Object.prototype.hasOwnProperty.call(known, code)) return known[code]!;
  return i18n.language === "es" ? message : i18n.t.plain.unknownError(code);
}

/** Por qué no se pudo hacer algo con una conversación. Los rechazos de esta
 *  parte de Rust y del controlador traen un código y una frase en español. */
export function rejectionReason(rejection: unknown, i18n: I18n = ES): string {
  const { code, message } = (rejection ?? {}) as { code?: unknown; message?: unknown };
  return typeof code === "string" && typeof message === "string"
    ? plainErrorMessage(code, message, i18n)
    : describeRejection(rejection, i18n);
}
