/**
 * Sistema (T6): qué está pasando en el equipo (Ahora), si algo va mal y cómo
 * pedir ayuda (Diagnóstico) y, solo en Avanzado, lo que escribió el motor
 * (Registros). Cada pestaña consulta lo suyo únicamente mientras se mira.
 */

import { useState } from "react";
import { PageHeader, Tabs } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { usePreferences } from "../../lib/preferences";
import type { PageId } from "../../pages";
import { DiagnosisTab } from "./DiagnosisTab";
import { NowTab } from "./NowTab";
import { RunLogsCard } from "./RunLogsCard";
import { useAskedReport } from "./SupportReport";
import "../engine-studio/engine-studio.css";
import "./system.css";

type SystemTab = "now" | "diagnosis" | "logs";

export function SystemPage({ navigate }: { navigate: (id: PageId) => void }) {
  const t = useI18n().t.system;
  const advanced = usePreferences().userMode === "advanced";
  const [reportAsked] = useAskedReport();
  const [chosen, setChosen] = useState<SystemTab>(reportAsked ? "diagnosis" : "now");
  // «Registros» no existe en Sencillo: al cambiar de modo se vuelve a Ahora.
  const tab = chosen === "logs" && !advanced ? "now" : chosen;

  return (
    <div className="law-engine law-system">
      <PageHeader description={t.description} />
      <Tabs
        tabs={[
          { id: "now", label: t.tabs.now },
          { id: "diagnosis", label: t.tabs.diagnosis },
          ...(advanced ? [{ id: "logs", label: t.tabs.logs }] : []),
        ]}
        activeId={tab}
        onActiveChange={(id) => setChosen(id as SystemTab)}
      >
        <div className="law-system__tab">
          {tab === "now" && <NowTab navigate={navigate} />}
          {tab === "diagnosis" && <DiagnosisTab />}
          {tab === "logs" && <RunLogsCard />}
        </div>
      </Tabs>
    </div>
  );
}
