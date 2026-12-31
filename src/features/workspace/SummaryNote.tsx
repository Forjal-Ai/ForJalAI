/**
 * Hasta dónde llega el resumen que lee el modelo (T10, fase 2). Los mensajes de arriba siguen
 * ahí; aquí se ve qué sabe de ellos, y se puede quitar para que los vuelva a leer.
 */
import { useState } from "react";
import { FoldVertical } from "lucide-react";
import { Button } from "../../components";
import type { SummaryDto } from "../../lib/inference";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { MarkdownView } from "./markdown/MarkdownView";
import { rejectionReason } from "./plainText";

export function SummaryNote({
  summary,
  hidden,
  onRemove,
}: {
  summary: SummaryDto;
  /** Mensajes que resume. */
  hidden: number;
  /** `null`: ahora no se puede. */
  onRemove: (() => Promise<void>) | null;
}) {
  const i18n = useI18n();
  const t = i18n.t.chat.compact;
  const [error, setError] = useState<unknown>(null);
  return (
    <details className="law-chat__summary" role="note">
      <summary>
        <FoldVertical size={14} aria-hidden="true" />
        <span>{t.note(numberFormat(i18n.language).format(hidden))}</span>
      </summary>
      <div className="law-chat__summary-body">
        <MarkdownView text={summary.content} />
        <p className="law-chat__summary-foot">
          <span>{t.explain}</span>
          <Button
            size="sm"
            disabled={onRemove === null}
            onClick={() => {
              setError(null);
              void onRemove?.().catch(setError);
            }}
          >
            {t.remove}
          </Button>
        </p>
        {error !== null && (
          <p className="law-workspace__error" role="alert">
            {rejectionReason(error, i18n)}
          </p>
        )}
      </div>
    </details>
  );
}
