/**
 * Que el modelo vea las imágenes (T13): si hace falta, lo vuelve a cargar mientras se escribe la
 * pregunta, ofrece bajar lo que le falta o pasar la pregunta a uno que ve. El aviso va encima del
 * cuadro de escribir.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { asBasaltDownloadError, basaltModelDownload } from "../../lib/basaltModels";
import { errorText } from "../../lib/contractError";
import { useKeptState } from "../../lib/keptState";
import { visionProfiles, type ProfileVisionDto } from "../../lib/vision";
import { useOptionalDownloads } from "../downloads/DownloadsProvider";
import { formatSize } from "./attachments";
import { shortModel, sightOf, type Sight } from "./sight";
import { choiceOf, type ModelChoice, type ModelSwitch } from "./useModelSwitch";

export interface Vision {
  readonly sight: Sight;
  /** Hay imágenes: el modelo que se cargue, que pueda verlas. */
  readonly wanted: boolean;
  /** Se está cargando para verlas. */
  readonly opening: boolean;
  /** Los modelos que ven, para decirlo en la lista, y si leen bien la letra pequeña. */
  readonly seeing: ReadonlyMap<string, boolean>;
  /** Para la lista de modelos: hace falta saberlo. */
  readonly ask: () => void;
  /** Vuelve a cargar el modelo para que vea; `false` = no hacía falta, o ahora no se puede. */
  readonly open: () => boolean;
  /** `waiting`: la pregunta ya está esperando para salir. */
  readonly notice: (waiting: boolean) => ReactNode;
}

