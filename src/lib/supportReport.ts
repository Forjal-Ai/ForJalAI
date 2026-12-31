/**
 * Informe para soporte (T6, contrato 4.3; espejo de `system/report.rs`).
 * Rust decide qué entra —nunca una conversación— y aquí solo se redacta.
 */

import { invoke } from "@tauri-apps/api/core";
import type { I18n } from "../i18n";
import { ContractShapeError } from "./contractError";
import { formatDateTime } from "./format";
import { isUiText, isUiTextArray, uiText, type UiTextDto } from "./uiText";

export interface SupportReportDto {
  takenAtMs: number;
  sections: { title: UiTextDto; lines: UiTextDto[] }[];
}

export function isSupportReport(value: unknown): value is SupportReportDto {
  if (typeof value !== "object" || value === null) return false;
  const { takenAtMs, sections } = value as Partial<SupportReportDto>;
  return (
    typeof takenAtMs === "number" &&
    Array.isArray(sections) &&
    sections.length > 0 &&
    sections.every((section) => isUiText(section?.title) && isUiTextArray(section?.lines))
  );
}

export async function supportReportGet(): Promise<SupportReportDto> {
  const response = await invoke("support_report_get");
  if (!isSupportReport(response)) throw new ContractShapeError("supportReport");
  return response;
}

/** El texto que se enseña y, tal cual, el que se copia. */
export function supportReportText(report: SupportReportDto, i18n: I18n): string {
  return [
    formatDateTime(report.takenAtMs, i18n.language),
    ...report.sections.map(({ title, lines }) =>
      [`== ${uiText(title, i18n)} ==`, ...lines.map((line) => uiText(line, i18n))].join("\n"),
    ),
  ].join("\n\n");
}
