/**
 * Formulario de los perfiles de llama.cpp (T7, fase 2a; `ProfileEditor` elige
 * el motor).
 *
 * Un perfil es un `llama-server.exe` y un modelo GGUF, los dos elegidos del
 * disco; uno nuevo propone el motor que instaló ForJalAI. Qué modelo es y qué se puede ajustar en él lo dice su cabecera, que
 * lee Rust (`llama_profile_check`). Esta pantalla no arranca nada.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { CircleAlert, Info, TriangleAlert } from "lucide-react";
import { Badge, Button, Card, EmptyState } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { formatInteger } from "../../i18n/format";
import { formatCatalogSize } from "../../lib/engineCatalog";
import { engineInstallationsScan } from "../../lib/engineInstallations";
import { appInstallationOf } from "../../lib/installAndStart";
import { ggufModelLabel } from "../../lib/engineDisplay";
import { useKeptNote } from "../../lib/keptState";
import {
  LLAMA_DEFAULT_PORT,
  llamaProfileCheck,
  llamaProfilesCreate,
  llamaProfilesDelete,
  llamaProfilesList,
  llamaProfilesUpdate,
  type LlamaProfileCheckDto,
  type LlamaProfileDto,
  type LlamaProfileEnvelopeDto,
} from "../../lib/llamaService";
import { describeRejection, notifyProfilesChanged, onProfilesChanged } from "../../lib/profiles";
import { keepOffered, sameTuning, storedTuning, type Tuning } from "../../lib/tuning";
import { uiText } from "../../lib/uiText";
import { NumberField, PathField, mapIssues, useDebounced } from "./field-helpers";
import { useMounted } from "./guided/useMounted";
import type { EngineProfileEditorProps } from "./ProfileEditor";
import { ProfileToolbar } from "./ProfileToolbar";
import { SplitProposal } from "./SplitProposal";
import { TuningFields } from "./TuningFields";
import "./engine-studio.css";

type Draft = Omit<LlamaProfileDto, "id" | "tuning"> & { tuning: Tuning };

const sameDraft = (a: Draft, b: Draft) =>
  a.name === b.name &&
  a.exePath === b.exePath &&
  a.modelPath === b.modelPath &&
  a.port === b.port &&
  sameTuning(a.tuning, b.tuning);

/** Lo que se edita de un perfil guardado. Uno nuevo parte del motor instalado por
 *  ForJalAI (`installed`) o, si no hay, del que ya usa otro perfil. */
function draftOf(
  id: string | null,
  from: readonly LlamaProfileEnvelopeDto[],
  installed: string | null,
): Draft {
  const stored = from.find((item) => item.profile.id === id)?.profile;
  return {
    name: stored?.name ?? "",
    exePath: stored?.exePath ?? installed ?? from[0]?.profile.exePath ?? "",
    modelPath: stored?.modelPath ?? "",
    port: stored?.port ?? LLAMA_DEFAULT_PORT,
    tuning: stored?.tuning ?? {},
  };
}

/** El de la versión más nueva que instaló ForJalAI; `null` = ninguna, o no se pudo
 *  mirar (el campo se rellena a mano). */
async function newestInstalledExe(): Promise<string | null> {
  try {
    const { installations } = await engineInstallationsScan([]);
    return appInstallationOf(installations, "llama-cpp")?.exePath ?? null;
  } catch {
    return null;
  }
}

