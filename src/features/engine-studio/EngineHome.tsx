/**
 * Cabecera de Motores (Sencillo y Avanzado): lo que está en marcha, si hay algo, y, debajo,
 * el asistente «Configurar y arrancar» cuando procede.
 *
 * El asistente está abierto si NO hay motor en marcha y (no hay un último
 * perfil que ofrecer o se pulsó «Configurar otro modelo»); con último perfil
 * se puede volver a cerrar. Una ejecución que pasa a estar activa cierra esa
 * sesión de configuración: la ejecución se ve arriba.
 *
 * Entre los dos, el motor elegido en el desplegable (`EnginePanel`), siempre a
 * la vista. El asistente parte de ese motor y es el mismo para los tres.
 */

import { useEffect, useRef } from "react";
import { Sparkles } from "lucide-react";
import { Button } from "../../components";
import type { PageId } from "../../pages";
import { EnginePanel } from "./EnginePanel";
import { GuidedSetup } from "./guided/GuidedSetup";
import { RunningEngineCard } from "./RunningEngineCard";
import { UnreadableProfiles } from "./UnreadableProfiles";
import { useEngineChoice } from "./useEngineChoice";
import { useRunningEngine } from "./useRunningEngine";
import type { EngineOffersState } from "./useEngineOffers";
import { useI18n } from "../../i18n/I18nProvider";
import { useKeptState } from "../../lib/keptState";

export interface EngineHomeProps {
  navigate: (id: PageId) => void;
  offers: EngineOffersState;
  /** Cada incremento: cambiaron las instalaciones que lista el paso 1. */
  installSignal?: number;
}

export function EngineHome({ navigate, offers, installSignal = 0 }: EngineHomeProps) {
  const running = useRunningEngine();
  const t = useI18n().t.engines;
  const choice = useEngineChoice(offers.supported ? offers.rows : null);
  const [configuring, setConfiguring] = useKeptState("engines.configuring", false);
  const wizard = useRef<HTMLDivElement>(null);
  const configure = () => setConfiguring(true);
  useEffect(() => {
    if (running.active) setConfiguring(false);
  }, [running.active]);

  const wizardOpen =
    !running.active &&
    running.lastProfileResolved &&
    (running.lastProfile === null || configuring);
  // Queda debajo del motor elegido: al pedirlo se lleva la vista hasta él.
  useEffect(() => {
    if (configuring && wizardOpen) wizard.current?.scrollIntoView?.({ block: "nearest" });
  }, [configuring, wizardOpen]);

  return (
    <>
      <RunningEngineCard
        running={running}
        navigate={navigate}
        wizardOpen={wizardOpen}
        onConfigureOther={configure}
      />
      <UnreadableProfiles profiles={running.unreadable} runningId={running.runningId} />
      <EnginePanel
        offers={offers}
        choice={choice}
        onConfigure={running.active || wizardOpen ? null : configure}
        onOpenSpeedTests={() => navigate("benchmark")}
      />
      {/* T2 — Vuelta al cuestionario de «Empezar». */}
      <div className="law-guided__buttons">
        <Button
          variant="ghost"
          size="sm"
          icon={<Sparkles size={14} aria-hidden="true" />}
          onClick={() => navigate("start")}
        >
          {t.pickByUse}
        </Button>
      </div>
      {wizardOpen && (
        <div ref={wizard}>
          {running.lastProfile !== null && (
            <div className="law-guided__buttons law-engines__close">
              <Button size="sm" variant="ghost" onClick={() => setConfiguring(false)}>
                {t.closeWizard}
              </Button>
            </div>
          )}
          <GuidedSetup
            engine={choice.selectedId}
            installSignal={installSignal}
            onOpenModels={() => navigate("model-studio")}
          />
        </div>
      )}
    </>
  );
}
