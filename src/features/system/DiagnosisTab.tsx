/**
 * Sistema › Diagnóstico (T6): qué pasa con el motor y con la tarjeta, en
 * frases; «Detener» y «Reiniciar»; y el informe para soporte. Lo técnico
 * (proceso, contadores, servicio, modelos cargados) va plegado y solo en
 * Avanzado.
 *
 * Cada frase sale de una lectura real: el supervisor, el sondeo del equipo,
 * la consulta al puerto configurado y los registros de la última ejecución.
 * Lo que no se pudo comprobar se dice.
 */

import { useCallback, useEffect, useState } from "react";
import { CircleAlert, RefreshCw, RotateCw, Square } from "lucide-react";
import { Button, Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { useEngineStatus } from "../../lib/engineStatus";
import { useManagedEngineStatus } from "../../lib/managedEngineStatus";
import { usePreferences } from "../../lib/preferences";
import { describeRejection } from "../../lib/profiles";
import {
  asSupervisorError,
  diagnosticsSimpleLines,
  isTransitionState,
  managedRunDiagnostics,
  type ManagedRunDiagnosticsDto,
  type SupervisorCommandErrorDto,
} from "../../lib/supervisor";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { uiText } from "../../lib/uiText";
import { systemFactsGet, type SystemFactsDto } from "../../lib/systemFacts";
import { CollapsibleSection } from "../engine-studio/CollapsibleSection";
import { CommandRejection } from "../engine-studio/CommandRejection";
import { useMounted } from "../engine-studio/guided/useMounted";
import { useRunningEngine } from "../engine-studio/useRunningEngine";
import { FindingList } from "./FindingList";
import { driverFinding, engineFinding, type Finding } from "./findings";
import { LoadedModelsCard } from "./LoadedModelsCard";
import { ManagedServiceCard } from "./ManagedServiceCard";
import { SupportReport } from "./SupportReport";
import { TechnicalDetails } from "./TechnicalDetails";

export function DiagnosisTab() {
  const i18n = useI18n();
  const t = i18n.t.system;
  const advanced = usePreferences().userMode === "advanced";
  const desktop = isTauriRuntime();
  const mounted = useMounted();
  const supervisor = useSupervisorStatus();
  const { status, refresh: refreshStatus, command } = supervisor;
  const { result: external, refresh: refreshExternal } = useEngineStatus();
  const managed = useManagedEngineStatus();
  const running = useRunningEngine();

  const [facts, setFacts] = useState<SystemFactsDto | null>(null);
  const [factsError, setFactsError] = useState<unknown>(null);
  const [report, setReport] = useState<ManagedRunDiagnosticsDto | null>(null);
  const [reportError, setReportError] = useState<unknown>(null);
  const [checking, setChecking] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const [rejection, setRejection] = useState<SupervisorCommandErrorDto | null>(null);
  const [detailOpen, setDetailOpen] = useState(false);

  const readFacts = useCallback(
    async (again: boolean) => {
      try {
        const { facts: next } = await systemFactsGet(again);
        if (!mounted.current) return;
        setFacts(next);
        setFactsError(null);
      } catch (reason) {
        if (!mounted.current) return;
        setFacts(null);
        setFactsError(reason);
      }
    },
    [mounted],
  );
  const readRun = useCallback(async () => {
    try {
      const next = await managedRunDiagnostics();
      if (!mounted.current) return;
      setReport(next);
      setReportError(null);
    } catch (reason) {
      if (!mounted.current) return;
      setReport(null);
      setReportError(reason);
    }
  }, [mounted]);

  // Al entrar: lo que pudo cambiar mientras no se miraba. Sin sondeo.
  useEffect(() => {
    if (!desktop) return;
    void refreshStatus();
    void refreshExternal();
    void readFacts(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [desktop]);
  // Los registros se vuelven a mirar cuando cambia la ejecución.
  const runKey = `${status?.generation ?? 0}:${status?.state ?? ""}`;
  useEffect(() => {
    if (desktop) void readRun();
  }, [desktop, runKey, readRun]);

  const recheck = async () => {
    setChecking(true);
    await Promise.all([refreshStatus(), refreshExternal(), readFacts(true), readRun()]);
    if (mounted.current) setChecking(false);
  };

  const restart = async (profileId: string) => {
    setRestarting(true);
    setRejection(null);
    try {
      await command("restart", profileId);
    } catch (reason) {
      if (mounted.current) {
        setRejection(
          asSupervisorError(reason, i18n) ?? {
            code: "unexpected",
            message: { code: "common.data.literal", params: { text: describeRejection(reason, i18n) } },
            issues: [],
          },
        );
      }
    } finally {
      if (mounted.current) setRestarting(false);
    }
  };

  // El tiempo en marcha se leyó hace un rato: se le suma lo que ha pasado.
  const upMs =
    status?.uptimeMs == null
      ? null
      : status.uptimeMs + Math.max(0, Date.now() - (supervisor.checkedAtMs ?? Date.now()));

  const findings: Finding[] = [];
  if (status !== null) findings.push(
      engineFinding(running, upMs, status.lastError === null ? null : uiText(status.lastError, i18n), i18n),
    );
  if (supervisor.error !== null) findings.push({ tone: "error", text: supervisor.error });
  // Que Windows la vea no quita que rechace el trabajo: entonces manda lo que dijo el motor.
  const hung = report?.findings.some(({ code }) => code === "CARD_NOT_RESPONDING") === true;
  if (facts !== null && !hung) findings.push(driverFinding(facts, i18n));
  if (factsError !== null) {
    findings.push({ tone: "warning", text: i18n.t.engines.probeFailed(errorText(factsError, i18n)) });
  }
  // Un motor ajeno: el que responde en el puerto configurado y no es el nuestro.
  const managedPort = managed.result?.port ?? null;
  if (
    external?.reachable === true &&
    (status?.active !== true || (managedPort !== null && !external.url.endsWith(`:${managedPort}`)))
  ) {
    findings.push({
      tone: "warning",
      text: advanced ? t.externalEngineAt(external.url) : t.externalEngine,
    });
  }
  if (report !== null && report.findings.length > 0) {
    if (advanced) {
      for (const text of diagnosticsSimpleLines(report, i18n)) findings.push({ tone: "warning", text });
    } else {
      // Sencillo: una frase llana por tipo de fallo (las recomendaciones del
      // diagnóstico citan comandos y PID), y dónde está el detalle.
      for (const code of new Set(report.findings.map((finding) => finding.code))) {
        const text = t.logFinding[code];
        // El fallo del arranque puede haberlo dicho ya.
        if (!findings.some((said) => said.text.includes(text))) {
          findings.push({ tone: "warning", text });
        }
      }
      findings.push({ tone: "info", text: t.logFindingHelp });
    }
  } else if (report !== null && report.generation > 0) {
    findings.push(
      report.bufferDiscontinuity || report.snapshotCapped
        ? { tone: "info", text: t.logsIncomplete }
        : { tone: "info", text: t.logsClean },
    );
  }
  if (reportError !== null) {
    findings.push({
      tone: "warning",
      text: i18n.t.guided.diagnosticsUnreadable(errorText(reportError, i18n)),
    });
  }

  const profileId = status?.profileId ?? null;
  const tones = new Set(findings.map(({ tone }) => tone));
  const verdict = tones.has("error")
    ? t.verdict.error
    : tones.has("warning")
      ? t.verdict.warning
      : t.verdict.ok;
  return (
    <>
      <Card
        className="law-diagnosis"
        title={t.statusTitle}
        description={checking || findings.length === 0 ? t.statusDescription : verdict}
        actions={
          <Button
            variant="secondary"
            size="sm"
            disabled={checking || !desktop}
            onClick={() => void recheck()}
            icon={<RefreshCw size={14} aria-hidden="true" />}
          >
            {checking ? t.rechecking : t.recheck}
          </Button>
        }
      >
        {!desktop ? (
          <p className="law-engine__hint">{i18n.t.supervisor.unavailableDescription}</p>
        ) : findings.length === 0 ? (
          <p className="law-engine__hint">{t.rechecking}</p>
        ) : (
          <FindingList findings={findings} label={t.statusTitle} />
        )}
        {running.active && (
          <div className="law-guided__buttons">
            <Button
              variant="secondary"
              size="sm"
              disabled={restarting || running.state === "stopping"}
              onClick={() => void running.stop()}
              icon={<Square size={14} aria-hidden="true" />}
            >
              {i18n.t.supervisor.stop}
            </Button>
            {/* El reinicio del backend es de Basalt. */}
            {running.engine === "basalt" && profileId !== null && (
              <Button
                variant="secondary"
                size="sm"
                disabled={restarting || isTransitionState(running.state)}
                onClick={() => void restart(profileId)}
                icon={<RotateCw size={14} aria-hidden="true" />}
              >
                {restarting ? i18n.t.engines.supervisorAction.restart : i18n.t.supervisor.restart}
              </Button>
            )}
          </div>
        )}
        {running.stopError !== null && (
          <p className="law-engine__error" role="alert">
            <CircleAlert size={14} aria-hidden="true" />
            {i18n.t.guided.stopFailed(running.stopError)}
          </p>
        )}
        {rejection !== null && <CommandRejection error={rejection} />}
      </Card>

      <SupportReport />

      {advanced && (
        <CollapsibleSection
          title={t.technical}
          summary={t.technicalSummary}
          open={detailOpen}
          onToggle={() => setDetailOpen((open) => !open)}
        >
          <TechnicalDetails />
          <ManagedServiceCard />
          <LoadedModelsCard />
        </CollapsibleSection>
      )}
    </>
  );
}
