/**
 * Fase 2.1E.1 — Formulario de los perfiles de Basalt (`ProfileEditor` elige
 * el motor).
 * Fase 2.1E.1A — Selectores nativos de rutas, comprobación en disco,
 * autodetección de Python y usabilidad del formulario.
 *
 * Gestiona perfiles de arranque de Basalt guardados por el backend Rust
 * (comandos IPC `profiles_*`). La validación definitiva vive en Rust: la UI
 * muestra sus hallazgos por campo, pero nunca escribe en disco ni inventa
 * rutas. Los selectores usan el diálogo nativo de Windows (plugin oficial
 * `tauri-plugin-dialog`, permiso mínimo `dialog:allow-open`); cancelar no
 * altera el valor. La comprobación en disco (`paths_check`) y la
 * autodetección de Python (`python_detect`) solo leen metadatos: nunca
 * ejecutan binarios. Esta pantalla NO inicia ni detiene el motor.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { CircleAlert, Info, RefreshCw } from "lucide-react";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  Select,
  Toggle,
  type SelectOption,
} from "../../components";
import {
  KV_OPTIONS,
  asCommandError,
  describeRejection,
  newProfileDraft,
  notifyProfilesChanged,
  onProfilesChanged,
  pathsCheck,
  profilesCreate,
  profilesDelete,
  profilesDuplicate,
  profilesEqual,
  profilesList,
  profilesSupported,
  profilesUpdate,
  profilesValidate,
  pythonDetect,
  type EngineProfileDto,
  type ExpertCacheDto,
  type GpuSelectionDto,
  type KvCacheDto,
  type PleIoDto,
  type StoredProfileDto,
  type ValidationReportDto,
} from "../../lib/profiles";
import {
  FieldMsg,
  NumberField,
  NumberListField,
  PathField,
  errorFor,
  hasError,
  mapIssues,
  useDebounced,
  type FieldIssue,
} from "./field-helpers";
import type { EngineProfileEditorProps } from "./ProfileEditor";
import { ProfileToolbar } from "./ProfileToolbar";
import "./engine-studio.css";
import { useI18n } from "../../i18n/I18nProvider";
import { formatInteger } from "../../i18n/format";
import type { I18n } from "../../i18n";
import { useKeptNote } from "../../lib/keptState";
import { uiText } from "../../lib/uiText";
import {
  basaltTuningOptions,
  keepOffered,
  storedTuning,
  type BasaltTuningDto,
  type Tuning,
} from "../../lib/tuning";
import { CardsField, ContextSizes, TuningFields } from "./TuningFields";

type StudioStatus = "loading" | "ready" | "error";

/** Estado visible de la autodetección de Python (nunca inventa datos). La
 *  frase se compone al pintar, en el idioma activo (T3b, fase 4a-2). */
type PythonHintCode = "chooseExe" | "notDerivable" | "missing" | "detectedFilled" | "detectedKept" | "failed";
type PythonHint = { kind: "ok" | "warn" | "info"; code: PythonHintCode; path: string };

function gpuKindOptions(i18n: I18n): SelectOption[] {
  const t = i18n.t.profiles.gpuKind;
  return [
    { value: "auto", label: t.auto },
    { value: "all", label: t.all },
    { value: "cards", label: t.cards },
  ];
}

function gpuModeOptions(i18n: I18n): SelectOption[] {
  const t = i18n.t.profiles;
  return [
    { value: "", label: t.gpuModeNone },
    { value: "peer", label: t.gpuModePeer },
    { value: "split", label: t.gpuModeSplit },
  ];
}

function expertCacheOptions(i18n: I18n): SelectOption[] {
  const t = i18n.t.profiles;
  return [
    { value: "auto", label: t.expertAuto },
    { value: "count", label: t.expertCount },
  ];
}

