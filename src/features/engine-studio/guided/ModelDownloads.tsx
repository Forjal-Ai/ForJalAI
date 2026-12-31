/**
 * Asistente — paso 2 (Basalt y llama.cpp): descargar un modelo sin salir del asistente
 * (T6, fase 2; antes solo se podían elegir los que ya estaban). Las filas son
 * las del Catálogo de Modelos, en su orden: las que la app ofrece en este
 * equipo y aún no están. Descargar exige confirmar el tamaño; Rust comprueba
 * el espacio y el archivo.
 *
 * Al salir de la página la descarga sigue (la enseña el aviso global).
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { CircleAlert, Download, Info, Square } from "lucide-react";
import { Button } from "../../../components";
import { useI18n } from "../../../i18n/I18nProvider";
import {
  BasaltDownloadError,
  basaltModelDownload,
  basaltModelDownloadCancel,
  type BasaltDownloadProgressDto,
} from "../../../lib/basaltModels";
import { errorText } from "../../../lib/contractError";
import { basaltProgressLine } from "../../../lib/installAndStart";
import { modelCatalog, type CatalogRowDto } from "../../../lib/modelInventory";
import { currentAnswers, formatDownloadGb } from "../../../lib/recommender";
import { guidedEngineLabel } from "../../../lib/strataGuided";
import { uiText } from "../../../lib/uiText";
import { useOptionalDownloads, useOwnDownload } from "../../downloads/DownloadsProvider";
import { useMounted } from "./useMounted";

export interface ModelDownloadsProps {
  /** De qué motor son los modelos: los dos se bajan con el mismo comando. */
  engine: "basalt" | "llama-cpp";
  simple: boolean;
  /** No hay ningún modelo: la lista se abre sola. */
  openAtOnce: boolean;
  onDownloaded: (path: string) => void;
}

type Load =
  | { kind: "closed" }
  | { kind: "loading" }
  | { kind: "failed"; reason: unknown }
  | { kind: "ready"; rows: CatalogRowDto[] };

/** Paquete de una fila; `null` = la fila es de otro motor. */
function packOf(row: CatalogRowDto, engine: ModelDownloadsProps["engine"]): string | null {
  const { action } = row.candidate;
  return action.kind === (engine === "basalt" ? "basaltPack" : "ggufModel") ? action.packId : null;
}

export function ModelDownloads({ engine, simple, openAtOnce, onDownloaded }: ModelDownloadsProps) {
  const i18n = useI18n();
  const t = i18n.t.guided;
  const mounted = useMounted();
  const [load, setLoad] = useState<Load>({ kind: "closed" });
  const [confirming, setConfirming] = useState<string | null>(null);
  const [downloading, setDownloading] = useState<string | null>(null);
  const [progress, setProgress] = useState<BasaltDownloadProgressDto | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [problem, setProblem] = useState<unknown>(null);
  useOwnDownload(downloading !== null);
  // Con otra descarga en curso (de cualquier página) no se empieza una más.
  const otherActive = (useOptionalDownloads()?.active ?? null) !== null && downloading === null;

  const open = useCallback(async () => {
    setLoad({ kind: "loading" });
    try {
      const catalog = await modelCatalog(currentAnswers());
      if (!mounted.current) return;
      setLoad({
        kind: "ready",
        rows: catalog.rows.filter(
          (row) => packOf(row, engine) !== null && row.start !== null && !row.candidate.present,
        ),
      });
    } catch (reason) {
      if (mounted.current) setLoad({ kind: "failed", reason });
    }
  }, [mounted, engine]);

  const opened = useRef(false);
  useEffect(() => {
    if (!openAtOnce || opened.current) return;
    opened.current = true;
    void open();
  }, [openAtOnce, open]);

  const download = async (packId: string) => {
    setConfirming(null);
    setProblem(null);
    setProgress(null);
    setDownloading(packId);
    try {
      const report = await basaltModelDownload(packId, (next) => {
        if (mounted.current) setProgress(next);
      });
      if (!mounted.current) return;
      setLoad({ kind: "closed" });
      onDownloaded(report.path);
    } catch (rejection) {
      // Detenerla es una decisión del usuario, no un fallo.
      const stopped = rejection instanceof BasaltDownloadError && rejection.code === "cancelled";
      if (mounted.current && !stopped) setProblem(rejection);
    } finally {
      if (mounted.current) {
        setDownloading(null);
        setCancelling(false);
      }
    }
  };

  const stop = async () => {
    setCancelling(true);
    try {
      await basaltModelDownloadCancel();
    } catch {
      // Sigue en curso: se puede volver a pulsar.
      if (mounted.current) setCancelling(false);
    }
  };

  if (load.kind === "closed") {
    return (
      <div className="law-guided__buttons">
        <Button
          variant="secondary"
          size="sm"
          icon={<Download size={14} aria-hidden="true" />}
          onClick={() => void open()}
        >
          {t.downloadAnother}
        </Button>
      </div>
    );
  }

  return (
    <fieldset className="law-guided__list law-guided__catalog">
      <legend>{t.downloadableModels}</legend>
      {load.kind === "loading" && (
        <p className="law-engine__hint" role="status">
          {i18n.t.models.catalog.loading}
        </p>
      )}
      {load.kind === "failed" && (
        <p className="law-engine__hint" role="status">
          <Info size={14} aria-hidden="true" /> {i18n.t.models.catalog.loadFailed}{" "}
          {errorText(load.reason, i18n)}
        </p>
      )}
      {load.kind === "ready" && load.rows.length === 0 && (
        <p className="law-engine__hint">{t.noDownloadableModels(guidedEngineLabel(engine))}</p>
      )}
      {problem !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" /> {errorText(problem, i18n)}
        </p>
      )}
      {load.kind === "ready" &&
        load.rows.map((row) => {
          const packId = packOf(row, engine)!;
          const name = simple ? row.candidate.modelName : row.candidate.label;
          const size = formatDownloadGb(row.candidate.downloadBytes, i18n);
          return (
            <div key={packId} className="law-guided__catalog-row">
              <div className="law-guided__entry-head">
                <span className="law-guided__entry-label">{name}</span>
                <span className="law-guided__entry-value">{t.download(size)}</span>
              </div>
              {row.variantNote !== null && (
                <p className="law-guided__entry-explanation">
                  {uiText(row.variantNote.text, i18n)}
                </p>
              )}
              {downloading === packId ? (
                <>
                  <p role="status">{basaltProgressLine(progress, i18n)}</p>
                  <div className="law-guided__buttons">
                    <Button
                      variant="secondary"
                      size="sm"
                      icon={<Square size={14} aria-hidden="true" />}
                      disabled={cancelling}
                      onClick={() => void stop()}
                    >
                      {cancelling ? i18n.t.downloads.cancelling : i18n.t.downloads.cancel}
                    </Button>
                  </div>
                </>
              ) : confirming === packId ? (
                <div className="law-guided__download" role="group" aria-label={t.downloadConfirmLabel}>
                  <p>
                    <strong>{t.downloadQuestion(name)}</strong> {t.downloadSize(size)}
                  </p>
                  <div className="law-guided__buttons">
                    <Button variant="primary" size="sm" onClick={() => void download(packId)}>
                      {t.downloadButton}
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => setConfirming(null)}>
                      {t.cancel}
                    </Button>
                  </div>
                </div>
              ) : (
                <div className="law-guided__buttons">
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={downloading !== null || otherActive}
                    onClick={() => setConfirming(packId)}
                  >
                    {t.downloadEllipsis}
                  </Button>
                </div>
              )}
            </div>
          );
        })}
    </fieldset>
  );
}
