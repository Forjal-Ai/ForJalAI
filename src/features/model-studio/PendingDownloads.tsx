/**
 * Pestaña «Descargas» (T6, fase 2): lo que quedó a medias en el disco, con
 * «Continuar» y «Descartar…», y el espacio libre de cada destino. Lo mide
 * Rust; aquí solo se enseña y se vuelve a mirar cuando cambia algo.
 *
 * De Strata solo se sabe cuánto ocupa lo que quedó a medias (su instalador no
 * dice de qué modelo es): repetir esa descarga la continúa.
 */

import { useCallback, useEffect, useState } from "react";
import { CircleAlert, Play, Trash2 } from "lucide-react";
import { Button, Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { basaltModelDownload, basaltModelDownloadDiscard } from "../../lib/basaltModels";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import {
  downloadName,
  modelDownloadsPending,
  type PartialDownloadDto,
  type PendingDownloadsDto,
} from "../../lib/modelDownloads";
import { formatDownloadGb } from "../../lib/recommender";
import { useDownloads } from "../downloads/DownloadsProvider";
import { useMounted } from "../engine-studio/guided/useMounted";

/** Por debajo de esto, un decimal diría «0,0 GB». */
const TENTH_OF_GB = 100_000_000;

export interface PendingDownloadsProps {
  simple: boolean;
  /** Se ha seguido con una: la página enseña su recorrido. */
  onContinue: () => void;
}

export function PendingDownloads({ simple, onContinue }: PendingDownloadsProps) {
  const i18n = useI18n();
  const t = i18n.t.downloads;
  const mounted = useMounted();
  const { active, flow, startVariant } = useDownloads();
  const [pending, setPending] = useState<PendingDownloadsDto | null>(null);
  const [loadError, setLoadError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** Paquete cuya confirmación de borrado está abierta. */
  const [discarding, setDiscarding] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      const now = await modelDownloadsPending();
      if (!mounted.current) return;
      setPending(now);
      setLoadError(null);
    } catch (rejection) {
      if (mounted.current) setLoadError(rejection);
    }
  }, [mounted]);

  // Al abrir y cada vez que empieza o acaba una descarga o el recorrido.
  const activeId = active?.target.variantId ?? null;
  useEffect(() => {
    void refresh();
  }, [refresh, activeId, flow.phase]);

  const size = (bytes: number) =>
    bytes < TENTH_OF_GB ? t.lessThanTenth : formatDownloadGb(bytes, i18n);

  const act = async (action: () => Promise<string | null>) => {
    setBusy(true);
    setProblem(null);
    const result = await action();
    if (!mounted.current) return;
    setProblem(result);
    setBusy(false);
  };

  const resume = (item: PartialDownloadDto) =>
    act(async () => {
      if (item.target.vision === true) {
        // No hay nada que configurar después: cómo va y cómo acaba ya se ve arriba.
        void basaltModelDownload(item.packId).catch(() => undefined);
        return null;
      }
      if (item.target.variantId === null) return t.continueFailed(t.notListed);
      try {
        const outcome = await startVariant(item.target.variantId);
        if (outcome !== "started") return t.continueFailed(t[outcome]);
        onContinue();
        return null;
      } catch (rejection) {
        return t.continueFailed(errorText(rejection, i18n));
      }
    });

  const discard = (item: PartialDownloadDto) =>
    act(async () => {
      try {
        await basaltModelDownloadDiscard(item.packId);
        setDiscarding(null);
        return null;
      } catch (rejection) {
        return t.discardFailed(errorText(rejection, i18n));
      } finally {
        await refresh();
      }
    });

  const unavailable = busy || active !== null || flow.phase === "running";

  return (
    <>
      {loadError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />{" "}
          {t.pendingFailed(errorText(loadError, i18n))}
        </p>
      )}
      {pending !== null && (pending.partials.length > 0 || pending.strataPartialBytes !== null) && (
        <Card title={t.pendingTitle} description={t.pendingHint}>
          <ul className="law-pending">
            {pending.partials.map((item) => {
              const name = downloadName(item.target, simple, i18n);
              return (
                <li key={item.packId} className="law-pending__item">
                  <div>
                    <strong>{name}</strong>{" "}
                    <span className="law-model__facts">
                      {t.pendingLine(size(item.doneBytes), size(item.totalBytes))}
                    </span>
                    {!item.resumable && <p className="law-model__reason">{t.pendingUseless}</p>}
                  </div>
                  {discarding === item.packId ? (
                    <div className="law-model__confirm" role="group" aria-label={t.discard}>
                      <p>{t.discardQuestion(name, size(item.doneBytes))}</p>
                      <div className="law-model__actions">
                        <Button
                          size="sm"
                          variant="danger"
                          disabled={unavailable}
                          onClick={() => void discard(item)}
                        >
                          {t.discardAccept}
                        </Button>
                        <Button size="sm" variant="ghost" onClick={() => setDiscarding(null)}>
                          {t.discardCancel}
                        </Button>
                      </div>
                    </div>
                  ) : (
                    <div className="law-model__actions">
                      <Button
                        size="sm"
                        variant="primary"
                        icon={<Play size={14} />}
                        disabled={unavailable}
                        onClick={() => void resume(item)}
                      >
                        {item.resumable ? t.continueDownload : t.startOver}
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        icon={<Trash2 size={14} />}
                        disabled={unavailable}
                        onClick={() => setDiscarding(item.packId)}
                      >
                        {t.discard}
                      </Button>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
          {pending.strataPartialBytes !== null && (
            <p className="law-model__facts">{t.strataPartial(size(pending.strataPartialBytes))}</p>
          )}
          {problem !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" /> {problem}
            </p>
          )}
        </Card>
      )}
      {pending !== null && (
        <Card title={t.spaceTitle}>
          <dl className="law-model__details">
            {pending.space.map((space) => (
              <div key={space.place} className="law-pending__space">
                <dt>{t.spacePlace[space.place]}</dt>
                <dd>
                  {space.freeBytes === null ? t.spaceUnknown : t.spaceFree(size(space.freeBytes))}
                  {!simple && (
                    <>
                      {" "}
                      · <code>{space.path}</code>
                    </>
                  )}
                </dd>
              </div>
            ))}
          </dl>
        </Card>
      )}
    </>
  );
}
