/** Frases sobre cómo está todo, cada una con su tono: icono y color, nunca solo el color. */
import { CircleAlert, CircleCheck, Info, TriangleAlert } from "lucide-react";
import { useI18n } from "../../i18n/I18nProvider";
import type { Finding } from "./findings";

const ICON = { ok: CircleCheck, info: Info, warning: TriangleAlert, error: CircleAlert };

export function FindingList({
  findings,
  label,
}: {
  findings: readonly Finding[];
  label?: string;
}) {
  const t = useI18n().t.system;
  return (
    <ul className="law-findings" aria-label={label}>
      {findings.map(({ tone, text }, index) => {
        const Icon = ICON[tone];
        return (
          <li key={index} className={`law-findings__item law-findings__item--${tone}`}>
            <Icon size={18} role="img" aria-label={t.tone[tone]} />
            <span>{text}</span>
          </li>
        );
      })}
    </ul>
  );
}
