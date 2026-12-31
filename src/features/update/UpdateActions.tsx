/**
 * Actualizar, lo mismo en el aviso de la esquina y en Ajustes: el botón, cómo va la descarga y, si
 * algo falla, por qué. Si esta copia no se puede actualizar sola, lleva a su página.
 */
import type { ReactNode } from "react";
import { CircleAlert, Download, ExternalLink } from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { formatSize } from "../workspace/attachments";
import { OpenPageButton } from "../settings/OpenPageButton";
import type { AppUpdate } from "./UpdateProvider";
import "./update.css";

export function UpdateActions({ update, children }: { update: AppUpdate; children?: ReactNode }) {
  const { t: all, language } = useI18n();
  const t = all.notices.update;
  const { about, step, wait } = update;
  const size = (bytes: number) => formatSize(bytes, language);
  if (step.kind === "closing") return <p role="status">{t.closing}</p>;
  if (step.kind === "downloading") {
    const { received, total } = step;
    return (
      <div className="law-update__progress">
        <p role="status">{t.downloading(size(received), size(total))}</p>
        <progress value={received} max={Math.max(total, 1)} aria-label={t.title} />
        <Button size="sm" onClick={update.cancel}>
          {all.common.cancel}
        </Button>
      </div>
    );
  }
  const byHand = about.newer?.setupBytes === null;
  return (
    <>
      {step.kind === "failed" && (
        <p className="law-update__problem" role="alert">
          <CircleAlert size={14} aria-hidden="true" /> {step.message}
        </p>
      )}
      {wait !== null && !byHand && <p>{wait === "answer" ? t.waitAnswer : t.waitDownload}</p>}
      <div className="law-update__actions">
        {byHand ? (
          <OpenPageButton
            page="download"
            variant="primary"
            icon={<ExternalLink size={14} aria-hidden="true" />}
          >
            {t.page}
          </OpenPageButton>
        ) : (
          <>
            <Button
              size="sm"
              variant="primary"
              disabled={wait !== null}
              icon={<Download size={14} aria-hidden="true" />}
              onClick={update.install}
            >
              {step.kind === "failed" ? all.common.retry : t.install}
            </Button>
            <OpenPageButton page="download" icon={<ExternalLink size={14} aria-hidden="true" />}>
              {t.news}
            </OpenPageButton>
          </>
        )}
        {children}
      </div>
    </>
  );
}
