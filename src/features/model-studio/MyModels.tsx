/**
 * «Mis modelos» (T5, fase 2): el inventario real del equipo (Rust) con sus
 * acciones. Una acción a la vez; tras cada una se vuelve a leer el
 * inventario (nada se da por hecho en la interfaz).
 */

import { useCallback, useEffect, useState } from "react";
import { CircleAlert, RefreshCw } from "lucide-react";
import { Button, Card, EmptyState } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { basaltModelDownloadCancel } from "../../lib/basaltModels";
import { basaltProgressLine } from "../../lib/installAndStart";
import { notifyProfilesChanged } from "../../lib/profiles";
import { formatDownloadGb } from "../../lib/recommender";
import {
  modelDelete,
  modelInventory,
  modelSetHidden,
  modelUpdate,
  type InventoryModelDto,
  type ModelInventoryDto,
} from "../../lib/modelInventory";
import { uiText } from "../../lib/uiText";
import { useOwnDownload } from "../downloads/DownloadsProvider";
import { ModelFoldersCard } from "./ModelFoldersCard";
import { ModelRow, modelTitle } from "./ModelRow";

export interface MyModelsProps {
  simple: boolean;
  onStart: (model: InventoryModelDto) => void;
  onAssistant: (model: InventoryModelDto) => void;
}

type Load =
  | { kind: "loading" }
  | { kind: "failed"; message: string }
  | { kind: "ready"; inventory: ModelInventoryDto };

interface Notice {
  tone: "ok" | "error";
  lines: string[];
}

export function MyModels({ simple, onStart, onAssistant }: MyModelsProps) {
  const i18n = useI18n();
  const t = i18n.t.models;
  const desktop = isTauriRuntime();
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  const [showHidden, setShowHidden] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [updating, setUpdating] = useState<{ key: string; line: string } | null>(null);
  useOwnDownload(updating !== null);

  const refresh = useCallback(async () => {
    setLoad((current) => (current.kind === "ready" ? current : { kind: "loading" }));
    try {
      const inventory = await modelInventory();
      setLoad({ kind: "ready", inventory });
    } catch (rejection) {
      setLoad({ kind: "failed", message: errorText(rejection, i18n) });
    }
  }, [i18n]);

  useEffect(() => {
    if (desktop) void refresh();
    // Solo al montar: el idioma no obliga a volver a buscar.
  }, [desktop]);

  const act = async (work: () => Promise<Notice | null>) => {
    setBusy(true);
    setNotice(null);
    try {
      setNotice(await work());
    } catch (rejection) {
      setNotice({ tone: "error", lines: [t.actionFailed, errorText(rejection, i18n)] });
    } finally {
      setBusy(false);
      setUpdating(null);
      await refresh();
    }
  };

  const remove = (model: InventoryModelDto, removeProfiles: boolean) =>
    void act(async () => {
      const packId = model.actions.packId;
      if (packId === null) return null;
      const report = await modelDelete(packId, removeProfiles);
      const names = (list: { profileName: string }[]) => list.map((p) => p.profileName).join(", ");
      const lines = [t.deleted(modelTitle(model, simple), formatDownloadGb(report.freedBytes, i18n))];
      if (report.removedProfiles.length > 0) lines.push(t.profilesRemoved(names(report.removedProfiles)));
      if (report.keptProfiles.length > 0) lines.push(t.profilesKept(names(report.keptProfiles)));
      for (const error of report.profileErrors) lines.push(uiText(error, i18n));
      if (report.pendingCleanup) lines.push(t.pendingCleanup);
      if (report.removedProfiles.length > 0) notifyProfilesChanged();
      return { tone: report.profileErrors.length > 0 ? "error" : "ok", lines };
    });

  const update = (model: InventoryModelDto) =>
    void act(async () => {
      const packId = model.actions.packId;
      if (packId === null) return null;
      setUpdating({ key: model.key, line: t.updating });
      await modelUpdate(packId, (progress) =>
        setUpdating({ key: model.key, line: basaltProgressLine(progress, i18n) }),
      );
      return { tone: "ok", lines: [t.updated] };
    });

  const setHidden = (model: InventoryModelDto, hidden: boolean) =>
    void act(async () => {
      await modelSetHidden(model.path, hidden);
      return null;
    });

  if (!desktop) {
    return (
      <Card>
        <EmptyState title={t.desktopOnly} />
      </Card>
    );
  }

  if (load.kind === "loading") {
    return (
      <Card>
        <p className="law-models__status" role="status">
          {t.loading}
        </p>
      </Card>
    );
  }

  if (load.kind === "failed") {
    return (
      <Card>
        <EmptyState
          icon={<CircleAlert size={32} />}
          title={t.loadFailed}
          description={load.message}
          action={
            <Button icon={<RefreshCw size={16} />} onClick={() => void refresh()}>
              {t.refresh}
            </Button>
          }
        />
      </Card>
    );
  }

  const { inventory } = load;
  const visible = inventory.models.filter((model) => showHidden || !model.hidden);

  return (
    <div className="law-models">
      <div className="law-models__bar">
        <span className="law-models__count">
          {t.count(inventory.models.length - inventory.hiddenCount)}
        </span>
        {inventory.hiddenCount > 0 && (
          <Button size="sm" variant="ghost" onClick={() => setShowHidden((value) => !value)}>
            {showHidden ? t.hideHidden : t.showHidden(inventory.hiddenCount)}
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          icon={<RefreshCw size={14} />}
          disabled={busy}
          onClick={() => void refresh()}
        >
          {t.refresh}
        </Button>
      </div>

      {notice !== null && (
        <div
          className={`law-models__notice law-models__notice--${notice.tone}`}
          role={notice.tone === "error" ? "alert" : "status"}
        >
          {notice.lines.map((line) => (
            <p key={line}>{line}</p>
          ))}
        </div>
      )}

      {inventory.foldersError !== null && (
        <div className="law-models__notice law-models__notice--error" role="alert">
          <p>
            <strong>{t.foldersErrorTitle}</strong>
          </p>
          <p>{uiText(inventory.foldersError, i18n)}</p>
        </div>
      )}

      {visible.length === 0 ? (
        <Card>
          <EmptyState title={t.emptyTitle} description={t.emptyDescription} />
        </Card>
      ) : (
        visible.map((model) => (
          <ModelRow
            key={model.key}
            model={model}
            simple={simple}
            busy={busy}
            updateProgress={updating?.key === model.key ? updating.line : null}
            onStart={onStart}
            onAssistant={onAssistant}
            onUpdate={update}
            onStopUpdate={() => void basaltModelDownloadCancel()}
            onDelete={remove}
            onSetHidden={setHidden}
          />
        ))
      )}

      {(inventory.warnings.length > 0 || inventory.truncated) && (
        <Card title={t.warningsTitle} className="law-models__warnings">
          <ul>
            {inventory.truncated && <li>{t.truncated}</li>}
            {!simple &&
              inventory.warnings.map((warning, index) => (
                <li key={`${warning.code}-${index}`}>{uiText(warning, i18n)}</li>
              ))}
          </ul>
        </Card>
      )}

      <ModelFoldersCard
        folders={inventory.folders}
        appModelsDir={inventory.appModelsDir}
        limits={inventory.limits}
        onChanged={() => void refresh()}
      />
    </div>
  );
}
