/**
 * Asistente — paso 2 (Strata): los modelos que ya hay y, al pedirlo, los del
 * catálogo documentado que caben y aún no están. Descargar exige confirmación
 * explícita; sin espacio la descarga NO se ofrece. En avanzado se ven también
 * la cita de cada cifra y los que no caben.
 */

import { useState, type ReactNode } from "react";
import { CircleAlert, Download, Info } from "lucide-react";
import { Badge, Button } from "../../../../components";
import type { StrataCatalogRowDto, StrataRunConfigDto } from "../../../../lib/strataModels";
import {
  formatStrataGb,
  presentFit,
  resolveStrataRunConfigRow,
  type StrataCardsOverride,
} from "../../../../lib/strataGuided";
import { uiText } from "../../../../lib/uiText";
import { strataFitVariant } from "../labels";
import { folderOf, ModelList } from "../ModelList";
import { StrataDownloadPanel } from "./StrataDownloadPanel";
import type { StrataDownload } from "./useStrataDownload";
import type { StrataModels } from "./useStrataModels";
import { useI18n } from "../../../../i18n/I18nProvider";

/**
 * Fila del catálogo: nombre, tamaño de descarga TAL CUAL lo documenta la
 * fuente y —solo si hay espacio y la instalación es de la app— el botón de
 * descarga. Sin espacio no se ofrece (se DECLARA el motivo). Los que caben no
 * lo repiten: lo dice el título de la lista.
 */
function StrataCatalogRow({
  row,
  simple,
  strata,
  download,
  onAsk,
  children,
}: {
  row: StrataCatalogRowDto;
  simple: boolean;
  strata: StrataModels;
  download: StrataDownload;
  onAsk: () => void;
  /** Confirmación y progreso, en la propia fila. */
  children: ReactNode;
}) {
  const choice = strata.strataChoice;
  const selected =
    choice !== null &&
    choice.origin === "downloaded" &&
    choice.row.family === row.family &&
    choice.row.model === row.model;
  const offersDownload = strata.downloadAvailable && row.fit.space !== "doesNotFit" && !selected && download.downloadConfirm !== row;
  const i18n = useI18n();
  const t = i18n.t.guided;
  return (
    <div className="law-guided__catalog-row">
      <div className="law-guided__entry-head">
        <span className="law-guided__entry-label">{row.label}</span>
        {row.fit.fit !== "fits" && (
          <Badge variant={strataFitVariant(row.fit.fit)}>{t.fit[row.fit.fit]}</Badge>
        )}
        <span className="law-guided__entry-value">
          {t.download(formatStrataGb(row.fit.downloadTotalGb, i18n))}
        </span>
        {selected && <Badge variant="accent">{t.chosen}</Badge>}
      </div>
      {!simple && (
        <>
          <p className="law-guided__entry-explanation">{uiText(row.fit.fitDetail, i18n)}</p>
          <p className="law-guided__entry-explanation">{uiText(row.note, i18n)}</p>
          <p className="law-guided__entry-evidence">{t.source(uiText(row.source, i18n))}</p>
        </>
      )}
      {row.fit.space === "doesNotFit" && (
        <p className="law-engine__hint">
          <Info size={14} aria-hidden="true" /> {t.noDownloadOffered}{" "}
          {uiText(row.fit.spaceDetail, i18n)}
        </p>
      )}
      {offersDownload && (
        <div className="law-guided__buttons">
          <Button
            variant="secondary"
            size="sm"
            disabled={download.downloading}
            onClick={onAsk}
          >
            {t.downloadEllipsis}
          </Button>
        </div>
      )}
      {children}
    </div>
  );
}

export interface StrataModelStepProps {
  simple: boolean;
  strata: StrataModels;
  download: StrataDownload;
  cardsOverride: StrataCardsOverride;
  setCardsOverride: (next: StrataCardsOverride) => void;
  onChooseExisting: (runConfig: StrataRunConfigDto) => void;
  /** Hay propuesta o una configuración guardada para el elegido. */
  usable: boolean;
  /** Abre Modelos, donde se ven y se gestionan todos. */
  onOpenModels?: () => void;
  onBack: () => void;
  onContinue: () => void;
}

