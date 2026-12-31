/**
 * Model Studio (T5): los modelos, separados de los motores. Tres pestañas:
 * «Mis modelos» (fase 2), «Catálogo» (fase 3) y «Descargas» (parte adelantada
 * de la fase 4: lo que está en curso o acaba de terminar).
 *
 * «Empezar con este» reutiliza el recorrido de «Instalar y empezar» (T2) con
 * el candidato que da Rust para ESA fila. El recorrido es global
 * (`DownloadsProvider`): salir de la página no lo detiene, y al volver se ve
 * en «Descargas».
 */

import { useEffect, useState } from "react";
import { Download, Wand2 } from "lucide-react";
import { Button, Card, EmptyState, PageHeader, Tabs } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { usePreferences } from "../../lib/preferences";
import type { CandidateDto } from "../../lib/recommender";
import type { InventoryModelDto } from "../../lib/modelInventory";
import type { PageId } from "../../pages";
import { DownloadNotice } from "../downloads/DownloadNotice";
import { useDownloads, type ModelsTab } from "../downloads/DownloadsProvider";
import { useTuneOffer } from "../performance/useTuneOffer";
import { InstallProgress } from "../start/InstallProgress";
import { candidateTitle } from "../start/RecommendationView";
import { Catalog } from "./Catalog";
import { MyModels } from "./MyModels";
import { PendingDownloads } from "./PendingDownloads";
import "../engine-studio/engine-studio.css";
import "../start/start.css";
import "./model-studio.css";

export function ModelStudio({ navigate }: { navigate: (id: PageId) => void }) {
  const i18n = useI18n();
  const t = i18n.t.models;
  const { userMode } = usePreferences();
  const simple = userMode !== "advanced";
  const downloads = useDownloads();
  const { candidate, flow, active, last, tabRequested, tabOpened } = downloads;
  const tune = useTuneOffer(candidate?.engineId, navigate, downloads.close);
  // Con algo en curso se abre por «Descargas»: es lo que se viene a ver.
  const [tab, setTab] = useState<ModelsTab>(() =>
    candidate !== null || active !== null ? "downloads" : "mine",
  );
  /** Pestaña desde la que se abrió el recorrido: «Atrás» vuelve a ella. */
  const [origin, setOrigin] = useState<ModelsTab>("mine");
  /** Se quiso empezar otro con este en marcha. */
  const [busyWith, setBusyWith] = useState<CandidateDto | null>(null);
  const [assistantFor, setAssistantFor] = useState<InventoryModelDto | null>(null);

  useEffect(() => {
    if (tabRequested === null) return;
    setTab(tabRequested);
    tabOpened();
  }, [tabRequested, tabOpened]);

  const start = (next: CandidateDto) => {
    // Con otro recorrido en marcha no se empieza un segundo: se dice cuál.
    setBusyWith(downloads.start(next) ? null : candidate);
    setOrigin(tab);
    setTab("downloads");
  };

  return (
    <div className="law-engine law-model-studio">
      <PageHeader
        description={simple ? t.descriptionSimple : t.descriptionAdvanced}
      />

      <Tabs
        tabs={[
          { id: "mine", label: t.tabs.mine },
          { id: "catalog", label: t.tabs.catalog },
          { id: "downloads", label: t.tabs.downloads },
        ]}
        activeId={tab}
        onActiveChange={(id) => setTab(id as ModelsTab)}
      >
        {tab === "mine" && (
          <>
            {assistantFor !== null && (
              <Card className="law-model-studio__assistant">
                <p>
                  {assistantFor.engine === "llama-cpp"
                    ? t.llamaProfileHint(assistantFor.path)
                    : t.assistantHint(assistantFor.path)}
                </p>
                <div className="law-model__actions">
                  <Button
                    size="sm"
                    variant="primary"
                    icon={<Wand2 size={14} />}
                    onClick={() => navigate("engine-studio")}
                  >
                    {i18n.t.nav["engine-studio"]}
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => setAssistantFor(null)}>
                    {t.confirm.cancel}
                  </Button>
                </div>
              </Card>
            )}
            <MyModels
              simple={simple}
              onStart={(model) => model.candidate !== null && start(model.candidate)}
              onAssistant={setAssistantFor}
            />
          </>
        )}
        {tab === "catalog" && <Catalog simple={simple} onStart={start} />}
        {tab === "downloads" && (
          <div className="law-models">
            {busyWith !== null && flow.phase === "running" && (
              <div className="law-models__notice law-models__notice--ok" role="status">
                <p>{i18n.t.downloads.busy(candidateTitle(busyWith, simple, i18n))}</p>
              </div>
            )}
            {candidate !== null && (
              <InstallProgress
                flow={flow}
                simple={simple}
                title={i18n.t.start.installTitle(candidateTitle(candidate, simple, i18n))}
                onOpenChat={() => {
                  downloads.close();
                  navigate("playground");
                }}
                onBack={() => {
                  downloads.close();
                  setTab(origin);
                }}
                onTune={tune}
              />
            )}
            {/* La descarga del propio recorrido ya se ve en su tarjeta. */}
            {(candidate === null ||
              (active !== null && active.target.variantId !== candidate.variantId)) && (
              <DownloadNotice />
            )}
            {candidate === null && active === null && last === null && (
              <Card>
                <EmptyState
                  icon={<Download size={32} />}
                  title={i18n.t.downloads.emptyTitle}
                  description={i18n.t.downloads.emptyDescription}
                />
              </Card>
            )}
            <PendingDownloads simple={simple} onContinue={() => setOrigin("downloads")} />
          </div>
        )}
      </Tabs>
    </div>
  );
}