export function LlamaProfileStudio({ request, onDirtyChange, onOpenSpeedTests }: EngineProfileEditorProps) {
  const i18n = useI18n();
  const t = i18n.t.profiles;
  const l = t.llama;
  const mounted = useMounted();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;

  const [list, setList] = useState<LlamaProfileEnvelopeDto[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft>(() => draftOf(null, [], null));
  const [baseline, setBaseline] = useState<Draft>(draft);
  const [pendingSwitch, setPendingSwitch] = useState<{ id: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const dirty = !sameDraft(draft, baseline);
  useEffect(() => onDirtyChange?.("llama-cpp", dirty), [onDirtyChange, dirty]);
  const patch = (change: Partial<Draft>) => setDraft((current) => ({ ...current, ...change }));

  /* ── Lectura ── */

  const installedExe = useRef<string | null>(null);
  const open = useCallback((id: string | null, from: LlamaProfileEnvelopeDto[]) => {
    const next = draftOf(id, from, installedExe.current);
    setDraft(next);
    setBaseline(next);
    setSelectedId(from.some((item) => item.profile.id === id) ? id : null);
    setError(null);
  }, []);

  // La primera carga abre el perfil pedido; las peticiones siguientes, abajo.
  const requested = useRef(request);
  requested.current = request;
  /** Lo que había en el formulario al salir de la página. */
  const left = useKeptNote<{ id: string | null; draft: Draft }>("engines.draft.llama-cpp");
  const load = useCallback(async () => {
    setLoadError(null);
    try {
      const [profiles, installed] = await Promise.all([llamaProfilesList(), newestInstalledExe()]);
      if (!mounted.current) return;
      installedExe.current = installed;
      setList(profiles);
      const before = left.read();
      if (before !== undefined && (before.id === null || profiles.some((item) => item.profile.id === before.id))) {
        open(before.id, profiles);
        setDraft(before.draft);
      } else {
        open(
          requested.current === undefined ? (profiles[0]?.profile.id ?? null) : requested.current.id,
          profiles,
        );
      }
    } catch (rejection) {
      if (mounted.current) setLoadError(describeRejection(rejection, i18nRef.current));
    }
  }, [mounted, open, left]);
  useEffect(() => {
    void load();
  }, [load]);
  useEffect(() => {
    if (list !== null) left.write({ id: selectedId, draft });
  }, [left, list, selectedId, draft]);

  // Borrado o creado en la lista: se relee. Si era el que estaba abierto, se
  // pasa a uno nuevo.
  const latestId = useRef(selectedId);
  latestId.current = selectedId;
  useEffect(
    () =>
      onProfilesChanged(() => {
        void llamaProfilesList()
          .then((profiles) => {
            if (!mounted.current) return;
            setList(profiles);
            const id = latestId.current;
            if (id !== null && !profiles.some((item) => item.profile.id === id)) open(null, profiles);
          })
          .catch(() => {
            // Se conserva la lista anterior; guardar dirá el error.
          });
      }),
    [mounted, open],
  );

  /* ── Comprobación de los archivos ── */

  const exePath = useDebounced(draft.exePath, 400);
  const modelPath = useDebounced(draft.modelPath, 400);
  const tuning = useDebounced(draft.tuning, 400);
  const [check, setCheck] = useState<(LlamaProfileCheckDto & { modelPath: string }) | null>(null);
  const ready = list !== null;
  useEffect(() => {
    if (!ready) return;
    let current = true;
    llamaProfileCheck(exePath, modelPath, tuning)
      .then((result) => {
        if (!current) return;
        setCheck({ ...result, modelPath });
        // Al elegir otro modelo se quedan solo los ajustes que admite.
        if (result.model !== null) {
          setDraft((now) => {
            const kept = keepOffered(now.tuning, result.tuning);
            return now.modelPath !== modelPath || kept === now.tuning ? now : { ...now, tuning: kept };
          });
        }
      })
      .catch(() => current && setCheck(null));
    return () => {
      current = false;
    };
  }, [ready, exePath, modelPath, tuning]);
  // Lo comprobado solo vale para el modelo que está puesto ahora.
  const model = check !== null && check.modelPath === draft.modelPath ? check.model : null;
  const issues = check === null ? {} : mapIssues({ ok: false, issues: check.issues }, i18n);

  /* ── Acciones ── */

  const act = async (action: () => Promise<void>): Promise<boolean> => {
    setBusy(true);
    setError(null);
    try {
      await action();
      return true;
    } catch (rejection) {
      if (mounted.current) setError(describeRejection(rejection, i18n));
      return false;
    } finally {
      if (mounted.current) setBusy(false);
    }
  };

  const reopen = async (id: string | null) => {
    const profiles = await llamaProfilesList();
    if (!mounted.current) return;
    setList(profiles);
    open(id, profiles);
    notifyProfilesChanged();
  };

  const portValid = draft.port >= 1_024 && draft.port <= 65_535;

  /** Guarda y abre `next` (por defecto, lo guardado). */
  const save = (next?: { id: string | null }) =>
    act(async () => {
      if (!portValid) throw new Error(`${t.port}: ${t.portHint}`);
      const { tuning: chosen, ...values } = draft;
      const kept = storedTuning(chosen);
      const profile: LlamaProfileDto = {
        id: selectedId ?? "",
        ...values,
        name: draft.name.trim() || ggufModelLabel(draft.modelPath),
        ...(kept === undefined ? {} : { tuning: kept }),
      };
      const saved = await (selectedId === null ? llamaProfilesCreate : llamaProfilesUpdate)(profile);
      await reopen(next === undefined ? saved.profile.id : next.id);
    });

  const trySwitch = (id: string | null) => {
    if (id === selectedId && !(id === null && dirty)) return;
    if (dirty) setPendingSwitch({ id });
    else open(id, list ?? []);
  };
  const [seenRequest, setSeenRequest] = useState(request?.seq);
  /** Petición de «Proponer reparto» ya atendida: no se vuelve a mover la vista. */
  const [broughtUp, setBroughtUp] = useState<number>();
  useEffect(() => {
    if (request === undefined || request.seq === seenRequest || !ready) return;
    setSeenRequest(request.seq);
    if (request.id !== selectedId) trySwitch(request.id);
  });

  /* ── Pantalla ── */

  if (loadError !== null) {
    return (
      <Card className="law-profiles" title={t.editorTitle}>
        <EmptyState
          icon={<CircleAlert size={20} aria-hidden="true" />}
          title={t.storeUnreadable}
          description={loadError}
          action={
            <Button variant="secondary" size="sm" onClick={() => void load()}>
              {i18n.t.common.retry}
            </Button>
          }
        />
      </Card>
    );
  }

  return (
    <Card
      className="law-profiles"
      title={t.editorTitle}
      description={t.editorDescription}
      actions={dirty && <Badge variant="warning">{t.unsaved}</Badge>}
    >
      {list === null ? (
        <EmptyState title={t.loading} description={t.loadingDescription} />
      ) : (
        <>
          <ProfileToolbar
            profiles={list.map(({ profile }) => ({ value: profile.id, label: profile.name }))}
            selectedId={selectedId}
            name={draft.name}
            busy={busy}
            dirty={dirty}
            pendingSwitch={pendingSwitch}
            onSwitch={trySwitch}
            onSave={() => void save()}
            onSaveAndSwitch={() => {
              void save(pendingSwitch ?? undefined);
              setPendingSwitch(null);
            }}
            onDiscardAndSwitch={() => {
              open(pendingSwitch?.id ?? null, list);
              setPendingSwitch(null);
            }}
            onCancelSwitch={() => setPendingSwitch(null)}
            onRemove={() =>
              act(async () => {
                if (selectedId === null) return;
                await llamaProfilesDelete(selectedId);
                await reopen(null);
              })
            }
            error={error}
          />

          <div className="law-profiles__grid">
            <p className="law-profiles__section-title">{t.engineAndModel}</p>
            <PathField
              label={l.exe}
              kind="llamaExe"
              value={draft.exePath}
              placeholder={l.exePlaceholder}
              invalid={issues.exePath !== undefined}
              issue={issues.exePath}
              onCommit={(path) => patch({ exePath: path })}
              onError={setError}
            />
            <PathField
              label={l.model}
              kind="ggufModel"
              value={draft.modelPath}
              placeholder={l.modelPlaceholder}
              invalid={issues.modelPath !== undefined}
              issue={issues.modelPath}
              onCommit={(path) => patch({ modelPath: path })}
              onError={setError}
            />
            {model !== null && (
              <p className="law-profiles__hint law-profiles__field--wide">
                <Info size={14} aria-hidden="true" />
                {[
                  model.name ?? model.architecture,
                  formatCatalogSize(model.sizeBytes, i18n),
                  ...(model.contextLength === null
                    ? []
                    : [l.longestContext(formatInteger(model.contextLength, i18n.language))]),
                  model.expertCount === null
                    ? l.noExperts
                    : l.experts(formatInteger(model.expertCount, i18n.language)),
                ].join(" · ")}
              </p>
            )}

            <label className="law-profiles__field law-profiles__field--wide">
              <span className="law-profiles__field-label">{t.profileName}</span>
              <input
                className="law-profiles__input"
                value={draft.name}
                onChange={(event) => patch({ name: event.target.value })}
              />
              <small className="law-profiles__hint law-profiles__hint--block">{l.nameHint}</small>
            </label>
            <NumberField
              label={t.port}
              value={draft.port}
              onCommit={(port) => patch({ port })}
              invalid={!portValid}
              hint={t.portHint}
            />
          </div>

          {model !== null && (
            <SplitProposal
              exePath={draft.exePath}
              modelPath={draft.modelPath}
              tuning={draft.tuning}
              savedId={dirty ? null : selectedId}
              onAccept={(tuning) => patch({ tuning })}
              onOpenSpeedTests={onOpenSpeedTests}
              bringUp={request?.split === true && request.id === selectedId && broughtUp !== request.seq}
              onBroughtUp={() => setBroughtUp(request?.seq)}
            />
          )}

          <div className="law-profiles__advanced">
            <h3 className="law-tuning__title">{i18n.t.tuning.title}</h3>
            {model !== null && check!.notice !== null && (
              <p className="law-tuning__notice" role="status">
                <TriangleAlert size={16} aria-hidden="true" />
                {uiText(check!.notice, i18n)}
              </p>
            )}
            {model !== null ? (
              <TuningFields
                knobs={check!.tuning}
                tuning={draft.tuning}
                issues={issues}
                onChange={(next) => patch({ tuning: next })}
              />
            ) : (
              // Con el modelo elegido pero sin leer aún, no se dice nada; si no
              // se puede leer, lo dice su campo.
              draft.modelPath.trim() === "" && (
                <p className="law-profiles__hint">
                  <Info size={14} aria-hidden="true" />
                  {i18n.t.tuning.chooseModelFirst}
                </p>
              )
            )}
          </div>
        </>
      )}
    </Card>
  );
}
