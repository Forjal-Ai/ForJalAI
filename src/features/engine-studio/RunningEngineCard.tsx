/**
 * Lo que está en marcha, en Motores (Sencillo y Avanzado). Parado no sale nada: «Tu motor»
 * está en el Chat y en Programar desde T10 (fase 2), porque aquí se confundía con los
 * perfiles.
 *
 * - En marcha: motor, modelo y estado llano (Arrancando… / Cargando el
 *   modelo… / Listo / Deteniendo…) con «Abrir chat» y «Detener».
 * - Fallo de arranque: frase llana + «Reintentar» / «Detener» /
 *   «Configurar otro modelo» (vista compartida con el asistente).
 *
 * Solo muestra datos de la ejecución en marcha (nunca de otro motor).
 */

import { CircleAlert, Square } from "lucide-react";
import { Badge, Button } from "../../components";
import type { PageId } from "../../pages";
import { isTransitionState } from "../../lib/supervisor";
import { guidedEngineLabel } from "../../lib/strataGuided";
import { engineWithVersion } from "../../lib/engineDisplay";
import { LaunchFailure } from "./guided/LaunchFailure";
import { usePreferences } from "../../lib/preferences";
import { RUNNING_STATE_VARIANT, type RunningEngine } from "./useRunningEngine";
import { useI18n } from "../../i18n/I18nProvider";

export interface RunningEngineCardProps {
  running: RunningEngine;
  navigate: (id: PageId) => void;
  /** ¿El asistente está abierto debajo? (entonces no se repite su botón). */
  wizardOpen: boolean;
  onConfigureOther: () => void;
}

export function RunningEngineCard({
  running,
  navigate,
  wizardOpen,
  onConfigureOther,
}: RunningEngineCardProps) {
  const { userMode } = usePreferences();
  const simple = userMode !== "advanced";
  const i18n = useI18n();
  const t = i18n.t.engines;
  if (!running.supported) return null;

  const stopErrorLine =
    running.stopError !== null ? (
      <p className="law-engine__error" role="alert">
        <CircleAlert size={14} aria-hidden="true" />
        {i18n.t.guided.stopFailed(running.stopError)}
      </p>
    ) : null;

  // ── Una prueba de velocidad: se sigue y se cancela en Pruebas de velocidad ─────
  if (running.testing) {
    return (
      <section className="law-running" aria-label={t.runningNow}>
        <p className="law-running__what">{t.speedTest}</p>
        <Button size="sm" onClick={() => navigate("benchmark")}>
          {t.seeSpeedTest}
        </Button>
      </section>
    );
  }

  // ── En marcha ─────────────────────────────────────────────────────────
  if (running.active) {
    const plain = running.plainState ?? "checking";
    const watchExhausted = running.pollExhausted && isTransitionState(running.state);
    return (
      <section className="law-running" aria-label={t.runningNow}>
        <div className="law-running__what">
          <span className="law-running__title">
            {t.runningNow}
            <Badge variant={RUNNING_STATE_VARIANT[plain]} dot>
              {t.runningState[plain]}
            </Badge>
          </span>
          <strong className="law-running__model">{running.modelLabel ?? t.unidentified}</strong>
          <span className="law-running__engine">
            {running.engine !== null
              ? engineWithVersion(guidedEngineLabel(running.engine), running.engineVersion)
              : t.unidentified}
          </span>
        </div>
        <div className="law-running__actions">
          <Button variant="primary" size="sm" onClick={() => navigate("playground")}>
            {t.openChat}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void running.stop()}
            icon={<Square size={14} aria-hidden="true" />}
          >
            {i18n.t.guided.stop}
          </Button>
        </div>
        {watchExhausted && (
          <p className="law-engine__hint" role="status">
            <CircleAlert size={14} aria-hidden="true" />
            {t.slowStart}
          </p>
        )}
        {stopErrorLine}
      </section>
    );
  }

  // ── Fallo de arranque ─────────────────────────────────────────────────
  if (running.failure !== null && !wizardOpen) {
    const target = running.retryTarget;
    return (
      <LaunchFailure
        failure={running.failure}
        profileId={target?.profileId ?? null}
        simple={simple}
        launching={running.starting}
        stopError={running.stopError}
        title={t.yourEngineFailed}
        changeLabel={t.configureOther}
        onRetry={() => {
          if (target !== null) void running.start(target);
        }}
        onStop={() => void running.stop()}
        onChange={() => {
          running.dismissFailure();
          onConfigureOther();
        }}
      />
    );
  }

  // ── Parado ────────────────────────────────────────────────────────────
  return stopErrorLine;
}