export function useSight({
  scope,
  enabled,
  attached,
  before,
  models,
  loaded,
  sees,
  offered,
  idle,
  onWait,
  onReadLetters,
}: {
  scope: string;
  enabled: boolean;
  /** Cuántas imágenes lleva la pregunta que se escribe. */
  attached: number;
  /** Y si las hay de antes en la conversación. */
  before: boolean;
  models: ModelSwitch;
  /** El que está cargado y puede contestar, y cómo se llama; `null` = ninguno todavía. */
  loaded: { profileId: string; model: string } | null;
  sees: boolean;
  /** El que se cargaría al enviar. */
  offered: ModelChoice | null;
  /** Nadie está contestando ni cambiando de modelo: se puede volver a cargar. */
  idle: boolean;
  /** Deja la pregunta esperando, si ya está escrita. */
  onWait: () => void;
  /** Cambia las imágenes por lo que tengan escrito. */
  onReadLetters: () => void;
}): Vision {
  const i18n = useI18n();
  const downloads = useOptionalDownloads();
  const { profiles, settled, pending, current, failure, forImages, use, dismiss } = models;
  const askProfiles = models.ask;
  const [asked, setAsked] = useState(false);
  const [visions, setVisions] = useState<readonly ProfileVisionDto[] | null>(null);
  /** Lo que se acaba de pedir bajar: el aviso cambia en el acto. */
  const [requested, setRequested] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  /** El que se ha elegido para que vea, hasta que esté cargado. */
  const [chosen, setChosen] = useKeptState<ModelChoice | null>(`${scope}chat.seeing`, null);

  const wanted = enabled && (attached > 0 || before);
  const needed = wanted || (enabled && asked);
  useEffect(() => {
    if (needed) askProfiles();
  }, [needed, askProfiles]);
  const { active, last } = downloads ?? { active: null, last: null };
  const progress = active?.target.vision === true ? active.basalt : null;
  const getting = progress?.packId ?? requested;
  // Se vuelve a mirar al acabar una descarga, o si cambian los perfiles.
  const ids = profiles.map(({ id }) => id).join(" ");
  const finished = last?.target.vision === true ? last.finishedAtMs : null;
  useEffect(() => {
    if (!needed) return undefined;
    let alive = true;
    visionProfiles()
      .then((found) => alive && setVisions(found))
      // Sin saberlo, se dice que no ve: siempre queda leer su texto.
      .catch(() => alive && setVisions([]));
    return () => {
      alive = false;
    };
  }, [needed, ids, finished, getting]);

  const loadedId = loaded?.profileId ?? null;
  // Uno que no está en la lista: lo ha arrancado otro, y de él no se sabe si puede ver.
  const running: ModelChoice | null =
    current !== null ? choiceOf(current) : loaded === null ? null : { engine: "basalt", ...loaded };
  /** El que no ha podido cargarse. */
  const fallen = failure === null || failure.died ? null : failure.choice;
  const answering =
    pending ?? chosen ?? (loaded !== null ? running : (fallen ?? offered ?? running));
  const tried =
    pending === null &&
    forImages !== null &&
    !forImages.working &&
    forImages.profileId === (loadedId ?? fallen?.profileId) &&
    forImages.profileId === answering?.profileId;
  const seesNow = sees && (chosen === null || chosen.profileId === loadedId);
  const own = getting === null ? undefined : visions?.find(({ packId }) => packId === getting);
  const sight: Sight = !enabled
    ? { kind: "fine" }
    : sightOf({
        attached: attached > 0,
        before,
        answering,
        sees: seesNow,
        tried,
        visions: settled ? visions : null,
        choices: profiles.map(choiceOf),
        downloading:
          getting === null
            ? null
            : {
                packId: getting,
                done: progress?.doneBytes ?? 0,
                total: progress?.totalBytes ?? own?.bytes ?? 0,
              },
      });

  // El elegido deja de contar cuando ya ve, si no ha podido cargarse, si se escoge otro a mano o
  // si ya no queda ninguna imagen que ver.
  const settledChoice =
    chosen !== null &&
    (seesNow ||
      attached === 0 ||
      failure?.choice.profileId === chosen.profileId ||
      (pending !== null && pending.profileId !== chosen.profileId));
  useEffect(() => {
    if (settledChoice) setChosen(null);
  }, [settledChoice, setChosen]);
  useEffect(() => {
    if (attached === 0) setProblem(null);
  }, [attached]);

  const load = (choice: ModelChoice): void => void use(choice, { images: true });
  // En cuanto se adjunta la imagen, mientras se escribe la pregunta. Sin ninguno cargado, espera a
  // que se envíe: puede que no se envíe nunca. Y una sola vez por modelo: recién cargado hay un
  // instante en que aún no ha dicho que ve, y se volvería a cargar sin fin.
  const toLoad =
    sight.kind === "load" &&
    forImages?.profileId !== sight.choice.profileId &&
    attached > 0 &&
    idle &&
    pending === null &&
    (loadedId !== null || chosen !== null)
      ? sight.choice
      : null;
  const latest = useRef(load);
  latest.current = load;
  useEffect(() => {
    if (toLoad !== null) latest.current(toLoad);
    // Una vez por modelo: `toLoad` es otro objeto en cada pintado.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [toLoad?.profileId]);

  const open = (): boolean => {
    if (sight.kind !== "load" || !idle || loadedId === null) return false;
    load(sight.choice);
    return true;
  };

  const download = ({ packId }: ProfileVisionDto): void => {
    setProblem(null);
    setRequested(packId);
    onWait();
    basaltModelDownload(packId)
      .catch((rejection: unknown) => {
        const error = asBasaltDownloadError(rejection);
        // Lo ha parado el usuario: todo vuelve a como estaba.
        if (error.code === "cancelled") setChosen(null);
        else setProblem(errorText(error, i18n));
      })
      .finally(() => {
        setRequested(null);
        // Aquí ya se ve lo que pasa después: no hace falta otro aviso.
        downloads?.dismissLast();
      });
  };
  const askOther = (choice: ModelChoice, vision: ProfileVisionDto): void => {
    dismiss();
    setChosen(choice);
    if (!vision.ready) download(vision);
    else {
      onWait();
      load(choice);
    }
  };

  return {
    sight,
    wanted,
    opening: forImages?.working === true,
    seeing: useMemo(
      () => new Map((visions ?? []).map(({ profileId, smallPrint }) => [profileId, smallPrint])),
      [visions],
    ),
    ask: useCallback(() => setAsked(true), []),
    open,
    notice: (waiting) => (
      <SightNotice
        sight={sight}
        several={attached > 1}
        waiting={waiting}
        problem={problem}
        busy={active !== null}
        cancelling={downloads?.cancelling === true}
        onDownload={download}
        onCancel={() => void downloads?.cancelActive()}
        onAskOther={askOther}
        onReadLetters={onReadLetters}
      />
    ),
  };
}

function SightNotice({
  sight,
  several,
  waiting,
  problem,
  busy,
  cancelling,
  onDownload,
  onCancel,
  onAskOther,
  onReadLetters,
}: {
  sight: Sight;
  /** Hay más de una imagen. */
  several: boolean;
  waiting: boolean;
  /** Por qué no se ha podido descargar. */
  problem: string | null;
  /** Ya se está bajando otra cosa. */
  busy: boolean;
  cancelling: boolean;
  onDownload: (vision: ProfileVisionDto) => void;
  onCancel: () => void;
  onAskOther: (choice: ModelChoice, vision: ProfileVisionDto) => void;
  onReadLetters: () => void;
}) {
  const { t: all, language } = useI18n();
  const t = all.files.picture;
  const size = (bytes: number) => formatSize(bytes, language);
  const letters = (
    <Button size="sm" onClick={onReadLetters} title={t.lettersHint}>
      {t.letters}
    </Button>
  );
  if (sight.kind === "missing") {
    const { vision } = sight;
    return (
      <div className="law-chat__notice" role="note">
        <span>
          {problem ??
            (busy ? t.waitDownload : t.missing(shortModel(vision.modelName), size(vision.bytes)))}
        </span>
        <span className="law-chat__notice-actions">
          {letters}
          <Button size="sm" variant="primary" disabled={busy} onClick={() => onDownload(vision)}>
            {problem === null ? t.download : all.common.retry}
          </Button>
        </span>
      </div>
    );
  }
  if (sight.kind === "downloading") {
    const { done, total } = sight;
    return (
      <div className="law-chat__notice law-chat__notice--download" role="status">
        <span>
          {t.downloading(size(done), size(total))} {waiting ? t.thenSend : t.meanwhile}
        </span>
        <span className="law-chat__notice-actions">
          <Button size="sm" disabled={cancelling || !busy} onClick={onCancel}>
            {all.common.cancel}
          </Button>
        </span>
        <span className="law-file__bar" aria-hidden="true">
          <span style={{ transform: `scaleX(${total === 0 ? 0 : done / total})` }} />
        </span>
      </div>
    );
  }
  if (sight.kind === "blind") {
    const { model, other } = sight;
    const name = other === null ? "" : shortModel(other.vision.modelName);
    return (
      <div className="law-chat__notice" role="note">
        <span>
          {t.blind(shortModel(model))}
          {other !== null &&
            ` ${
              other.vision.ready
                ? t.otherSees(name, several)
                : t.otherWouldSee(name, size(other.vision.bytes))
            }`}
        </span>
        <span className="law-chat__notice-actions">
          {letters}
          {other !== null && (
            <Button
              size="sm"
              variant="primary"
              disabled={busy && !other.vision.ready}
              onClick={() => onAskOther(other.choice, other.vision)}
            >
              {t.askOther(name)}
            </Button>
          )}
        </span>
      </div>
    );
  }
  if (sight.kind === "failed") {
    return (
      <div className="law-chat__notice" role="note">
        <span>{t.failed(shortModel(sight.choice.model), several)}</span>
        <span className="law-chat__notice-actions">{letters}</span>
      </div>
    );
  }
  return null;
}
