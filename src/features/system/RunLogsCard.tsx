/**
 * Sistema › Registros (T6, solo Avanzado): lo que escribió el motor en la
 * ejecución en curso o en la última terminada, y el diagnóstico que se saca
 * de ello. Se lee al abrir la pestaña y con «Volver a leer»; nunca en bucle.
 * «Copiar» copia exactamente lo que se ve.
 */

import { useCallback, useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { Button, Card } from "../../components";
import {
  diagnosticsDetailLines,
  managedRunDiagnostics,
  managedRunLogs,
  managedRunLogsDetailLines,
  type ManagedRunDiagnosticsDto,
  type ManagedRunLogsDto,
} from "../../lib/supervisor";
import { useI18n } from "../../i18n/I18nProvider";
import { useMounted } from "../engine-studio/guided/useMounted";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { CopyButton } from "../workspace/CopyButton";

/** Líneas pedidas al registro (las más recientes). */
const LOG_LIMIT = 200;

/** Lo leído se conserva como DTO: las líneas se componen al pintar, en el
 *  idioma activo (T3b, fase 4a-2). */
interface RunLogsView {
  logs: ManagedRunLogsDto | null;
  logsError: string | null;
  diagnostics: ManagedRunDiagnosticsDto | null;
  diagnosticsError: string | null;
}

export function RunLogsCard() {
  const mounted = useMounted();
  const [reading, setReading] = useState(false);
  const [view, setView] = useState<RunLogsView | null>(null);
  const i18n = useI18n();
  const t = i18n.t.engines;
  const desktop = isTauriRuntime();
  const logLines = view?.logs != null ? managedRunLogsDetailLines(view.logs, i18n) : null;
  const diagnosticLines =
    view?.diagnostics != null ? diagnosticsDetailLines(view.diagnostics, i18n) : null;

  const read = useCallback(async () => {
    setReading(true);
    const next: RunLogsView = {
      logs: null,
      logsError: null,
      diagnostics: null,
      diagnosticsError: null,
    };
    try {
      next.logs = await managedRunLogs(LOG_LIMIT);
    } catch (rejection) {
      next.logsError = errorText(rejection, i18n);
    }
    try {
      next.diagnostics = await managedRunDiagnostics();
    } catch (rejection) {
      next.diagnosticsError = errorText(rejection, i18n);
    }
    if (!mounted.current) return;
    setView(next);
    setReading(false);
  }, [i18n, mounted]);

  // Abrir la pestaña es pedirlos: una lectura al entrar.
  useEffect(() => {
    if (desktop) void read();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [desktop]);

  const copyText = [
    ...(diagnosticLines === null ? [] : [t.diagnosis, ...diagnosticLines, ""]),
    ...(logLines === null ? [] : [t.lastLogLines, ...logLines]),
  ].join("\n");

  return (
    <Card
      className="law-run-logs"
      title={t.logsTitle}
      description={t.logsDescription}
      actions={
        <div className="law-guided__buttons">
          {view !== null && copyText !== "" && (
            <CopyButton
              text={copyText}
              ariaLabel={t.copyLogs}
              label={t.copyLogs}
              className="law-report__copy"
            />
          )}
          <Button
            variant="secondary"
            size="sm"
            disabled={reading || !desktop}
            onClick={() => void read()}
            icon={<RefreshCw size={14} aria-hidden="true" />}
          >
            {reading ? t.reading : t.rereadLogs}
          </Button>
        </div>
      }
    >
      {!desktop ? (
        <p className="law-engine__hint">{i18n.t.supervisor.unavailableDescription}</p>
      ) : view === null ? (
        <p className="law-engine__hint" role="status">
          {t.reading}
        </p>
      ) : (
        <>
          {view.diagnosticsError !== null && (
            <p className="law-engine__hint">
              {i18n.t.guided.diagnosticsUnreadable(view.diagnosticsError)}
            </p>
          )}
          {diagnosticLines !== null && (
            <details className="law-guided__detail" open>
              <summary>{t.diagnosis}</summary>
              <ul>
                {diagnosticLines.map((line, index) => (
                  <li key={index}>{line}</li>
                ))}
              </ul>
            </details>
          )}
          {view.logsError !== null && (
            <p className="law-engine__hint">
              {i18n.t.guided.logsUnreadable(view.logsError)}
            </p>
          )}
          {logLines !== null && (
            <details className="law-guided__detail" open>
              <summary>{t.lastLogLines}</summary>
              <ul className="law-run-logs__lines">
                {logLines.map((line, index) => (
                  <li key={index}>{line}</li>
                ))}
              </ul>
            </details>
          )}
        </>
      )}
    </Card>
  );
}
