/**
 * Las conversaciones con sus cifras, y «Exportar CSV…»: avisa de que el
 * archivo lleva los títulos (D9) antes de abrir el diálogo de guardar.
 */

import { useState } from "react";
import { CircleAlert, Download } from "lucide-react";
import { Button, Card, Table, type TableColumn } from "../../components";
import { numberFormat } from "../../i18n/format";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import {
  formatDay,
  formatElapsed,
  performanceExportCsv,
  speedFigure,
  type ConversationSpeedDto,
  type CsvSavedDto,
} from "../../lib/performance";
import { usePreferences } from "../../lib/preferences";
import { useMounted } from "../engine-studio/guided/useMounted";

/** Filas a la vista hasta que se piden todas. */
export const FIRST_ROWS = 20;

type Export =
  | { kind: "idle" | "asking" | "saving" }
  | { kind: "saved"; saved: CsvSavedDto }
  | { kind: "failed"; error: unknown };

export function ConversationsCard({ conversations }: { conversations: ConversationSpeedDto[] }) {
  const i18n = useI18n();
  const t = i18n.t.performance;
  const simple = usePreferences().userMode === "simple";
  const mounted = useMounted();
  const [all, setAll] = useState(false);
  const [csv, setCsv] = useState<Export>({ kind: "idle" });

  const save = async () => {
    setCsv({ kind: "saving" });
    let next: Export;
    try {
      const saved = await performanceExportCsv(i18n);
      next = saved === null ? { kind: "idle" } : { kind: "saved", saved };
    } catch (error) {
      next = { kind: "failed", error };
    }
    if (mounted.current) setCsv(next);
  };

  /** Lo que no se guardó se dice; nunca un cero. */
  const noData = <span className="law-perf__note">{t.noData}</span>;
  const known = (value: number | null, format: (value: number) => string) =>
    value === null ? noData : format(value);
  /** En Sencillo, dos versiones de un modelo son el mismo. */
  const modelsOf = (row: ConversationSpeedDto) => [
    ...new Set(row.models.map(({ name, label }) => (simple ? name : (label ?? name)))),
  ];
  const count = numberFormat(i18n.language);
  const columns: TableColumn<ConversationSpeedDto>[] = [
    {
      key: "title",
      header: t.colTitle,
      render: (row) => <span className="law-perf__title">{row.title}</span>,
    },
    {
      key: "model",
      header: t.colModel,
      render: (row) =>
        row.models.length === 0 ? (
          noData
        ) : (
          <span className="law-perf__by">{modelsOf(row).join(", ")}</span>
        ),
    },
    {
      key: "date",
      header: t.colDate,
      render: (row) => <span className="law-perf__when">{formatDay(row.createdAtMs, i18n.language)}</span>,
    },
    {
      key: "answers",
      header: t.colAnswers,
      align: "right",
      render: (row) => (row.failed > 0 ? t.withFailed(row.answers, row.failed) : String(row.answers)),
    },
    ...(simple
      ? []
      : [
          {
            key: "tokens",
            header: t.colTokens,
            align: "right",
            render: (row) => known(row.completionTokens, (value) => count.format(value)),
          } satisfies TableColumn<ConversationSpeedDto>,
        ]),
    {
      key: "speed",
      header: t.colSpeed,
      align: "right",
      render: (row) => known(row.tokensPerSecond, (value) => speedFigure(value, simple, i18n.language)),
    },
    {
      key: "duration",
      header: t.colDuration,
      align: "right",
      render: (row) => known(row.durationMs, (value) => formatElapsed(value, i18n)),
    },
  ];
  const rows = all ? conversations : conversations.slice(0, FIRST_ROWS);
  const gaps = rows.some(
    (row) =>
      row.models.length === 0 ||
      row.tokensPerSecond === null ||
      row.durationMs === null ||
      (!simple && row.completionTokens === null),
  );
  const open = csv.kind === "asking" || csv.kind === "saving";

  return (
    <Card
      title={t.conversationsTitle}
      description={t.conversationsHint}
      actions={
        <Button
          size="sm"
          disabled={open || conversations.length === 0}
          onClick={() => setCsv({ kind: "asking" })}
          icon={<Download size={14} aria-hidden="true" />}
        >
          {t.exportCsv}
        </Button>
      }
    >
      {open && (
        <section className="law-perf__export" aria-label={t.exportTitle}>
          <p>{t.exportWarning}</p>
          <div className="law-guided__buttons">
            <Button size="sm" variant="primary" disabled={csv.kind === "saving"} onClick={() => void save()}>
              {csv.kind === "saving" ? t.saving : t.chooseFile}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={csv.kind === "saving"}
              onClick={() => setCsv({ kind: "idle" })}
            >
              {i18n.t.common.cancel}
            </Button>
          </div>
        </section>
      )}
      {csv.kind === "saved" && (
        <p className="law-perf__saved" role="status">
          {t.saved(csv.saved.conversations, csv.saved.path)}
        </p>
      )}
      {csv.kind === "failed" && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {errorText(csv.error, i18n)}
        </p>
      )}
      <div className="law-perf__table">
        <Table columns={columns} rows={rows} rowKey={(row) => row.id} />
      </div>
      {gaps && <p className="law-perf__foot">{t.noDataHint}</p>}
      {rows.length < conversations.length && (
        <Button size="sm" variant="ghost" onClick={() => setAll(true)}>
          {t.showAll(conversations.length)}
        </Button>
      )}
    </Card>
  );
}
