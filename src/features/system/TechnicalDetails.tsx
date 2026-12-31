/**
 * Diagnóstico › Detalles técnicos (T6, solo Avanzado): lo que antes era la
 * rejilla del panel del supervisor. Estado, generación, proceso, perfil,
 * tiempo en marcha, código de salida, servicio de Strata y contadores, tal
 * cual los da el backend; lo que no se conoce se declara.
 */

import { useEffect, useRef, useState } from "react";
import { CircleAlert, RefreshCw } from "lucide-react";
import { Badge, Button, Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { formatClockTime } from "../../lib/format";
import { describeRejection } from "../../lib/profiles";
import { strataServiceStatus, type StrataServiceStatusDto } from "../../lib/strataService";
import { isSpeedTestRun } from "../../lib/speedTest";
import { SUPERVISOR_STATE_VARIANT, formatUptime } from "../../lib/supervisor";
import { SUPERVISOR_WATCH_DEADLINE_MS, useSupervisorStatus } from "../../lib/supervisorStatus";
import { uiText } from "../../lib/uiText";
import { useMounted } from "../engine-studio/guided/useMounted";
import { useKnownProfiles } from "../engine-studio/useKnownProfiles";

/** Último modelo y puerto declarados por el ciclo de vida de Strata (eventos
 *  reales que conserva el backend; `null` = ninguno, no se adivina). */
function lifecycle(status: StrataServiceStatusDto): { modelId: string | null; port: number | null } {
  let modelId: string | null = null;
  let port: number | null = null;
  for (const event of status.lifecycle?.events ?? []) {
    if ((event.event === "ready" || event.event === "starting") && event.modelId !== null) {
      modelId = event.modelId;
    }
    if (event.event === "ready" && event.boundPort !== null) port = event.boundPort;
  }
  return { modelId, port };
}

function Item({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="law-engine__status-item">
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

export function TechnicalDetails() {
  const i18n = useI18n();
  const t = i18n.t.supervisor;
  const stateLabel = i18n.t.engines.supervisorState;
  const mounted = useMounted();
  const { status, loading, unsupported, checkedAtMs, pollExhausted, refresh } = useSupervisorStatus();
  const known = useKnownProfiles(!unsupported);
  const [service, setService] = useState<StrataServiceStatusDto | null>(null);
  const [serviceError, setServiceError] = useState<string | null>(null);
  const sequence = useRef(0);

  // Con una ejecución viva se pregunta al servicio qué motor es (solo lectura).
  const active = status?.active === true;
  useEffect(() => {
    const mine = ++sequence.current;
    if (!active) {
      setService(null);
      setServiceError(null);
      return;
    }
    strataServiceStatus()
      .then((answer) => {
        if (mine !== sequence.current || !mounted.current) return;
        setService(answer);
        setServiceError(null);
      })
      .catch((reason) => {
        if (mine !== sequence.current || !mounted.current) return;
        setService(null);
        setServiceError(describeRejection(reason, i18n));
      });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, status?.state, status?.profileId]);

  if (unsupported || status === null) return null;
  const runProfile =
    status.profileId === null ? null : (known.profiles.find((item) => item.id === status.profileId) ?? null);
  const strata = service?.engine === "strata" ? service : null;
  const declared = strata === null ? null : lifecycle(strata);

  return (
    <Card
      className="law-supervisor"
      title={t.title}
      description={t.description}
      actions={
        <>
          <Button
            variant="secondary"
            size="sm"
            disabled={loading}
            onClick={() => {
              void refresh();
              void known.reload();
            }}
            icon={<RefreshCw size={14} aria-hidden="true" />}
          >
            {loading ? t.querying : t.refresh}
          </Button>
          <Badge variant={SUPERVISOR_STATE_VARIANT[status.state]} dot>
            {stateLabel[status.state]}
          </Badge>
        </>
      }
    >
      {pollExhausted && (
        <p className="law-supervisor__hint" role="status">
          <CircleAlert size={14} aria-hidden="true" />
          {t.watchExhausted(SUPERVISOR_WATCH_DEADLINE_MS / 1000)}
        </p>
      )}
      <dl className="law-engine__status">
        <Item label={t.state}>{stateLabel[status.state]}</Item>
        <Item label={t.generation}>{status.generation}</Item>
        <Item label={t.pid}>{status.pid ?? "—"}</Item>
        <Item label={t.runProfile}>
          {status.profileId === null
            ? "—"
            : isSpeedTestRun(status)
              ? i18n.t.system.speedTest
              : strata !== null
                ? t.strataProfile(strata.profileId ?? status.profileId)
                : runProfile !== null
                  ? `${runProfile.name || runProfile.id} (${runProfile.id})`
                  : active && service === null && serviceError === null
                    ? t.queryingService
                    : t.profileGone(status.profileId)}
        </Item>
        <Item label={t.uptime}>{formatUptime(status.uptimeMs) ?? "—"}</Item>
        <Item label={t.lastExitCode}>{status.exitCode ?? "—"}</Item>
        <Item label={t.queried}>
          {checkedAtMs === null ? t.neverChecked : formatClockTime(checkedAtMs, i18n.language)}
        </Item>
      </dl>

      {strata !== null && declared !== null && (
        <dl className="law-supervisor__strata" role="status">
          <Item label={t.serviceEngine}>Strata</Item>
          <Item label={t.model}>{declared.modelId ?? i18n.t.common.notAvailable}</Item>
          <Item label={t.port}>{declared.port ?? "—"}</Item>
          <Item label={t.state}>{stateLabel[strata.state]}</Item>
        </dl>
      )}
      {serviceError !== null && <p className="law-engine__hint">{t.strataServiceFailed(serviceError)}</p>}

      {status.lastError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {uiText(status.lastError, i18n)}
        </p>
      )}

      <dl className="law-supervisor__counters">
        <Item label={t.startsAccepted}>{status.startRequests}</Item>
        <Item label={t.stops}>{status.stopRequests}</Item>
        <Item label={t.restarts}>{status.restartRequests}</Item>
        <Item label={t.timesReady}>{status.readyCount}</Item>
        <Item label={t.unexpectedEnds}>{status.unexpectedTerminations}</Item>
      </dl>
    </Card>
  );
}
