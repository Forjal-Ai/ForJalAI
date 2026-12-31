/**
 * Formulario de los perfiles de Strata (T6; `ProfileEditor` elige el motor).
 *
 * Un perfil de Strata es una instalación y la configuración de un modelo (el
 * archivo `strata-….json` que escribe Strata al prepararlo). Las dos se
 * eligen de lo que ya hay en el equipo o se buscan a mano («Otra carpeta…»,
 * «Otro archivo…»). El modelo no se escribe: lo dice ese archivo, y lo lee
 * Rust (`strata_profile_check`), que también dice qué se puede ajustar en él
 * y valida al guardar. Los ajustes van en el perfil: el archivo de Strata no
 * se toca. Esta pantalla no arranca nada.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { CircleAlert, Info } from "lucide-react";
import { Badge, Button, Card, EmptyState, Select, type SelectOption } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { formatInteger } from "../../i18n/format";
import { engineInstallationsScan } from "../../lib/engineInstallations";
import { useKeptNote } from "../../lib/keptState";
import { describeRejection, notifyProfilesChanged, onProfilesChanged } from "../../lib/profiles";
import { strataInstallRootFromExe } from "../../lib/strataGuided";
import { strataModelsScan } from "../../lib/strataModels";
import {
  strataProfileCheck,
  strataProfilesCreate,
  strataProfilesDelete,
  strataProfilesList,
  strataProfilesUpdate,
  type StrataProfileCheckDto,
  type StrataProfileDto,
  type StrataProfileEnvelopeDto,
} from "../../lib/strataService";
import { keepOffered, sameTuning, storedTuning, type Tuning } from "../../lib/tuning";
import { FieldMsg, NumberField, PathField, hasError, mapIssues, useDebounced } from "./field-helpers";
import { useMounted } from "./guided/useMounted";
import type { EngineProfileEditorProps } from "./ProfileEditor";
import { ProfileToolbar } from "./ProfileToolbar";
import { TuningFields } from "./TuningFields";
import "./engine-studio.css";

/** Lo que se edita; el resto del perfil sale de la configuración. */
type Draft = Pick<StrataProfileDto, "name" | "installRoot" | "runConfig" | "port"> & { tuning: Tuning };

const DEFAULT_PORT = 8080;
/** Valor del desplegable para buscar la ruta a mano. */
const OTHER = "other";

const sameDraft = (a: Draft, b: Draft) =>
  a.name === b.name &&
  a.installRoot === b.installRoot &&
  a.runConfig === b.runConfig &&
  a.port === b.port &&
  sameTuning(a.tuning, b.tuning);
const samePath = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** Elegir una ruta de las que hay en el equipo o, con `OTHER`, buscarla. */
function KnownPathSelect({
  label,
  known,
  emptyLabel,
  otherLabel,
  value,
  custom,
  onSelect,
}: {
  label: string;
  known: SelectOption[];
  /** Opción sin elegir (`undefined` = no hay). */
  emptyLabel?: string;
  otherLabel: string;
  value: string;
  custom: boolean;
  onSelect: (path: string, custom: boolean) => void;
}) {
  const match = known.find((option) => samePath(option.value, value));
  return (
    <Select
      label={label}
      options={[
        ...(emptyLabel === undefined ? [] : [{ value: "", label: emptyLabel }]),
        ...known,
        { value: OTHER, label: otherLabel },
      ]}
      value={custom ? OTHER : (match?.value ?? "")}
      onValueChange={(next) => (next === OTHER ? onSelect("", true) : onSelect(next, false))}
    />
  );
}

