/**
 * Pruebas de velocidad (T7, fase 3; sección propia desde la 5b de T6): afinar una
 * configuración para este equipo (T12), medirla, compararla con otra y ver los
 * resultados. Rendimiento se queda con la velocidad de las respuestas de verdad.
 */
import { PageHeader } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { PageId } from "../../pages";
import { SpeedTestCard } from "./SpeedTestCard";
import { TuneUpCard } from "./TuneUpCard";
import "../engine-studio/engine-studio.css";
import "./performance.css";

export function SpeedTestPage({ navigate }: { navigate: (id: PageId) => void }) {
  const { t } = useI18n();
  return (
    <div className="law-engine">
      <PageHeader description={t.performance.test.pageDescription} />
      <TuneUpCard />
      <SpeedTestCard navigate={navigate} />
    </div>
  );
}
