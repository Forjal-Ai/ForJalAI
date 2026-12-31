/**
 * Asistente — paso 2 (llama.cpp): los modelos GGUF del equipo, con su tamaño y
 * si caben, y la descarga de otro sin salir de aquí.
 */

import { CircleAlert, Info } from "lucide-react";
import { Button } from "../../../../components";
import { useI18n } from "../../../../i18n/I18nProvider";
import { errorText } from "../../../../lib/contractError";
import { formatDownloadGb } from "../../../../lib/recommender";
import { ModelDownloads } from "../ModelDownloads";
import { folderOf, ModelList, titleAmong } from "../ModelList";
import type { LlamaSetup } from "./useLlamaSetup";

export interface LlamaModelStepProps {
  simple: boolean;
  llama: LlamaSetup;
  /** Hay propuesta o una configuración guardada para el elegido. */
  usable: boolean;
  /** Abre Modelos, donde se ven y se gestionan todos. */
  onOpenModels?: () => void;
  onBack: () => void;
  onContinue: () => void;
}

export function LlamaModelStep({ simple, llama, usable, onOpenModels, onBack, onContinue }: LlamaModelStepProps) {
  const i18n = useI18n();
  const t = i18n.t.guided;
  const { models, model } = llama;

  return (
    <div className="law-guided__step">
      {llama.modelsError !== null && (
        <p className="law-engine__hint" role="status">
          <Info size={14} aria-hidden="true" />
          {errorText(llama.modelsError, i18n)}
        </p>
      )}
      {models === null ? (
        <p className="law-engine__hint" role="status">
          {t.searchingModels}
        </p>
      ) : (
        <ModelList
          simple={simple}
          chosen={model?.path ?? null}
          empty={t.noPresentModels("llama.cpp")}
          onChoose={llama.setModelPath}
          models={models.map((item) => ({
            path: item.path,
            title: titleAmong(item, models, simple),
            size: item.sizeBytes === null ? null : formatDownloadGb(item.sizeBytes, i18n),
            fit: item.fit?.verdict ?? null,
            note: item.candidate === null ? t.notIdentifiable : undefined,
            detail: folderOf(item.path),
          }))}
        />
      )}
      {models !== null && (
        <ModelDownloads
          engine="llama-cpp"
          simple={simple}
          openAtOnce={models.length === 0 && llama.modelsError === null}
          onDownloaded={llama.modelDownloaded}
        />
      )}
      <div className="law-guided__buttons">
        {onOpenModels !== undefined && (
          <Button variant="ghost" size="sm" onClick={onOpenModels}>
            {t.seeAllModels}
          </Button>
        )}
        <Button variant="ghost" size="sm" onClick={onBack}>
          {t.back}
        </Button>
        <Button variant="primary" size="sm" disabled={!usable} onClick={onContinue}>
          {t.continue}
        </Button>
      </div>
      {model !== null && !usable && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.llama.notIdentifiable} {i18n.t.models.llamaProfileHint(model.path)}
        </p>
      )}
    </div>
  );
}