export function StrataModelStep({
  simple,
  strata,
  download,
  cardsOverride,
  setCardsOverride,
  onChooseExisting,
  usable,
  onOpenModels,
  onBack,
  onContinue,
}: StrataModelStepProps) {
  const {
    strataScan,
    strataScanError,
    strataCatalog,
    strataCatalogError,
    strataChoice,
    catalogGroups,
  } = strata;
  const i18n = useI18n();
  const t = i18n.t.guided;
  const configs = strataScan?.runConfigs ?? [];
  const rows = strataCatalog?.rows ?? [];
  const present = configs.map((runConfig) => ({ runConfig, row: resolveStrataRunConfigRow(runConfig, rows) }));
  // Los que ya están no se ofrecen para descargar otra vez.
  const missing = (row: StrataCatalogRowDto) => present.every((item) => item.row !== row);
  const offered = [...catalogGroups.fitting, ...catalogGroups.unverified].filter(missing);
  const notFitting = simple ? [] : catalogGroups.notFitting.filter(missing);

  const [asked, setAsked] = useState(false);
  // Sin ninguno, la lista para descargar se abre sola.
  const open = asked || (strataScan !== null && configs.length === 0);
  const [askedRow, setAskedRow] = useState<string | null>(null);
  const keyOf = (row: StrataCatalogRowDto) => `${row.family}/${row.model}`;
  const panel = (
    <StrataDownloadPanel
      simple={simple}
      download={download}
      dataFolderPath={strataScan?.dataFolder.path ?? null}
      cardsOverride={cardsOverride}
      setCardsOverride={setCardsOverride}
    />
  );
  // Va en la fila pedida; si no se ve (acabó, o venía de antes), al final.
  const panelInRow = open && [...offered, ...notFitting].some((row) => keyOf(row) === askedRow);
  const renderRow = (row: StrataCatalogRowDto) => (
    <StrataCatalogRow
      key={keyOf(row)}
      row={row}
      simple={simple}
      strata={strata}
      download={download}
      onAsk={() => {
        setAskedRow(keyOf(row));
        download.askDownload(row);
      }}
    >
      {keyOf(row) === askedRow && panel}
    </StrataCatalogRow>
  );

  return (
    <div className="law-guided__step">
      {(strataScanError !== null || strataCatalogError !== null) && (
        <p className="law-engine__hint" role="status">
          <Info size={14} aria-hidden="true" />
          {[strataScanError, strataCatalogError]
            .filter((error): error is string => error !== null)
            .join(" ")}
        </p>
      )}
      {strataScan === null && strataScanError === null ? (
        <p className="law-engine__hint" role="status">
          {t.searchingModels}
        </p>
      ) : (
        <>
          <ModelList
            simple={simple}
            chosen={strataChoice?.runConfigPath ?? null}
            empty={t.noPresentModels("Strata")}
            onChoose={(path) => {
              const picked = configs.find((runConfig) => runConfig.path === path);
              if (picked !== undefined) onChooseExisting(picked);
            }}
            models={present.map(({ runConfig, row }) => ({
              path: runConfig.path,
              title: row?.label ?? runConfig.modelName ?? runConfig.tag,
              size:
                row === null
                  ? null
                  : i18n.t.models.sizeDocumented(formatStrataGb(row.fit.downloadTotalGb, i18n)),
              fit: row === null ? null : presentFit(row).verdict,
              note: row === null && strataCatalog !== null ? t.notIdentifiable : undefined,
              detail: [runConfig.arch === null ? null : t.architecture(runConfig.arch), folderOf(runConfig.path)]
                .filter((part) => part !== null)
                .join(" · "),
            }))}
          />
          {!open ? (
            <div className="law-guided__buttons">
              <Button
                variant="secondary"
                size="sm"
                icon={<Download size={14} aria-hidden="true" />}
                onClick={() => setAsked(true)}
              >
                {t.downloadAnother}
              </Button>
            </div>
          ) : (
            <fieldset className="law-guided__list law-guided__catalog">
              <legend>{t.downloadableModels}</legend>
              {strataCatalog === null && strataCatalogError === null && (
                <p className="law-engine__hint" role="status">
                  {i18n.t.models.catalog.loading}
                </p>
              )}
              {!strata.downloadAvailable && (
                <p className="law-engine__hint">
                  <Info size={14} aria-hidden="true" /> {t.downloadOnlyAppInstalls}
                </p>
              )}
              {strataCatalog !== null && offered.length === 0 && (
                <p className="law-engine__hint">{t.noDownloadableModels("Strata")}</p>
              )}
              {offered.map(renderRow)}
              {notFitting.length > 0 && (
                <details className="law-guided__detail">
                  <summary>{t.notFittingFolded(notFitting.length)}</summary>
                  {notFitting.map(renderRow)}
                </details>
              )}
            </fieldset>
          )}
        </>
      )}

      {!panelInRow && panel}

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
      {strataChoice !== null && strataChoice.row === null && !usable && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" /> {t.rowNotIdentifiable}
        </p>
      )}
      {strataChoice !== null && strataChoice.row !== null && strata.installRoot === null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" /> {t.noInstallRoot}
        </p>
      )}
    </div>
  );
}
