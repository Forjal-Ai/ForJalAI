/**
 * Rendimiento (T6, fase 4): a qué velocidad han respondido los modelos en este
 * equipo, según las respuestas guardadas. Se lee al entrar y con «Actualizar»;
 * sin respuestas, lleva al chat: nunca hay cifras ni barras de ejemplo. Las
 * pruebas de velocidad (T7) tienen su sección (`SpeedTestPage`).
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { CircleAlert, MessageSquare, RefreshCw, Timer } from "lucide-react";
import { Button, Card, EmptyState, PageHeader } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import {
  formatElapsed,
  performanceReport,
  type PerformanceReportDto,
} from "../../lib/performance";
import type { PageId } from "../../pages";
import { ConversationsCard } from "./ConversationsCard";
import { SpeedCard } from "./SpeedCard";
import "../engine-studio/engine-studio.css";
import "./performance.css";

type Load =
  | { kind: "loading" }
  | { kind: "failed"; error: unknown }
  | { kind: "ready"; report: PerformanceReportDto };

function Figure({ label, value, hints }: { label: string; value: string; hints: string[] }) {
  return (
    <div className="law-perf__figure">
      <dt>{label}</dt>
      <dd>
        <span className="law-perf__value">{value}</span>
        {hints.map((hint) => (
          <span key={hint} className="law-perf__note">
            {hint}
          </span>
        ))}
      </dd>
    </div>
  );
}

function SummaryCard({ report }: { report: PerformanceReportDto }) {
  const i18n = useI18n();
  const t = i18n.t.performance;
  const { answers, measured, failed, cancelled, promptReadMsMedian } = report.summary;
  return (
    <Card title={t.summary}>
      <dl className="law-perf__summary">
        <Figure label={t.measured} value={String(measured)} hints={[t.measuredOf(answers)]} />
        <Figure
          label={t.promptRead}
          value={promptReadMsMedian === null ? t.noData : formatElapsed(promptReadMsMedian, i18n)}
          hints={[
            ...(promptReadMsMedian === null ? [t.promptReadMissing(report.rule.minAnswers)] : []),
            t.promptReadHint,
          ]}
        />
        <Figure
          label={t.failed}
          value={String(failed)}
          hints={[t.failedHint, ...(cancelled > 0 ? [t.cancelled(cancelled)] : [])]}
        />
      </dl>
    </Card>
  );
}

export function PerformancePage({ navigate }: { navigate: (id: PageId) => void }) {
  const i18n = useI18n();
  const t = i18n.t.performance;
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  /** Solo cuenta la última lectura pedida (y ninguna tras salir). */
  const latest = useRef(0);

  const refresh = useCallback(async () => {
    const mine = ++latest.current;
    let next: Load;
    try {
      next = { kind: "ready", report: await performanceReport() };
    } catch (error) {
      next = { kind: "failed", error };
    }
    if (latest.current === mine) setLoad(next);
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    void refresh();
    return () => {
      latest.current += 1;
    };
  }, [refresh]);

  const report = load.kind === "ready" ? load.report : null;
  const empty = report !== null && report.summary.answers === 0 && report.conversations.length === 0;

  return (
    <div className="law-engine">
      <PageHeader
        description={t.description}
        actions={
          report !== null ? (
            <Button
              size="sm"
              onClick={() => void refresh()}
              icon={<RefreshCw size={14} aria-hidden="true" />}
            >
              {t.refresh}
            </Button>
          ) : undefined
        }
      />
      {load.kind === "loading" && (
        <Card>
          <p className="law-perf__plain">{isTauriRuntime() ? t.loading : t.desktopOnly}</p>
        </Card>
      )}
      {load.kind === "failed" && (
        <Card>
          <div role="alert">
            <EmptyState
              icon={<CircleAlert size={32} />}
              title={t.loadFailed}
              description={errorText(load.error, i18n)}
              action={
                <Button onClick={() => void refresh()} icon={<RefreshCw size={16} aria-hidden="true" />}>
                  {t.retry}
                </Button>
              }
            />
          </div>
        </Card>
      )}
      {empty && (
        <Card>
          <EmptyState
            icon={<Timer size={32} />}
            title={t.emptyTitle}
            description={t.emptyText}
            action={
              <Button
                variant="primary"
                onClick={() => navigate("playground")}
                icon={<MessageSquare size={16} aria-hidden="true" />}
              >
                {t.goToChat}
              </Button>
            }
          />
        </Card>
      )}
      {report !== null && !empty && (
        <>
          <SummaryCard report={report} />
          <SpeedCard report={report} />
          <ConversationsCard conversations={report.conversations} />
        </>
      )}
    </div>
  );
}
