/**
 * Fallo de arranque: frase llana + detalle técnico (avanzado) + reintento.
 * El diagnóstico existente (`managed_run_diagnostics`) aporta el detalle;
 * para Strata, la frase llana la compone el backend (`failure.phrase`).
 */

import { CircleAlert, RotateCcw, Square } from "lucide-react";
import { Badge, Button, Card } from "../../../components";
import {
  diagnosticsDetailLines,
  diagnosticsSimpleLines,
  managedRunLogsDetailLines,
} from "../../../lib/supervisor";
import type { Failure } from "./labels";
import { useI18n } from "../../../i18n/I18nProvider";
import { uiText } from "../../../lib/uiText";
import { SlowStartAsk } from "../SlowStartAsk";

export interface LaunchFailureProps {
  failure: Failure;
  /** Lo que se quería arrancar. */
  profileId: string | null;
  simple: boolean;
  launching: boolean;
  stopError: string | null;
  onRetry: () => void;
  onStop: () => void;
  onChange: () => void;
  /** Título de la tarjeta (el asistente y «Tu motor» la reutilizan). */
  title?: string;
  /** Texto del botón que vuelve a la configuración. */
  changeLabel?: string;
}

export function LaunchFailure({
  failure,
  profileId,
  simple,
  launching,
  stopError,
  onRetry,
  onStop,
  onChange,
  title,
  changeLabel,
}: LaunchFailureProps) {
  const i18n = useI18n();
  const t = i18n.t.guided;
  const change = (
    <Button variant="ghost" size="sm" onClick={onChange}>
      {changeLabel ?? t.failureChange}
    </Button>
  );
  if (failure.slow !== null && profileId !== null) {
    return (
      <Card className="law-guided" title={t.slowTitle}>
        <SlowStartAsk
          slow={{ profileId, warning: failure.slow }}
          reason={failure.message}
          shortage={failure.shortage}
          busy={launching}
          onAnyway={onRetry}
        >
          {change}
        </SlowStartAsk>
      </Card>
    );
  }
  const simpleLines =
    failure.diagnostics !== null ? diagnosticsSimpleLines(failure.diagnostics, i18n) : null;
  const detailLines =
    failure.diagnostics !== null ? diagnosticsDetailLines(failure.diagnostics, i18n) : null;
  // Las ÚLTIMAS líneas reales del registro de la ejecución (saneadas y
  // redactadas) para el modo avanzado; el diagnóstico las cita por
  // secuencia pero no lleva el texto.
  const logLines = failure.logs !== null ? managedRunLogsDetailLines(failure.logs, i18n) : null;
  return (
    <Card
      className="law-guided law-guided--failed"
      title={title ?? t.failureTitle}
      description={t.failureDescription}
      actions={
        <Badge variant="danger" dot>
          {t.failureBadge}
        </Badge>
      }
    >
      <p className="law-engine__error" role="alert">
        <CircleAlert size={14} aria-hidden="true" />
        {failure.message}
        {failure.code !== null ? t.codeSuffix(failure.code) : ""}
      </p>
      {/* Strata: fase y código de salida del fallo (detalle de AVANZADO; el
          sencillo recibe la frase llana de arriba). */}
      {!simple && (failure.strataPhase !== null || failure.strataExitCode !== null) && (
        <p className="law-engine__hint">
          {t.strataEnded(failure.strataPhase, failure.strataExitCode)}
        </p>
      )}
      {failure.issues.length > 0 && !simple && (
        <ul className="law-guided__issues">
          {failure.issues.map((issue, index) => (
            <li key={`${issue.field}-${index}`}>
              <strong>{issue.field}</strong>: {uiText(issue.message, i18n)}
            </li>
          ))}
        </ul>
      )}
      {failure.diagnosticsError !== null && (
        <p className="law-engine__hint">
          {t.diagnosticsUnreadable(failure.diagnosticsError)}
        </p>
      )}
      {failure.logsError !== null && (
        <p className="law-engine__hint">
          {t.logsUnreadable(failure.logsError)}
        </p>
      )}
      {simpleLines !== null && (
        <ul className="law-guided__simple">
          {simpleLines.map((line, index) => (
            <li key={index}>{line}</li>
          ))}
        </ul>
      )}
      {!simple && detailLines !== null && (
        <details className="law-guided__detail">
          <summary>{t.diagnosticsDetail}</summary>
          <ul>
            {detailLines.map((line, index) => (
              <li key={index}>{line}</li>
            ))}
          </ul>
        </details>
      )}
      {/* Lo que el motor dijo DE VERDAD (stdout/stderr reales, ya saneados
          y redactados por el backend). */}
      {!simple && logLines !== null && (
        <details className="law-guided__detail">
          <summary>{t.lastLogLines}</summary>
          <ul>
            {logLines.map((line, index) => (
              <li key={index}>{line}</li>
            ))}
          </ul>
        </details>
      )}
      <div className="law-guided__buttons">
        <Button
          variant="primary"
          size="sm"
          disabled={launching}
          onClick={onRetry}
          icon={<RotateCcw size={14} aria-hidden="true" />}
        >
          {launching ? t.starting : t.retry}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          onClick={onStop}
          icon={<Square size={14} aria-hidden="true" />}
        >
          {t.stop}
        </Button>
        {change}
      </div>
      {stopError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.stopFailed(stopError)}
        </p>
      )}
    </Card>
  );
}
