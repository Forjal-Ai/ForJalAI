/**
 * Prueba de velocidad (T7, fase 3): elegir una configuración de llama.cpp,
 * medirla sola o contra otro reparto y ver cómo va. Los resultados, abajo
 * (`SpeedTestResults`). Quien arranca, mide y para el motor es Rust.
 */
import { useCallback, useEffect, useState } from "react";
import { CircleAlert, Square, Timer, TriangleAlert } from "lucide-react";
import { Button, Card, Select, Toggle } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText, messageText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { llamaProfileCheck, type LlamaProfileCheckDto, type LlamaProfileDto } from "../../lib/llamaService";
import { formatElapsed } from "../../lib/performance";
import { usePreferences } from "../../lib/preferences";
import {
  automaticSplit,
  isSpeedTestRun,
  type FinishedTestDto,
  type RunningTestDto,
} from "../../lib/speedTest";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import type { Tuning } from "../../lib/tuning";
import { uiText } from "../../lib/uiText";
import type { PageId } from "../../pages";
import { mapIssues, useDebounced } from "../engine-studio/field-helpers";
import { TuningFields } from "../engine-studio/TuningFields";
import { SpeedTestResults } from "./SpeedTestResults";
import { useSpeedTest } from "./SpeedTestProvider";
import { profileLabel, useLlamaProfiles } from "./useLlamaProfiles";

/** Con qué se compara la configuración. */
type Against = "nothing" | "automatic" | "other";

export function ErrorLine({ text }: { text: string }) {
  return (
    <p className="law-engine__error" role="alert">
      <CircleAlert size={14} aria-hidden="true" />
      {text}
    </p>
  );
}

/** Los ajustes del segundo reparto, con lo que admite ese modelo. */
function OtherTuning({
  profile,
  tuning,
  onChange,
}: {
  profile: LlamaProfileDto;
  tuning: Tuning;
  onChange: (tuning: Tuning) => void;
}) {
  const i18n = useI18n();
  const settled = useDebounced(tuning, 400);
  const { exePath, modelPath } = profile;
  const [check, setCheck] = useState<LlamaProfileCheckDto | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    let current = true;
    llamaProfileCheck(exePath, modelPath, settled)
      .then((result) => {
        if (!current) return;
        setCheck(result);
        setError(null);
      })
      .catch((reason: unknown) => current && setError(reason));
    return () => {
      current = false;
    };
  }, [exePath, modelPath, settled]);
  if (error !== null) return <ErrorLine text={errorText(error, i18n)} />;
  if (check === null) return null;
  const issues = mapIssues({ ok: false, issues: check.issues }, i18n);
  return (
    <div className="law-speed__other">
      {check.model === null ? (
        <ErrorLine text={issues.modelPath?.message ?? i18n.t.performance.test.modelUnreadable} />
      ) : (
        <TuningFields knobs={check.tuning} tuning={tuning} issues={issues} onChange={onChange} />
      )}
      {check.notice !== null && (
        <p className="law-speed__warning">
          <TriangleAlert size={14} aria-hidden="true" />
          {uiText(check.notice, i18n)}
        </p>
      )}
    </div>
  );
}

function StartForm({ profiles }: { profiles: LlamaProfileDto[] }) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const advanced = usePreferences().userMode === "advanced";
  const { start } = useSpeedTest();
  const { status, command } = useSupervisorStatus();
  const [chosen, setChosen] = useState<string | null>(null);
  const [against, setAgainst] = useState<Against>("nothing");
  const [other, setOther] = useState<Tuning>({});
  const [reuse, setReuse] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const profile = profiles.find((item) => item.id === chosen) ?? profiles[0]!;
  const automatic = automaticSplit(profile.tuning ?? {});
  const options: Against[] = [
    "nothing",
    ...(automatic === null ? [] : (["automatic"] as const)),
    ...(advanced ? (["other"] as const) : []),
  ];
  // Lo elegido puede dejar de existir al cambiar de configuración o de modo.
  const picked = options.includes(against) ? against : "nothing";

  const act = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (reason) {
      setError(reason);
    } finally {
      setBusy(false);
    }
  };
  const engineRunning = status !== null && status.active;

  return (
    <div className="law-speed__form">
      <Select
        label={t.profile}
        options={profiles.map((item) => ({ value: item.id, label: profileLabel(item, profiles) }))}
        value={profile.id}
        disabled={busy}
        onValueChange={(id) => {
          setChosen(id);
          setOther(profiles.find((item) => item.id === id)?.tuning ?? {});
        }}
      />
      {options.length > 1 && (
        <Select
          label={t.compare}
          options={options.map((option) => ({ value: option, label: t.against[option] }))}
          value={picked}
          disabled={busy}
          onValueChange={(value) => {
            setAgainst(value as Against);
            // El segundo reparto parte de los ajustes del perfil.
            if (value === "other") setOther(profile.tuning ?? {});
          }}
        />
      )}
      {picked === "other" && <OtherTuning profile={profile} tuning={other} onChange={setOther} />}
      {advanced && <Toggle checked={reuse} onChange={setReuse} label={t.reuse} description={t.reuseHint} disabled={busy} />}
      <p className="law-perf__note">{picked === "nothing" ? t.what : t.whatBoth}</p>
      {engineRunning ? (
        <div className="law-speed__blocked">
          <p>{t.engineRunning}</p>
          <Button
            size="sm"
            disabled={busy || status.state === "stopping"}
            icon={<Square size={14} aria-hidden="true" />}
            onClick={() => void act(() => command("stop", status.profileId ?? ""))}
          >
            {t.stopEngine}
          </Button>
        </div>
      ) : (
        <div className="law-guided__buttons">
          <Button
            variant="primary"
            size="sm"
            disabled={busy}
            icon={<Timer size={14} aria-hidden="true" />}
            onClick={() =>
              void act(() =>
                start({
                  profileId: profile.id,
                  compareWith: picked === "automatic" ? automatic : picked === "other" ? other : null,
                  reuse: advanced && reuse,
                }),
              )
            }
          >
            {t.start}
          </Button>
        </div>
      )}
      {error !== null && <ErrorLine text={errorText(error, i18n)} />}
    </div>
  );
}

