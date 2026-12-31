/**
 * «Afinar para este equipo» (T12): elegir una configuración de llama.cpp, que ForJalAI pruebe qué
 * ajustes la hacen ir más rápido aquí, y guardarlos si se quiere. Quien prueba, mide y decide es
 * Rust; aquí se pide, se sigue y se cuenta. Nunca empieza solo.
 */
import { useCallback, useEffect, useState } from "react";
import { Gauge, Save, Square, TriangleAlert, Undo2 } from "lucide-react";
import { Button, Card, Select, Table, type TableColumn } from "../../components";
import type { I18n } from "../../i18n";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { errorText, messageText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { useKeptState } from "../../lib/keptState";
import type { LlamaProfileDto } from "../../lib/llamaService";
import { formatDay, formatElapsed, speedFigure } from "../../lib/performance";
import { usePreferences } from "../../lib/preferences";
import { notifyProfilesChanged } from "../../lib/profiles";
import { isSpeedTestRun, type FiguresDto, type FinishedTestDto, type RunningTestDto } from "../../lib/speedTest";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { sameTuning, type Tuning } from "../../lib/tuning";
import { tuneUpKeep, tuneUps, tuneUpUndo, type AttemptDto, type RunningTuneDto, type TuneUpDto } from "../../lib/tuneUp";
import { ErrorLine } from "./SpeedTestCard";
import { useSpeedTest } from "./SpeedTestProvider";
import { settingText } from "./SpeedTestResults";
import { profileLabel, useLlamaProfiles } from "./useLlamaProfiles";

/** Con esto se pide ver una configuración desde otra página. */
export const TUNE_PROFILE_KEY = "tune:profile";
/** A partir de aquí se dice «tres veces más», y no un tanto por ciento. */
const TIMES_FROM = 1.5;

/** «cambiado esto» en minúscula, para ir en medio de una frase. */
const inSentence = (text: string) => text.charAt(0).toLowerCase() + text.slice(1);
const knobName = (id: string, i18n: I18n) => inSentence(i18n.t.tuning.knobs[id]?.label ?? id);

/** Qué ha cambiado de unos ajustes a otros, con sus nombres. */
function changedSettings(before: Tuning, after: Tuning, i18n: I18n): string {
  return Object.entries(after)
    .filter(([id, value]) => JSON.stringify(before[id]) !== JSON.stringify(value))
    .map(([id, value]) => inSentence(settingText(id, value, i18n)))
    .join(" · ");
}

/** Lo afinado, al día. `null` = aún sin leer. */
function useTuneUps(finishedAt: number | null) {
  const [list, setList] = useState<TuneUpDto[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const load = useCallback(async () => {
    try {
      setList(await tuneUps());
      setError(null);
    } catch (reason) {
      setError(reason);
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load, finishedAt]);
  return { list, error, load };
}

/** Lo que hay que saber de un vistazo: antes, ahora y al reescribir. */
function Sentence({ done }: { done: TuneUpDto }) {
  const i18n = useI18n();
  const t = i18n.t.performance.tune;
  const figure = (value: number) => speedFigure(value, value >= 10, i18n.language);
  const { figuresBefore: before, figuresAfter: after } = done;
  if (after === null) {
    const read = before.read === null ? "–" : figure(before.read.median);
    return <p className="law-tune__result">{t.nothing(done.profile.name, read, figure(before.write.median))}</p>;
  }
  const rewrite = done.gains.find(({ measure }) => measure === "rewrite");
  const times = rewrite === undefined ? 1 : 1 + rewrite.gainPercent / 100;
  const number = (value: number, digits: number) =>
    numberFormat(i18n.language, { maximumFractionDigits: digits }).format(value);
  const speeds = ({ read, write }: FiguresDto) => [read === null ? null : figure(read.median), figure(write.median)] as const;
  const [wasRead, wasWrite] = speeds(before);
  const [reads, writes] = speeds(after);
  const usual = () => {
    // Solo mejora al reescribir: repetir dos veces las mismas cifras no dice nada.
    if (wasWrite === writes && wasRead === reads) return reads === null ? t.sameWrite(writes) : t.same(reads, writes);
    return wasRead !== null && reads !== null
      ? `${t.then(wasRead, wasWrite)} ${t.now(reads, writes)}`
      : `${t.thenWrite(wasWrite)} ${t.nowWrite(writes)}`;
  };
  return (
    <p className="law-tune__result">
      {usual()}
      {rewrite !== undefined &&
        ` ${times >= TIMES_FROM ? t.rewriteTimes(number(times, 1)) : t.rewriteMore(`${number(rewrite.gainPercent, 0)} %`)}`}
    </p>
  );
}

type Speeds = Record<keyof FiguresDto, string>;

interface Row extends Speeds {
  name: string;
  result: string;
}

const NO_SPEEDS: Speeds = { read: "–", write: "–", rewrite: "–" };

/** Los intentos, uno por fila (Avanzado). */
function Attempts({ done }: { done: TuneUpDto }) {
  const i18n = useI18n();
  const t = i18n.t.performance.tune;
  const percent = numberFormat(i18n.language, { maximumFractionDigits: 0, signDisplay: "exceptZero" });
  const speeds = (figures: FiguresDto): Speeds => {
    const one = (figure: FiguresDto["read"]) =>
      figure === null ? "–" : speedFigure(figure.median, false, i18n.language);
    return { read: one(figures.read), write: one(figures.write), rewrite: one(figures.rewrite) };
  };
  // Un intento se mide con menos vueltas: vale lo que cambia, no su cifra.
  const changed = (changes: AttemptDto["changes"]): Speeds => {
    if (changes === null) return NO_SPEEDS;
    const one = (change: number | null) => (change === null ? "–" : `${percent.format(change)} %`);
    return { read: one(changes.read), write: one(changes.write), rewrite: one(changes.rewrite) };
  };
  const rows: Row[] = [
    { name: t.asItWas, ...speeds(done.figuresBefore), result: "" },
    ...done.attempts.map(({ knob, value, changes, outcome }: AttemptDto) => ({
      name: settingText(knob, value, i18n),
      ...changed(changes),
      result: t.outcome[outcome],
    })),
    ...(done.figuresAfter === null ? [] : [{ name: t.chosen, ...speeds(done.figuresAfter), result: "" }]),
  ];
  const speed = (of: keyof Speeds): TableColumn<Row>["render"] =>
    function Speed(row) {
      return row[of];
    };
  return (
    <details className="law-speed__details">
      <summary>{t.tableTitle}</summary>
      <Table
        columns={[
          { key: "name", header: t.setting, render: ({ name }) => name },
          { key: "read", header: t.reads, align: "right", render: speed("read") },
          { key: "write", header: t.writes, align: "right", render: speed("write") },
          { key: "rewrite", header: t.rewrites, align: "right", render: speed("rewrite") },
          { key: "result", header: t.result, render: ({ result }) => result },
        ]}
        rows={rows}
      />
      <p className="law-perf__note">{t.tableNote}</p>
    </details>
  );
}

function Result({
  done,
  profile,
  onChanged,
}: {
  done: TuneUpDto;
  profile: LlamaProfileDto;
  onChanged: () => Promise<void>;
}) {
  const i18n = useI18n();
  const t = i18n.t.performance.tune;
  const simple = usePreferences().userMode === "simple";
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const act = async (action: (id: string) => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action(done.id);
      notifyProfilesChanged();
      await onChanged();
    } catch (reason) {
      setError(reason);
    } finally {
      setBusy(false);
    }
  };
  const now = profile.tuning ?? {};
  const has = (tuning: Tuning | null) => tuning !== null && sameTuning(now, tuning);
  // Editada desde entonces, ya no es la que se midió: no se ofrece ni guardar ni deshacer.
  const canKeep = done.after !== null && done.decision !== "kept" && has(done.before);
  const canUndo = done.decision === "kept" && has(done.after);
  /** Lo siguiente empieza desde lo guardado: sin nada que guardar, volvería a probar lo mismo. */
  const goOn = done.after === null ? null : done.decision === "kept" ? t.goOnKept : t.goOn;
  const lessPrecise = done.after !== null && done.after.kv !== undefined && done.before.kv === undefined;
  return (
    <div className="law-tune__done">
      <Sentence done={done} />
      {lessPrecise && (
        <p className="law-speed__warning">
          <TriangleAlert size={14} aria-hidden="true" />
          {t.answers}
        </p>
      )}
      {canKeep && (
        <div className="law-guided__buttons">
          <Button
            variant="primary"
            size="sm"
            disabled={busy}
            icon={<Save size={14} aria-hidden="true" />}
            onClick={() => void act(tuneUpKeep)}
          >
            {t.keep(profile.name)}
          </Button>
        </div>
      )}
      {done.decision === "undone" && canKeep && <p className="law-perf__note">{t.undone(profile.name)}</p>}
      {canUndo && (
        <div className="law-guided__buttons">
          <span className="law-perf__plain">{t.kept(profile.name)}</span>
          <Button
            size="sm"
            disabled={busy}
            icon={<Undo2 size={14} aria-hidden="true" />}
            onClick={() => void act(tuneUpUndo)}
          >
            {t.undo}
          </Button>
        </div>
      )}
      {error !== null && <ErrorLine text={errorText(error, i18n)} />}
      <p className="law-perf__note">
        {t.day(formatDay(done.finishedAtMs, i18n.language))} {t.unit}
      </p>
      {simple && done.skipped.length > 0 && goOn !== null && (
        <p className="law-perf__note">
          {t.skippedSome} {goOn}
        </p>
      )}
      {!simple && (
        <>
          {done.after !== null && <p className="law-perf__note">{t.changes(changedSettings(done.before, done.after, i18n))}</p>}
          {done.skipped.length > 0 && (
            <p className="law-perf__note">
              {t.skipped(done.skipped.map((id) => knobName(id, i18n)).join(", "))}
              {goOn !== null && ` ${goOn}`}
            </p>
          )}
          <Attempts done={done} />
        </>
      )}
    </div>
  );
}

function Running({ test, tune }: { test: RunningTestDto; tune: RunningTuneDto }) {
  const i18n = useI18n();
  const t = i18n.t.performance.tune;
  const simple = usePreferences().userMode === "simple";
  const { cancel } = useSpeedTest();
  const [error, setError] = useState<unknown>(null);
  const elapsed = Math.max(0, Date.now() - test.startedAtMs);
  const stage =
    tune.stage === "trying" && !simple && tune.knob !== null && tune.value !== null
      ? t.stage.tryingThis(inSentence(settingText(tune.knob, tune.value, i18n)))
      : t.stage[tune.stage];
  return (
    <div className="law-speed__running">
      <p role="status">
        <strong>{t.running(test.profileName)}</strong> {test.cancelling ? t.cancelling : stage}
        {!test.cancelling && tune.stage === "trying" && ` ${t.attempt(tune.attempt, tune.attempts)}`}
      </p>
      <progress aria-label={t.progress} max={tune.limitMs} value={Math.min(elapsed, tune.limitMs)} />
      <p className="law-perf__note">{t.elapsed(formatElapsed(elapsed, i18n), formatElapsed(tune.limitMs, i18n))}</p>
      <div className="law-guided__buttons">
        <Button
          size="sm"
          disabled={test.cancelling}
          icon={<Square size={14} aria-hidden="true" />}
          onClick={() => {
            setError(null);
            cancel().catch(setError);
          }}
        >
          {t.cancel}
        </Button>
      </div>
      {error !== null && <ErrorLine text={errorText(error, i18n)} />}
    </div>
  );
}

/** Cómo acabó la última. Si salió bien, lo dice su resultado. */
function Outcome({ last }: { last: FinishedTestDto }) {
  const i18n = useI18n();
  const t = i18n.t.performance.tune;
  const reason = last.message === null ? "" : messageText(last.message, i18n);
  if (last.outcome === "cancelled") {
    return (
      <p className="law-perf__plain" role="status">
        {t.cancelled}
      </p>
    );
  }
  if (last.outcome === "failed") return <ErrorLine text={t.failed(last.profileName, reason)} />;
  return last.saved ? null : <ErrorLine text={t.notSaved(reason)} />;
}

function Form({ profiles, list, load }: { profiles: LlamaProfileDto[]; list: TuneUpDto[]; load: () => Promise<void> }) {
  const i18n = useI18n();
  const t = i18n.t.performance.tune;
  const { last, tune } = useSpeedTest();
  const { status, command } = useSupervisorStatus();
  const [chosen, setChosen] = useKeptState<string | null>(TUNE_PROFILE_KEY, null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const profile = profiles.find(({ id }) => id === chosen) ?? profiles[0]!;
  const file = (path: string) => path.split(/[\\/]/).pop();
  // Con otro modelo, lo medido no vale para lo que hay ahora.
  const fits = (done: TuneUpDto, one: LlamaProfileDto) =>
    done.profile.id === one.id && done.model.file === file(one.modelPath);
  const mine = list.filter((done) => fits(done, profile));
  // Lo último que se probó; o lo que está guardado, si después no salió nada mejor.
  const kept = mine.find((done) => done.decision === "kept" && sameTuning(profile.tuning ?? {}, done.after ?? {}));
  const shown = mine[0]?.after === null && kept !== undefined ? [mine[0], kept] : mine.slice(0, 1);
  const moved = profiles.flatMap((one) =>
    list
      .filter((done) => fits(done, one) && done.decision === "kept" && done.here === false)
      .filter((done) => sameTuning(one.tuning ?? {}, done.after ?? {}))
      .slice(0, 1),
  );
  const engineRunning = status !== null && status.active;
  const go = async (id: string) => {
    setChosen(id);
    setBusy(true);
    setError(null);
    try {
      if (engineRunning) await command("stop", status.profileId ?? "");
      await tune(id);
    } catch (reason) {
      setError(reason);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="law-speed__form">
      {last !== null && last.tuning && <Outcome last={last} />}
      {moved.map((done) => (
        <p key={done.id} className="law-speed__warning">
          <TriangleAlert size={14} aria-hidden="true" />
          {t.moved(done.profile.name, done.machine === null ? "" : [done.machine.cpu, ...done.machine.cards].join(", "))}
        </p>
      ))}
      <Select
        label={t.profile}
        options={profiles.map((one) => ({ value: one.id, label: profileLabel(one, profiles) }))}
        value={profile.id}
        disabled={busy}
        onValueChange={setChosen}
      />
      {shown.map((done) => (
        <Result key={done.id} done={done} profile={profile} onChanged={load} />
      ))}
      <p className="law-perf__note">{t.what}</p>
      {engineRunning && <p className="law-perf__plain">{t.engineRunning}</p>}
      <div className="law-guided__buttons">
        <Button
          variant={shown.length === 0 ? "primary" : "secondary"}
          size="sm"
          disabled={busy || status?.state === "stopping"}
          icon={<Gauge size={14} aria-hidden="true" />}
          onClick={() => void go(profile.id)}
        >
          {engineRunning ? t.stopAndStart : shown.length === 0 ? t.start : t.again}
        </Button>
      </div>
      {error !== null && <ErrorLine text={errorText(error, i18n)} />}
    </div>
  );
}

export function TuneUpCard() {
  const t = useI18n().t.performance;
  return (
    <Card title={t.tune.title} description={t.tune.text}>
      {isTauriRuntime() ? <Desktop /> : <p className="law-perf__plain">{t.desktopOnly}</p>}
    </Card>
  );
}

function Desktop() {
  const i18n = useI18n();
  const t = i18n.t.performance;
  const { running, last } = useSpeedTest();
  const { status } = useSupervisorStatus();
  const { profiles, error: profilesError } = useLlamaProfiles();
  const { list, error, load } = useTuneUps(last?.finishedAtMs ?? null);
  // Entre que acaba y se vuelve a leer el motor, sigue figurando.
  const finishing = running === null && isSpeedTestRun(status);
  const unsaved = last !== null && last.tuning && !last.saved && last.tuneUp !== null ? [last.tuneUp] : [];
  if (running !== null) {
    return running.tune === null ? (
      <p className="law-perf__plain">{t.tune.testRunning}</p>
    ) : (
      <Running test={running} tune={running.tune} />
    );
  }
  return (
    <div className="law-speed">
      {profilesError !== null && <ErrorLine text={errorText(profilesError, i18n)} />}
      {error !== null && <ErrorLine text={errorText(error, i18n)} />}
      {profiles !== null && profiles.length > 0 && !finishing && (
        <Form profiles={profiles} list={[...unsaved, ...(list ?? [])]} load={load} />
      )}
      {profiles !== null && profiles.length === 0 && <p className="law-perf__plain">{t.test.noProfiles}</p>}
    </div>
  );
}
