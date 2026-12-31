/**
 * Motores (antes Engine Studio; T1.8, T6).
 *
 * «Tu motor», el motor elegido en el desplegable (resumen, versiones y, en
 * Avanzado, sus perfiles) y, cuando procede, el asistente «Configurar y
 * arrancar». El equipo y el supervisor están en Sistema (T6, fase 3).
 */

import { useCallback, useState } from "react";
import { PageHeader } from "../../components";
import type { PageId } from "../../pages";
import { usePreferences } from "../../lib/preferences";
import { useI18n } from "../../i18n/I18nProvider";
import { EngineHome } from "./EngineHome";
import { DownloadNotice } from "../downloads/DownloadNotice";
import { useEngineOffers } from "./useEngineOffers";
import "./engine-studio.css";

export function EngineStudio({ navigate }: { navigate: (id: PageId) => void }) {
  const { userMode } = usePreferences();
  const simple = userMode !== "advanced";
  const i18n = useI18n();
  const t = i18n.t.engines;

  // Instalar, preparar o desinstalar en el panel del motor vuelve a buscar las
  // instalaciones del paso 1 del asistente.
  const [installSignal, setInstallSignal] = useState(0);
  const onChanged = useCallback(() => setInstallSignal((signal) => signal + 1), []);
  const offers = useEngineOffers({ onChanged });

  return (
    <div className="law-engine">
      <PageHeader
        description={simple ? t.descriptionSimple : t.descriptionAdvanced}
      />

      {/* T5 (fase 4): la descarga en curso se ve al entrar, sin elegir motor
          (si el asistente ya la enseña en su paso, no se repite). */}
      <DownloadNotice onContinue={() => navigate("start")} />

      <EngineHome navigate={navigate} offers={offers} installSignal={installSignal} />
    </div>
  );
}
