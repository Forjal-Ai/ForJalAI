/**
 * Carpetas de modelos (T5, D1): las que recuerda la app además de la suya.
 * La misma tarjeta vive en Ajustes → Almacenamiento y al pie de «Mis
 * modelos». Añadir o quitar una carpeta SOLO cambia dónde se busca: nunca se
 * toca un archivo. Rust valida cada carpeta (local, no una unidad entera, sin
 * enlaces) y declara su estado.
 */

import { useCallback, useEffect, useState } from "react";
import { FolderPlus, X } from "lucide-react";
import { Badge, Button, Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { filePickerSupported, pickModelDirectories } from "../../lib/filePicker";
import { MODEL_SCAN_DEFAULT_LIMITS } from "./limits";
import {
  modelFoldersAdd,
  modelFoldersList,
  modelFoldersRemove,
  type ModelFoldersDto,
  type ModelScanLimitsDto,
} from "../../lib/modelInventory";
import { uiText } from "../../lib/uiText";

export interface ModelFoldersCardProps {
  /** Carpetas ya leídas (en «Mis modelos» llegan con el inventario). */
  folders?: ModelFoldersDto;
  appModelsDir?: string | null;
  limits?: ModelScanLimitsDto;
  /** Tras un cambio (p. ej. volver a buscar modelos). */
  onChanged?: (folders: ModelFoldersDto) => void;
  /** Título propio (en Ajustes, «Almacenamiento»). */
  title?: string;
}

export function ModelFoldersCard({
  folders: given,
  appModelsDir,
  limits = MODEL_SCAN_DEFAULT_LIMITS,
  onChanged,
  title,
}: ModelFoldersCardProps) {
  const i18n = useI18n();
  const t = i18n.t.models.storage;
  const [folders, setFolders] = useState<ModelFoldersDto | null>(given ?? null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const desktop = filePickerSupported();

  useEffect(() => {
    if (given !== undefined) {
      setFolders(given);
      return;
    }
    if (!desktop) return;
    let active = true;
    modelFoldersList()
      .then((list) => active && setFolders(list))
      .catch((rejection: unknown) => active && setError(errorText(rejection, i18n) || t.loadFailed));
    return () => {
      active = false;
    };
    // Solo al montar o cuando llegan carpetas nuevas desde fuera.
  }, [given, desktop]);

  const apply = useCallback(
    async (change: () => Promise<ModelFoldersDto>) => {
      setBusy(true);
      setError(null);
      try {
        const next = await change();
        setFolders(next);
        onChanged?.(next);
      } catch (rejection) {
        setError(errorText(rejection, i18n));
      } finally {
        setBusy(false);
      }
    },
    [i18n, onChanged],
  );

  const add = async () => {
    let picked: string[] | null;
    try {
      picked = await pickModelDirectories(i18n);
    } catch (rejection) {
      setError(errorText(rejection, i18n));
      return;
    }
    if (picked === null || picked.length === 0) return;
    // Una a una: cada carpeta se valida por separado y la primera que no
    // sirve se explica sin perder las anteriores.
    await apply(async () => {
      let last: ModelFoldersDto | null = null;
      for (const path of picked) last = await modelFoldersAdd(path);
      return last as ModelFoldersDto;
    });
  };

  const full = folders !== null && folders.folders.length >= folders.maxFolders;

  return (
    <Card
      className="law-model-folders"
      title={title ?? t.foldersTitle}
      description={t.foldersHint}
      actions={
        desktop ? (
          <Button
            size="sm"
            icon={<FolderPlus size={16} />}
            disabled={busy || full}
            onClick={() => void add()}
          >
            {t.add}
          </Button>
        ) : undefined
      }
    >
      <dl className="law-model-folders__app">
        <dt>{t.appFolder}</dt>
        <dd>
          {appModelsDir === undefined ? null : appModelsDir === null ? (
            t.appFolderUnknown
          ) : (
            <code>{appModelsDir}</code>
          )}
        </dd>
      </dl>
      {folders !== null && folders.folders.length === 0 && (
        <p className="law-model-folders__empty">{t.empty}</p>
      )}
      {folders !== null && folders.folders.length > 0 && (
        <ul className="law-model-folders__list" aria-label={t.foldersTitle}>
          {folders.folders.map((folder) => (
            <li key={folder.path} className="law-model-folders__item">
              <code>{folder.path}</code>
              {folder.status !== "ok" && (
                <Badge variant="warning">
                  {folder.status === "missing" ? t.missing : t.unavailable}
                </Badge>
              )}
              {folder.reason !== null && (
                <span className="law-model-folders__reason">{uiText(folder.reason, i18n)}</span>
              )}
              <Button
                size="sm"
                variant="ghost"
                icon={<X size={14} />}
                disabled={busy}
                onClick={() => void apply(() => modelFoldersRemove(folder.path))}
              >
                {t.remove}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <p className="law-model-folders__hint">
        {folders !== null && `${t.max(folders.maxFolders)} `}
        {t.limits(limits.maxDepth, Math.round(limits.maxMillisPerRoot / 1000))}
        {folders !== null && folders.hidden.length > 0 && ` ${t.hiddenCount(folders.hidden.length)}`}
      </p>
      {error !== null && (
        <p className="law-model-folders__error" role="alert">
          {error}
        </p>
      )}
    </Card>
  );
}
