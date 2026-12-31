/**
 * Asistente — paso 2 (Basalt): modelo `.basalt` descubierto de solo
 * lectura (`guided_models_scan`: también tus carpetas de modelos), archivo
 * elegido con el diálogo seguro o descargado aquí mismo.
 */

import { FolderOpen, Info } from "lucide-react";
import { Button } from "../../../../components";
import { filePickerSupported } from "../../../../lib/filePicker";
import { formatDownloadGb } from "../../../../lib/recommender";
import { ModelDownloads } from "../ModelDownloads";
import { ModelList, titleAmong } from "../ModelList";
import type { BasaltSetup } from "./useBasaltSetup";
import { useI18n } from "../../../../i18n/I18nProvider";

export interface BasaltModelStepProps {
  simple: boolean;
  basalt: BasaltSetup;
  /** Abre Modelos, donde se ven y se gestionan todos. */
  onOpenModels?: () => void;
  onBack: () => void;
  onContinue: () => void;
}

export function BasaltModelStep({
  simple,
  basalt,
  onOpenModels,
  onBack,
  onContinue,
}: BasaltModelStepProps) {
  const { models, modelsError, modelPath, setModelPath } = basalt;
  const i18n = useI18n();
  const t = i18n.t.guided;
  const modelIsCustom =
    modelPath !== null && (models ?? []).every((model) => model.path !== modelPath);

  return (
    <div className="law-guided__step">
      {modelsError !== null && (
        <p className="law-engine__hint" role="status">
          <Info size={14} aria-hidden="true" />
          {modelsError}
        </p>
      )}
      {models === null ? (
        <p className="law-engine__hint" role="status">
          {t.searchingModels}
        </p>
      ) : (
        <ModelList
          simple={simple}
          chosen={modelPath}
          empty={t.noModels}
          onChoose={setModelPath}
          models={[
            ...models.map((model) => {
              const known = basalt.known(model.path);
              return {
                path: model.path,
                title: known === null ? model.name : titleAmong(known, basalt.inventory, simple),
                size: model.sizeBytes === null ? null : formatDownloadGb(model.sizeBytes, i18n),
                fit: known?.fit?.verdict ?? null,
                detail: model.folder,
              };
            }),
            ...(modelIsCustom
              ? [{ path: modelPath, title: t.chosenFile(modelPath), size: null, fit: null, note: t.chosenByYouMasc }]
              : []),
          ]}
        />
      )}
      {models !== null && (
        <ModelDownloads
          engine="basalt"
          simple={simple}
          openAtOnce={models.length === 0 && !modelIsCustom}
          onDownloaded={basalt.modelDownloaded}
        />
      )}
      <div className="law-guided__buttons">
        {filePickerSupported() && (
          <>
            <Button
              variant="secondary"
              size="sm"
              icon={<FolderOpen size={14} aria-hidden="true" />}
              onClick={() => void basalt.pickModelManually()}
            >
              {t.pickModel}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              icon={<FolderOpen size={14} aria-hidden="true" />}
              onClick={() => void basalt.scanModelFolders()}
            >
              {t.scanFolders}
            </Button>
          </>
        )}
        {onOpenModels !== undefined && (
          <Button variant="ghost" size="sm" onClick={onOpenModels}>
            {t.seeAllModels}
          </Button>
        )}
        <Button variant="ghost" size="sm" onClick={onBack}>
          {t.back}
        </Button>
        <Button variant="primary" size="sm" disabled={modelPath === null} onClick={onContinue}>
          {t.continue}
        </Button>
      </div>
    </div>
  );
}