export function StrataProfileStudio({ request, onDirtyChange }: EngineProfileEditorProps) {
  const i18n = useI18n();
  const t = i18n.t.profiles;
  const s = t.strata;
  const mounted = useMounted();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;

  const [list, setList] = useState<StrataProfileEnvelopeDto[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [installs, setInstalls] = useState<SelectOption[] | null>(null);
  const [configs, setConfigs] = useState<SelectOption[] | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<Draft>({
    name: "",
    installRoot: "",
    runConfig: "",
    port: DEFAULT_PORT,
    tuning: {},
  });
  const [baseline, setBaseline] = useState<Draft>(draft);
  const [customRoot, setCustomRoot] = useState(false);
  const [customConfig, setCustomConfig] = useState(false);
  const [pendingSwitch, setPendingSwitch] = useState<{ id: string | null } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const dirty = !sameDraft(draft, baseline);
  useEffect(() => onDirtyChange?.("strata", dirty), [onDirtyChange, dirty]);
  const ready = list !== null && installs !== null && configs !== null;
  const patch = (change: Partial<Draft>) => setDraft((current) => ({ ...current, ...change }));

  /* ── Lectura: perfiles, instalaciones de la app y modelos preparados ── */

  const open = useCallback(
    (id: string | null, from: StrataProfileEnvelopeDto[], roots: SelectOption[], models: SelectOption[]) => {
      const stored = from.find((item) => item.profile.id === id)?.profile;
      const next: Draft =
        stored === undefined
          ? { name: "", installRoot: roots[0]?.value ?? "", runConfig: "", port: DEFAULT_PORT, tuning: {} }
          : {
              name: stored.name,
              installRoot: stored.installRoot,
              runConfig: stored.runConfig,
              port: stored.port,
              tuning: stored.tuning ?? {},
            };
      setDraft(next);
      setBaseline(next);
      setSelectedId(stored?.id ?? null);
      setCustomRoot(!roots.some((option) => samePath(option.value, next.installRoot)));
      setCustomConfig(
        stored !== undefined && !models.some((option) => samePath(option.value, next.runConfig)),
      );
      setError(null);
    },
    [],
  );

  // La primera carga abre el perfil pedido; las peticiones siguientes, abajo.
  const requested = useRef(request);
  requested.current = request;
  /** Lo que había en el formulario al salir de la página. */
  const left = useKeptNote<{ id: string | null; draft: Draft }>("engines.draft.strata");
  const load = useCallback(async () => {
    setLoadError(null);
    try {
      const [profiles, found, scan] = await Promise.all([
        strataProfilesList(),
        // Sin instalaciones o modelos que ofrecer, quedan «Otra carpeta…» y
        // «Otro archivo…».
        engineInstallationsScan([]).catch(() => null),
        strataModelsScan().catch(() => null),
      ]);
      if (!mounted.current) return;
      const roots = (found?.installations ?? []).flatMap((installation) => {
        const root = strataInstallRootFromExe(installation.exePath);
        return installation.engineId === "strata" && installation.source === "appInstallation" && root !== null
          ? [{ version: installation.version ?? "", root }]
          : [];
      })
        // La más nueva primero: es la que se propone en un perfil nuevo.
        .sort((a, b) => b.version.localeCompare(a.version, undefined, { numeric: true }))
        .map(({ version, root }) => ({
          value: root,
          label: i18nRef.current.t.profiles.strata.installedByApp(version === "" ? null : version),
        }));
      const models = (scan?.runConfigs ?? []).map((config) => ({
        value: config.path,
        label: config.modelName ?? config.tag,
      }));
      setList(profiles);
      setInstalls(roots);
      setConfigs(models);
      const first = requested.current === undefined ? (profiles[0]?.profile.id ?? null) : requested.current.id;
      const before = left.read();
      if (before !== undefined && (before.id === null || profiles.some((item) => item.profile.id === before.id))) {
        open(before.id, profiles, roots, models);
        setDraft(before.draft);
        setCustomRoot(!roots.some((option) => samePath(option.value, before.draft.installRoot)));
        setCustomConfig(
          before.draft.runConfig !== "" &&
            !models.some((option) => samePath(option.value, before.draft.runConfig)),
        );
      } else {
        open(first, profiles, roots, models);
      }
    } catch (rejection) {
      if (mounted.current) setLoadError(describeRejection(rejection, i18nRef.current));
    }
  }, [mounted, open, left]);
  useEffect(() => {
    void load();
  }, [load]);
  useEffect(() => {
    if (ready) left.write({ id: selectedId, draft });
  }, [left, ready, selectedId, draft]);

  // Borrado o creado en otra parte (lista de perfiles, asistente): se relee
  // la lista. Si era el que estaba abierto, se pasa a uno nuevo.
  const latest = useRef({ selectedId, installs, configs });
  latest.current = { selectedId, installs, configs };
  useEffect(
    () =>
      onProfilesChanged(() => {
        void strataProfilesList()
          .then((profiles) => {
            if (!mounted.current) return;
            setList(profiles);
            const now = latest.current;
            if (now.selectedId !== null && !profiles.some((item) => item.profile.id === now.selectedId)) {
              open(null, profiles, now.installs ?? [], now.configs ?? []);
            }
          })
          .catch(() => {
            // Se conserva la lista anterior; guardar dirá el error.
          });
      }),
    [mounted, open],
  );

  /* ── Comprobación de los dos archivos ── */

  const installRoot = useDebounced(draft.installRoot, 400);
  const runConfig = useDebounced(draft.runConfig, 400);
  const tuning = useDebounced(draft.tuning, 400);
  const [check, setCheck] = useState<(StrataProfileCheckDto & { runConfig: string }) | null>(null);
  useEffect(() => {
    if (!ready) return;
    let current = true;
    strataProfileCheck(installRoot, runConfig, tuning)
      .then((result) => {
        if (!current) return;
        setCheck({ ...result, runConfig });
        // Al elegir otro modelo se quedan solo los ajustes que admite.
        if (result.config !== null) {
          setDraft((now) => {
            const kept = keepOffered(now.tuning, result.tuning);
            return now.runConfig !== runConfig || kept === now.tuning ? now : { ...now, tuning: kept };
          });
        }
      })
      .catch(() => current && setCheck(null));
    return () => {
      current = false;
    };
  }, [ready, installRoot, runConfig, tuning]);
  // Lo comprobado solo vale para el archivo que está puesto ahora.
  const config = check !== null && check.runConfig === draft.runConfig ? check.config : null;
  const knobs = config === null ? [] : check!.tuning;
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
    const profiles = await strataProfilesList();
    if (!mounted.current) return;
    setList(profiles);
    open(id, profiles, installs ?? [], configs ?? []);
    notifyProfilesChanged();
  };

  const portValid = draft.port >= 1_024 && draft.port <= 65_535;

  /** Guarda y abre `next` (por defecto, lo guardado). */
  const save = async (next?: { id: string | null }): Promise<void> => {
    const stored = list?.find((item) => item.profile.id === selectedId)?.profile;
    await act(async () => {
      if (!portValid) throw new Error(`${t.port}: ${s.portHint}`);
      const info = (await strataProfileCheck(draft.installRoot, draft.runConfig)).config;
      // Sin poder leer el archivo solo se guarda si no ha cambiado (p. ej.
      // renombrar un perfil cuyo disco no está conectado).
      const source =
        info ?? (stored?.runConfig === draft.runConfig ? stored : null);
      if (source === null) throw new Error(s.needsModel);
      const { tuning: chosen, ...values } = draft;
      const kept = storedTuning(chosen);
      const profile: StrataProfileDto = {
        id: selectedId ?? "",
        ...values,
        name: draft.name.trim() || (info?.label ?? source.model),
        family: source.family,
        model: source.model,
        contextTokens: source.contextTokens,
        // Con un contexto elegido, Rust pone ese en el perfil.
        ...(kept === undefined ? {} : { tuning: kept }),
      };
      const saved = await (selectedId === null ? strataProfilesCreate : strataProfilesUpdate)(profile);
      await reopen(next === undefined ? saved.profile.id : next.id);
    });
  };

  const trySwitch = (id: string | null) => {
    if (id === selectedId && !(id === null && dirty)) return;
    if (dirty) setPendingSwitch({ id });
    else open(id, list ?? [], installs ?? [], configs ?? []);
  };
  const [seenRequest, setSeenRequest] = useState(request?.seq);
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
      {!ready ? (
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
              open(pendingSwitch?.id ?? null, list, installs, configs);
              setPendingSwitch(null);
            }}
            onCancelSwitch={() => setPendingSwitch(null)}
            onRemove={() =>
              act(async () => {
                if (selectedId === null) return;
                await strataProfilesDelete(selectedId);
                await reopen(null);
              })
            }
            error={error}
          />

          <div className="law-profiles__grid">
            <p className="law-profiles__section-title">{t.engineAndModel}</p>

            <div className="law-profiles__field">
              <KnownPathSelect
                label={s.install}
                known={installs}
                otherLabel={s.otherFolder}
                value={draft.installRoot}
                custom={customRoot}
                onSelect={(path, custom) => {
                  setCustomRoot(custom);
                  patch({ installRoot: path });
                }}
              />
              {!customRoot && <FieldMsg issue={issues.installRoot} />}
            </div>
            <div className="law-profiles__field">
              <KnownPathSelect
                label={t.model}
                known={configs}
                emptyLabel={s.chooseModel}
                otherLabel={s.otherFile}
                value={draft.runConfig}
                custom={customConfig}
                onSelect={(path, custom) => {
                  setCustomConfig(custom);
                  patch({ runConfig: path });
                }}
              />
              {!customConfig && <FieldMsg issue={issues.runConfig} />}
            </div>

            {customRoot && (
              <PathField
                label={s.folder}
                kind="strataFolder"
                value={draft.installRoot}
                placeholder={s.folderPlaceholder}
                invalid={issues.installRoot !== undefined}
                issue={issues.installRoot}
                onCommit={(path) => patch({ installRoot: path })}
              />
            )}
            {customConfig && (
              <PathField
                label={s.config}
                kind="strataConfig"
                value={draft.runConfig}
                placeholder={s.configPlaceholder}
                invalid={hasError(issues, ["runConfig"])}
                issue={issues.runConfig}
                onCommit={(path) => patch({ runConfig: path })}
              />
            )}
            {config !== null && (
              <p className="law-profiles__hint law-profiles__field--wide">
                <Info size={14} aria-hidden="true" />
                {s.configSummary(config.label ?? config.model, formatInteger(config.contextTokens, i18n.language))}
                {config.label === null && ` ${s.notInCatalog}`}
              </p>
            )}

            <label className="law-profiles__field law-profiles__field--wide">
              <span className="law-profiles__field-label">{t.profileName}</span>
              <input
                className="law-profiles__input"
                value={draft.name}
                onChange={(event) => patch({ name: event.target.value })}
              />
              <small className="law-profiles__hint law-profiles__hint--block">{s.nameHint}</small>
            </label>

            <NumberField
              label={t.port}
              value={draft.port}
              onCommit={(port) => patch({ port })}
              invalid={!portValid}
              hint={s.portHint}
            />
          </div>

          <div className="law-profiles__advanced">
            <h3 className="law-tuning__title">{i18n.t.tuning.title}</h3>
            {knobs.length > 0 ? (
              <TuningFields
                knobs={knobs}
                tuning={draft.tuning}
                issues={issues}
                onChange={(next) => patch({ tuning: next })}
              />
            ) : (
              // Con el archivo elegido pero sin leer aún, no se dice nada; si
              // no se puede leer, lo dice su campo.
              (config !== null || draft.runConfig.trim() === "") && (
                <p className="law-profiles__hint">
                  <Info size={14} aria-hidden="true" />
                  {config === null ? i18n.t.tuning.chooseModelFirst : i18n.t.tuning.noneAvailable}
                </p>
              )
            )}
          </div>
        </>
      )}
    </Card>
  );
}