export function ProfileStudio({ request, onDirtyChange }: EngineProfileEditorProps) {
  const i18n = useI18n();
  const t = i18n.t.profiles;
  const [status, setStatus] = useState<StudioStatus>("loading");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [storedList, setStoredList] = useState<StoredProfileDto[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<EngineProfileDto>(newProfileDraft);
  const [baseline, setBaseline] = useState<EngineProfileDto>(() => newProfileDraft());
  const [advanced, setAdvanced] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionIssues, setActionIssues] = useState<Record<string, FieldIssue>>({});
  const [pendingSwitch, setPendingSwitch] = useState<{ id: string | null } | null>(null);
  const [report, setReport] = useState<ValidationReportDto | null>(null);
  const [validateUnavailable, setValidateUnavailable] = useState(false);
  const [touched, setTouched] = useState<Set<string>>(() => new Set());
  const [attemptedSave, setAttemptedSave] = useState(false);
  const [pythonHint, setPythonHint] = useState<PythonHint | null>(null);
  const [detectingPython, setDetectingPython] = useState(false);

  const dirty = !profilesEqual(draft, baseline);
  const isExisting = selectedId !== null;
  useEffect(() => onDirtyChange?.("basalt", dirty), [onDirtyChange, dirty]);

  /* ── Carga y selección de perfiles ─────────────────────────────── */

  const applyProfile = useCallback((id: string | null, list: StoredProfileDto[]) => {
    if (id === null) {
      const fresh = newProfileDraft();
      setDraft(fresh);
      setBaseline(fresh);
      setSelectedId(null);
    } else {
      const stored = list.find((item) => item.profile.id === id);
      if (stored === undefined) return;
      setDraft(stored.profile);
      setBaseline(stored.profile);
      setSelectedId(id);
    }
    // Al cambiar de perfil se reinician la interacción y las pistas.
    setTouched(new Set());
    setAttemptedSave(false);
    setPythonHint(null);
  }, []);

  const loadList = useCallback(
    async (preferredId?: string | null) => {
      try {
        const list = await profilesList();
        setStoredList(list);
        setLoadError(null);
        setStatus("ready");
        const keep =
          preferredId !== undefined
            ? preferredId
            : selectedId !== null && list.some((item) => item.profile.id === selectedId)
              ? selectedId
              : (list[0]?.profile.id ?? null);
        applyProfile(keep, list);
        return list;
      } catch (rejection) {
        setLoadError(describeRejection(rejection, i18n));
        setStatus("error");
        return null;
      }
    },
    [applyProfile, selectedId],
  );

  /** Lo que había en el formulario al salir de la página. */
  const left = useKeptNote<{ id: string | null; draft: EngineProfileDto }>("engines.draft.basalt");
  const mounted = useRef(false);
  useEffect(() => {
    if (mounted.current || status !== "loading") return;
    mounted.current = true;
    const before = left.read();
    if (before === undefined) {
      void loadList(request?.id);
      return;
    }
    void loadList(before.id).then((list) => {
      if (list === null) return;
      if (before.id === null || list.some((item) => item.profile.id === before.id)) setDraft(before.draft);
    });
  }, [status, loadList, left]);
  useEffect(() => {
    if (status === "ready") left.write({ id: selectedId, draft });
  }, [left, status, selectedId, draft]);

  // Creado o borrado en otra parte (lista de perfiles, asistente): se relee
  // la lista. Si era el que estaba abierto, se pasa a uno nuevo.
  const openId = useRef(selectedId);
  openId.current = selectedId;
  useEffect(
    () =>
      onProfilesChanged(() => {
        void profilesList()
          .then((list) => {
            setStoredList(list);
            const id = openId.current;
            if (id !== null && !list.some((item) => item.profile.id === id)) applyProfile(null, list);
          })
          .catch(() => {
            // Se conserva la lista anterior; guardar dirá el error.
          });
      }),
    [applyProfile],
  );

  /* ── Validación diferida (la definitiva la hace Rust al guardar) ── */

  const debouncedDraft = useDebounced(draft, 400);
  const validateSeq = useRef(0);
  useEffect(() => {
    if (status !== "ready" || !profilesSupported()) return;
    const seq = ++validateSeq.current;
    // Lógica (config.rs) y comprobación en disco (paths.rs) viajan juntas:
    // ambas usan los mismos nombres de campo, así que se fusionan en un
    // único informe antes de mapear por campo.
    void Promise.allSettled([
      profilesValidate(debouncedDraft),
      pathsCheck({
        exePath: debouncedDraft.exePath,
        modelPath: debouncedDraft.modelPath,
        pythonPath: debouncedDraft.pythonPath,
      }),
    ]).then(([validation, paths]) => {
      if (validateSeq.current !== seq) return;
      if (validation.status === "rejected") {
        setReport(null);
        setValidateUnavailable(true);
        return;
      }
      setValidateUnavailable(false);
      const issues = [...validation.value.issues, ...(paths.status === "fulfilled" ? paths.value : [])];
      setReport({ ok: issues.every((issue) => issue.severity !== "error"), issues });
    });
  }, [debouncedDraft, status]);

  /* ── Lo que admite el modelo elegido (lo dice Rust por su nombre) ── */

  const [options, setOptions] = useState<BasaltTuningDto | null>(null);
  const modelPath = debouncedDraft.modelPath;
  useEffect(() => {
    if (status !== "ready" || !profilesSupported()) return;
    let current = true;
    void basaltTuningOptions(modelPath).then((result) => {
      if (!current) return;
      setOptions(result);
      if (result === null) return;
      // Al elegir otro modelo se quedan solo los ajustes que admite.
      setDraft((now) => {
        const chosen = now.tuning ?? {};
        const kept = keepOffered(chosen, result.knobs);
        return now.modelPath !== modelPath || kept === chosen ? now : { ...now, tuning: storedTuning(kept) };
      });
    });
    return () => {
      current = false;
    };
  }, [modelPath, status]);

  /* El interruptor antiguo «Expertos residentes» es una de las opciones de
   * «Dónde viven los expertos»: si el modelo la ofrece, se enseña ahí. */
  const choosesStore = options?.knobs.some((knob) => knob.id === "expertStore") ?? false;
  const tuning: Tuning =
    choosesStore && draft.residentExperts && draft.tuning?.expertStore === undefined
      ? { ...draft.tuning, expertStore: "resident" }
      : (draft.tuning ?? {});
  const setTuning = (next: Tuning) =>
    patchDraft({ tuning: storedTuning(next), ...(choosesStore ? { residentExperts: false } : {}) });
  const kvUnlisted = options?.kv != null && !options.kv.includes(draft.kv);

  const rawIssues: Record<string, FieldIssue> = {
    ...(report !== null ? mapIssues(report, i18n) : {}),
    ...actionIssues,
  };

  /* En perfiles nuevos, los errores solo aparecen tras interactuar con el
   * campo o intentar guardar; los avisos se muestran siempre. Así el
   * formulario no se llena de rojo antes de tocarlo, y la validación
   * definitiva sigue siendo la de Rust al guardar. */
  const suppressErrors = !isExisting && !attemptedSave;
  const issues: Record<string, FieldIssue> = {};
  for (const [field, issue] of Object.entries(rawIssues)) {
    // Un ajuste fino solo tiene hallazgos si se ha tocado.
    const untouched = !touched.has(field) && !field.startsWith("tuning.");
    if (suppressErrors && issue.level === "error" && untouched) continue;
    issues[field] = issue;
  }
  const badgeVisible = report !== null && (isExisting || attemptedSave || touched.size > 0);

  const mark = (field: string) =>
    setTouched((current) => {
      if (current.has(field)) return current;
      const next = new Set(current);
      next.add(field);
      return next;
    });

  /* ── Autodetección de Python (Fase 2.1E.1A) ────────────────────── */

  const detectPython = useCallback(
    async (exePath: string, autoFillIfEmpty: boolean) => {
      if (exePath.trim() === "") {
        setPythonHint({ kind: "info", code: "chooseExe", path: "" });
        return;
      }
      setDetectingPython(true);
      try {
        const result = await pythonDetect(exePath);
        if (!result.detected) {
          setPythonHint({ kind: "info", code: "notDerivable", path: "" });
        } else if (!result.exists) {
          setPythonHint({ kind: "warn", code: "missing", path: result.path ?? "" });
        } else if (autoFillIfEmpty && draft.pythonPath === null) {
          // Campo vacío: se propone la ruta detectada y se etiqueta su origen.
          patchDraft({ pythonPath: result.path });
          mark("pythonPath");
          setPythonHint({ kind: "ok", code: "detectedFilled", path: result.path ?? "" });
        } else {
          // Ya había una ruta escrita a mano: no se toca sin autorización del
          // usuario; solo se informa de lo que hay junto a la instalación.
          setPythonHint({ kind: "ok", code: "detectedKept", path: result.path ?? "" });
        }
      } catch {
        setPythonHint({ kind: "warn", code: "failed", path: "" });
      } finally {
        setDetectingPython(false);
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [draft.pythonPath],
  );

  /* ── Edición del borrador ───────────────────────────────────────── */

  const patchDraft = (patch: Partial<EngineProfileDto>) =>
    setDraft((current) => ({ ...current, ...patch }));

  const setGpuKind = (kind: string) => {
    let gpu: GpuSelectionDto;
    if (kind === "all") gpu = { kind: "all" };
    else if (kind === "cards")
      gpu = { kind: "cards", cards: draft.gpu.kind === "cards" ? draft.gpu.cards : [] };
    else gpu = { kind: "auto" };
    mark("gpu");
    patchDraft({ gpu });
  };

  const setGpuCards = (cards: number[]) =>
    setDraft((current) =>
      current.gpu.kind === "cards"
        ? { ...current, gpu: { kind: "cards", cards } }
        : current,
    );

  const gpuKindValue =
    draft.gpu.kind === "auto" ? "auto" : draft.gpu.kind === "all" ? "all" : "cards";
  const gpuCardsValue = draft.gpu.kind === "cards" ? draft.gpu.cards : [];

  const setExpertCacheMode = (mode: string) => {
    let expertCache: ExpertCacheDto;
    if (mode === "count")
      expertCache = {
        mode: "count",
        value: draft.expertCache.mode === "count" ? draft.expertCache.value : 8,
      };
    else expertCache = { mode: "auto" };
    patchDraft({ expertCache });
  };

  /* ── Cambio de perfil con bloqueo por cambios sin guardar ───────── */

  const trySwitch = (id: string | null) => {
    if (id === selectedId) return;
    setActionError(null);
    setActionIssues({});
    if (dirty) {
      setPendingSwitch({ id });
      return;
    }
    applyProfile(id, storedList);
  };

  // La petición con la que se montó la atiende la primera carga.
  const [seenRequest, setSeenRequest] = useState(request?.seq);
  useEffect(() => {
    if (request === undefined || request.seq === seenRequest || status !== "ready") return;
    setSeenRequest(request.seq);
    trySwitch(request.id);
  });

  /* ── Operaciones de guardado ────────────────────────────────────── */

  const runAction = async (fn: () => Promise<void>) => {
    setBusy(true);
    setActionError(null);
    setActionIssues({});
    try {
      await fn();
      return true;
    } catch (rejection) {
      const commandError = asCommandError(rejection);
      if (commandError !== null) {
        setActionError(uiText(commandError.message, i18n));
        if (commandError.issues.length > 0) {
          setActionIssues(mapIssues({ ok: false, issues: commandError.issues }, i18n));
        }
      } else {
        setActionError(describeRejection(rejection, i18n));
      }
      return false;
    } finally {
      setBusy(false);
    }
  };

  const save = async (): Promise<boolean> => {
    // Intentar guardar siempre revela los errores restantes del formulario.
    setAttemptedSave(true);
    const profile = draft;
    return runAction(async () => {
      const saved = isExisting
        ? await profilesUpdate(profile)
        : await profilesCreate(profile);
      const list = await profilesList();
      setStoredList(list);
      applyProfile(saved.profile.id, list);
      // T0.I6-A: mutación confirmada por el backend: se notifica a los
      // consumidores de la lista (el selector del supervisor se re-lee SIN
      // reiniciar la aplicación ni depender de un remontaje).
      notifyProfilesChanged();
    });
  };

  const duplicate = () =>
    runAction(async () => {
      if (selectedId === null) return;
      const saved = await profilesDuplicate(selectedId);
      const list = await profilesList();
      setStoredList(list);
      applyProfile(saved.profile.id, list);
      notifyProfilesChanged();
    });

  const remove = () =>
    runAction(async () => {
      if (selectedId === null) return;
      await profilesDelete(selectedId);
      const list = await profilesList();
      setStoredList(list);
      applyProfile(list[0]?.profile.id ?? null, list);
      notifyProfilesChanged();
    });

  /* ── Render ─────────────────────────────────────────────────────── */

  if (status === "error") {
    return (
      <Card className="law-profiles" title={t.editorTitle}>
        <EmptyState
          icon={<CircleAlert size={20} aria-hidden="true" />}
          title={t.storeUnreadable}
          description={loadError ?? t.backendNoAnswer}
          action={
            <Button variant="secondary" size="sm" onClick={() => { setStatus("loading"); void loadList(undefined); }}>
              {i18n.t.common.retry}
            </Button>
          }
        />
      </Card>
    );
  }

  const errorCount = Object.values(issues).filter((i) => i.level === "error").length;
  const warningCount = Object.values(issues).filter((i) => i.level === "warning").length;

  return (
    <Card
      className="law-profiles"
      title={t.editorTitle}
      description={t.editorDescription}
      actions={
        <div className="law-profiles__actions">
          {dirty && <Badge variant="warning">{t.unsaved}</Badge>}
          {badgeVisible && (
            <Badge variant={errorCount > 0 ? "danger" : warningCount > 0 ? "warning" : "success"}>
              {errorCount > 0
                ? t.errors(errorCount)
                : warningCount > 0
                  ? t.warnings(warningCount)
                  : t.validated}
            </Badge>
          )}
        </div>
      }
    >
      {status === "loading" ? (
        <EmptyState title={t.loading} description={t.loadingDescription} />
      ) : (
        <>
          <ProfileToolbar
            profiles={storedList.map((item) => ({ value: item.profile.id, label: item.profile.name }))}
            selectedId={selectedId}
            name={draft.name}
            busy={busy}
            dirty={dirty}
            pendingSwitch={pendingSwitch}
            onSwitch={trySwitch}
            onSave={() => void save()}
            onSaveAndSwitch={async () => {
              const pending = pendingSwitch;
              if (await save()) applyProfile(pending?.id ?? null, storedList);
              setPendingSwitch(null);
            }}
            onDiscardAndSwitch={() => {
              applyProfile(pendingSwitch?.id ?? null, storedList);
              setPendingSwitch(null);
            }}
            onCancelSwitch={() => setPendingSwitch(null)}
            onDuplicate={() => void duplicate()}
            onRemove={remove}
            error={actionError}
          />

          {validateUnavailable && (
            <p className="law-profiles__hint">
              <Info size={14} aria-hidden="true" />
              {t.validateUnavailable}
            </p>
          )}

          {/* ── Modo simple ── */}
          <div className="law-profiles__grid">
            <p className="law-profiles__section-title">{t.engineAndModel}</p>

            <label className="law-profiles__field law-profiles__field--wide">
              <span className="law-profiles__field-label">{t.profileName}</span>
              <input
                className={errorFor(issues, "name") ? "law-profiles__input law-profiles__input--invalid" : "law-profiles__input"}
                value={draft.name}
                onChange={(event) => { mark("name"); patchDraft({ name: event.target.value }); }}
                placeholder={t.namePlaceholder}
              />
              <FieldMsg issue={issues.name} />
            </label>

            <PathField
              label={t.exeLabel}
              kind="engineExe"
              value={draft.exePath}
              placeholder={t.exePlaceholder}
              invalid={hasError(issues, ["exePath"])}
              issue={issues.exePath}
              onCommit={(value) => { mark("exePath"); patchDraft({ exePath: value }); }}
              onPicked={(path) => {
                // Al elegir el exe: se propone el Python asociado solo si el
                // campo está vacío y la ruta existe; si ya hay una manual, se
                // informa pero no se toca (BUG-002).
                void detectPython(path, draft.pythonPath === null);
              }}
            />

            <PathField
              label={t.modelLabel}
              kind="basaltModel"
              value={draft.modelPath}
              placeholder={t.modelPlaceholder}
              invalid={hasError(issues, ["modelPath"])}
              issue={issues.modelPath}
              onCommit={(value) => { mark("modelPath"); patchDraft({ modelPath: value }); }}
            />

            <p className="law-profiles__section-title">{t.service}</p>

            <NumberField
              label={t.port}
              value={draft.port}
              onCommit={(port) => { mark("port"); patchDraft({ port }); }}
              invalid={hasError(issues, ["port"])}
              hint={t.portHint}
            />

            <div className="law-profiles__field">
              <NumberField
                label={t.maxContext}
                value={draft.maxContext}
                onCommit={(maxContext) => { mark("maxContext"); patchDraft({ maxContext }); }}
                invalid={hasError(issues, ["maxContext"])}
                hint={t.maxContextHint}
              />
              <ContextSizes
                min={1024}
                max={options?.maxContext ?? 1_048_576}
                value={draft.maxContext}
                onPick={(maxContext) => { mark("maxContext"); patchDraft({ maxContext }); }}
              />
            </div>

            <div className="law-profiles__field">
              <Select
                label={t.kvQuant}
                options={KV_OPTIONS.filter(
                  ({ value }) => value === draft.kv || (options?.kv?.includes(value) ?? true),
                ).map((option) => ({
                  value: option.value,
                  label: t.kvLabels[option.value] ?? option.label,
                }))}
                value={draft.kv}
                onValueChange={(value) => { mark("kv"); patchDraft({ kv: value as KvCacheDto }); }}
                className={hasError(issues, ["kv"]) ? "law-profiles__select--invalid" : undefined}
              />
              <FieldMsg
                issue={issues.kv ?? (kvUnlisted ? { level: "warning", message: i18n.t.tuning.basalt.kvUnlisted } : undefined)}
              />
            </div>
          </div>

          <Toggle
            checked={advanced}
            onChange={setAdvanced}
            label={t.advanced}
            description={t.advancedDescription}
          />

          {advanced && (
            <div className="law-profiles__advanced">
              <div className="law-profiles__grid">
                <p className="law-profiles__section-title">{t.pythonSection}</p>

                <PathField
                  label={t.pythonLabel}
                  kind="python"
                  value={draft.pythonPath ?? ""}
                  placeholder={t.pythonPlaceholder}
                  invalid={hasError(issues, ["pythonPath"])}
                  issue={issues.pythonPath}
                  onCommit={(value) => {
                    mark("pythonPath");
                    patchDraft({ pythonPath: value.trim() === "" ? null : value });
                  }}
                  trailing={
                    <>
                      <span className="law-profiles__path-actions">
                        <Button
                          variant="secondary"
                          size="sm"
                          icon={<RefreshCw size={14} aria-hidden="true" />}
                          disabled={detectingPython || draft.exePath.trim() === ""}
                          // Rellena solo si el campo está vacío; una ruta
                          // escrita a mano nunca se sobrescribe (BUG-002).
                          onClick={() => void detectPython(draft.exePath, draft.pythonPath === null)}
                        >
                          {detectingPython ? t.detecting : t.autodetect}
                        </Button>
                      </span>
                      {pythonHint !== null && (
                        <small
                          className={`law-profiles__path-status law-profiles__path-status--${pythonHint.kind}`}
                          role={pythonHint.kind === "warn" ? "alert" : undefined}
                        >
                          {t.python[pythonHint.code](pythonHint.path)}
                        </small>
                      )}
                      <small className="law-profiles__hint law-profiles__hint--block">
                        {t.pythonNote}
                      </small>
                    </>
                  }
                />

                <p className="law-profiles__section-title">GPU</p>

                <Select
                  label={t.gpuCards}
                  options={gpuKindOptions(i18n)}
                  value={gpuKindValue}
                  onValueChange={setGpuKind}
                />

                {draft.gpu.kind === "cards" && (
                  <div className="law-profiles__field">
                    <CardsField
                      label={t.cardIndexes}
                      values={gpuCardsValue}
                      onCommit={(cards) => { mark("gpu"); setGpuCards(cards); }}
                      invalid={hasError(issues, ["gpu"])}
                    />
                    <FieldMsg issue={issues.gpu} />
                  </div>
                )}

                <div className="law-profiles__field">
                  <Select
                    label={t.gpuMode}
                    options={gpuModeOptions(i18n)}
                    value={draft.gpuMode ?? ""}
                    onValueChange={(value) => {
                      mark("gpuMode");
                      patchDraft({ gpuMode: value === "" ? null : (value as "peer" | "split") });
                    }}
                    className={hasError(issues, ["gpuMode"]) ? "law-profiles__select--invalid" : undefined}
                  />
                  <FieldMsg issue={issues.gpuMode} />
                </div>

                <div className="law-profiles__field">
                  <NumberListField
                    label={t.gpuShare}
                    values={draft.gpuShare}
                    onCommit={(gpuShare) => { mark("gpuShare"); patchDraft({ gpuShare }); }}
                    invalid={hasError(issues, ["gpuShare"])}
                  />
                  <FieldMsg issue={issues.gpuShare} />
                </div>

                <p className="law-profiles__section-title">{t.memory}</p>

                <NumberField
                  label={t.peerReserve}
                  value={draft.peerReserveMib}
                  onCommit={(peerReserveMib) => { mark("peerReserveMib"); patchDraft({ peerReserveMib }); }}
                  invalid={hasError(issues, ["peerReserveMib"])}
                  hint={t.peerReserveHint}
                />
                <NumberField
                  label={t.vramReserve}
                  value={draft.vramReserveMib}
                  onCommit={(vramReserveMib) => { mark("vramReserveMib"); patchDraft({ vramReserveMib }); }}
                  invalid={hasError(issues, ["vramReserveMib"])}
                  hint={t.vramReserveHint}
                />
                <NumberField
                  label={t.ramReserve}
                  value={draft.ramReserveMib}
                  onCommit={(ramReserveMib) => { mark("ramReserveMib"); patchDraft({ ramReserveMib }); }}
                  hint={t.ramReserveHint}
                />

                <p className="law-profiles__section-title">{t.kvAndExperts}</p>

                <div className="law-profiles__field">
                  <NumberField
                    label={t.kvResident}
                    value={draft.kvResident}
                    onCommit={(kvResident) => { mark("kvResident"); patchDraft({ kvResident }); }}
                    invalid={hasError(issues, ["kvResident"])}
                    hint={t.kvResidentHint(formatInteger(20_480, i18n.language))}
                  />
                  <FieldMsg issue={issues.kvResident} />
                </div>

                <Select
                  label={t.expertCache}
                  options={expertCacheOptions(i18n)}
                  value={draft.expertCache.mode}
                  onValueChange={setExpertCacheMode}
                />
                {draft.expertCache.mode === "count" && (
                  <NumberField
                    label={t.blobs}
                    value={draft.expertCache.value}
                    onCommit={(value) => patchDraft({ expertCache: { mode: "count", value } })}
                    hint={t.blobsHint}
                  />
                )}

                <p className="law-profiles__section-title">{t.concurrency}</p>

                <NumberField
                  label={t.slots}
                  value={draft.parallel}
                  onCommit={(parallel) => { mark("parallel"); patchDraft({ parallel }); }}
                  invalid={hasError(issues, ["parallel"])}
                  hint={t.slotsHint}
                />
              </div>

              <div className="law-profiles__field">
                <Toggle
                  checked={draft.slotFullContext}
                  onChange={(slotFullContext) => { mark("slotFullContext"); patchDraft({ slotFullContext }); }}
                  label={t.slotFullContext}
                  description={t.slotFullContextHint}
                />
                <FieldMsg issue={issues.slotFullContext} />
              </div>

              {!choosesStore && (
                <div className="law-profiles__field">
                  <Toggle
                    checked={draft.residentExperts}
                    onChange={(residentExperts) => { mark("residentExperts"); patchDraft({ residentExperts }); }}
                    label={t.residentExperts}
                    description={t.residentExpertsHint}
                  />
                  <FieldMsg issue={issues.residentExperts} />
                </div>
              )}

              {options !== null && (
                <>
                  <h3 className="law-tuning__title">{i18n.t.tuning.title}</h3>
                  <TuningFields
                    knobs={options.knobs}
                    tuning={tuning}
                    issues={
                      choosesStore && issues.residentExperts !== undefined
                        ? { "tuning.expertStore": issues.residentExperts, ...issues }
                        : issues
                    }
                    onChange={setTuning}
                  >
                    {{
                      experts: (options.pleIo || draft.pleIo != null) && (
                        <div className="law-profiles__field">
                          <Select
                            label={i18n.t.tuning.knobs.pleIo!.label}
                            options={[
                              { value: "", label: i18n.t.tuning.automatic },
                              { value: "direct", label: i18n.t.tuning.knobs.pleIo!.options!.direct! },
                              { value: "ram", label: i18n.t.tuning.knobs.pleIo!.options!.ram! },
                            ]}
                            value={draft.pleIo ?? ""}
                            onValueChange={(value) =>
                              patchDraft({ pleIo: value === "" ? undefined : (value as PleIoDto) })
                            }
                          />
                          <small className="law-profiles__hint law-profiles__hint--block">
                            {i18n.t.tuning.knobs.pleIo!.hint}
                          </small>
                        </div>
                      ),
                    }}
                  </TuningFields>
                </>
              )}
            </div>
          )}

          {storedList.length === 0 && selectedId === null && (
            <p className="law-profiles__hint">
              <Info size={14} aria-hidden="true" />
              {t.noneSaved}
            </p>
          )}
        </>
      )}
    </Card>
  );
}
