/**
 * Las cifras simples de un candidato, iguales en «Empezar» y en el Catálogo.
 * Solo se redacta lo que da Rust: lo que falta se dice («sin medir todavía»,
 * «no disponible»), nunca se rellena.
 */

import { ES, type I18n } from "../../i18n";
import { formatInteger } from "../../i18n/format";
import { formatDownloadGb, type CandidateDto } from "../../lib/recommender";
import { uiText, type UiTextDto } from "../../lib/uiText";

export interface Figure {
  value: string;
  note: string | null;
}

/** Medida aquí si cuenta; si no, la banda relativa del recomendador. */
export function speedFigure(candidate: CandidateDto, i18n: I18n = ES): Figure {
  const t = i18n.t.start;
  const { measured, speedTier } = candidate;
  if (measured?.counts === true) {
    return {
      value: t.measuredHere(formatInteger(Math.round(measured.tokensPerSecond), i18n.language)),
      note: t.measuredHereNote(t.measuredAnswers(measured.answers)),
    };
  }
  if (speedTier === null) return { value: t.notMeasured, note: null };
  return { value: t.speedPlain[speedTier], note: t.speedPlainNote[speedTier] };
}

export function downloadFigure(candidate: CandidateDto, i18n: I18n = ES): Figure {
  const t = i18n.t.start;
  if (candidate.present) return { value: t.alreadyDownloaded, note: null };
  if (candidate.downloadBytes === null) return { value: t.notAvailable, note: null };
  return { value: formatDownloadGb(candidate.downloadBytes, i18n), note: null };
}

export function memoryFigure(candidate: CandidateDto, i18n: I18n = ES): Figure {
  const { memoryPlain } = candidate;
  return {
    value: memoryPlain === null ? i18n.t.start.notAvailable : uiText(memoryPlain, i18n),
    note: null,
  };
}

/** Cuánto texto recuerda: páginas; los tokens, solo en Avanzado. */
export function textFigure(candidate: CandidateDto, simple: boolean, i18n: I18n = ES): Figure {
  const t = i18n.t.start;
  if (candidate.contextPages === null || candidate.contextTokens === null) {
    return { value: t.notAvailable, note: null };
  }
  return {
    value: t.pages(formatInteger(candidate.contextPages, i18n.language)),
    note: simple ? null : t.contextTokens(formatInteger(candidate.contextTokens, i18n.language)),
  };
}

/** Porqués que repiten una de las cuatro cifras. El de los documentos largos
 *  da el máximo del modelo, no lo que recordará tal como se pone en marcha. */
function isFigure(reason: UiTextDto, candidate: CandidateDto): boolean {
  return (
    reason.code.startsWith("recommender.speed.") ||
    reason.code === "recommender.reason.downloadSize" ||
    reason.code === "recommender.reason.downloaded" ||
    (reason.code === "recommender.reason.longDocuments" && candidate.contextPages !== null)
  );
}

/** Cómo trabaja, no por qué elegirlo: se dice aparte, como aviso. */
const isNote = (reason: UiTextDto) => reason.code === "recommender.reason.tableFromDisk";

/** Los tres primeros porqués del recomendador (menos si no hay tres). */
export function topReasons(candidate: CandidateDto): UiTextDto[] {
  return candidate.reasons
    .filter((reason) => !isFigure(reason, candidate) && !isNote(reason))
    .slice(0, 3);
}

/** Lo que conviene saber antes de empezar: cómo usa el disco y los avisos. */
export function notesOf(candidate: CandidateDto): UiTextDto[] {
  return [...candidate.reasons.filter(isNote), ...candidate.cautions];
}