function Running({ test }: { test: RunningTestDto }) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const { cancel } = useSpeedTest();
  const [error, setError] = useState<unknown>(null);
  // Arrancar, calentar, cada repetición y parar: un paso cada uno.
  const perSide = test.rounds + 3;
  const done = { starting: 0, warmup: 1, measuring: 1 + test.round, stopping: perSide - 1 }[test.step];
  const step = test.cancelling ? t.cancelling : t.step[test.step](test.round, test.rounds);
  return (
    <div className="law-speed__running">
      <p role="status">
        <strong>{t.running(test.profileName)}</strong>{" "}
        {test.comparing && !test.cancelling && `${t.side[test.side]} `}
        {step}
      </p>
      <progress
        aria-label={t.progress}
        max={perSide * (test.comparing ? 2 : 1)}
        value={done + (test.side === "b" ? perSide : 0)}
      />
      <p className="law-perf__note">
        {t.elapsed(formatElapsed(Math.max(0, Date.now() - test.startedAtMs), i18n))} {t.leave}
      </p>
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

/** Cómo acabó la última. Si salió bien, la cifra está en la lista. */
function Outcome({ last }: { last: FinishedTestDto }) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const reason = last.message === null ? null : messageText(last.message, i18n);
  if (last.outcome === "cancelled") {
    return (
      <p className="law-perf__plain" role="status">
        {t.cancelled}
      </p>
    );
  }
  if (last.outcome === "failed") return <ErrorLine text={t.failed(last.profileName, reason ?? "")} />;
  if (last.saved) {
    return (
      <p className="law-perf__plain" role="status">
        {t.finished(last.profileName)}
      </p>
    );
  }
  return <ErrorLine text={t.notSaved(reason ?? "")} />;
}

export function SpeedTestCard({ navigate }: { navigate: (id: PageId) => void }) {
  return isTauriRuntime() ? <DesktopCard navigate={navigate} /> : <BrowserCard />;
}

function BrowserCard() {
  const t = useI18n().t.performance;
  return (
    <Card title={t.test.title} description={t.test.text}>
      <p className="law-perf__plain">{t.desktopOnly}</p>
    </Card>
  );
}

function DesktopCard({ navigate }: { navigate: (id: PageId) => void }) {
  const i18n = useI18n();
  const t = i18n.t.performance.test;
  const { running, last } = useSpeedTest();
  const { status } = useSupervisorStatus();
  const { profiles, error } = useLlamaProfiles();
  const goToEngines = useCallback(() => navigate("engine-studio"), [navigate]);
  // Entre que la prueba acaba y se vuelve a leer el motor, sigue figurando.
  const finishing = running === null && isSpeedTestRun(status);
  return (
    <Card title={t.title} description={t.text}>
      <div className="law-speed">
        {running !== null && running.tune !== null ? (
          <p className="law-perf__plain">{i18n.t.performance.tune.tuningNow}</p>
        ) : running !== null ? (
          <Running test={running} />
        ) : (
          <>
            {last !== null && !last.tuning && <Outcome last={last} />}
            {error !== null && <ErrorLine text={errorText(error, i18n)} />}
            {profiles !== null && profiles.length > 0 && !finishing && <StartForm profiles={profiles} />}
            {profiles !== null && profiles.length === 0 && (
              <div className="law-speed__blocked">
                <p>{t.noProfiles}</p>
                <Button size="sm" onClick={goToEngines}>
                  {t.goToEngines}
                </Button>
              </div>
            )}
          </>
        )}
        <p className="law-perf__note">{t.onlyLlama}</p>
        <SpeedTestResults profiles={profiles ?? []} last={last} />
      </div>
    </Card>
  );
}
