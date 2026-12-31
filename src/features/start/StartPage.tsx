/**
 * «Empezar» (T2): bienvenida con el resumen del equipo → cuestionario →
 * recomendación de UN motor + UN modelo → «Instalar y empezar» con
 * progreso → «Abrir chat». Cada paso vuelve al anterior («Atrás» o «Cambiar»).
 * Sencillo sin jerga; Avanzado añade el detalle técnico. La lista completa con
 * criterios y fuentes está en Modelos › Catálogo (T6).
 *
 * Las últimas respuestas se recuerdan (`law.start.answers.v1`) y vienen
 * marcadas al volver.
 */

import { useCallback, useEffect, useState } from "react";
import {
  CircleAlert,
  Cpu,
  Gpu,
  HardDrive,
  Heart,
  MemoryStick,
  Monitor,
  type LucideIcon,
} from "lucide-react";
import { ForjalLogo } from "../../brand/ForjalLogo";
import { Button, Card, PageHeader } from "../../components";
import type { PageId } from "../../pages";
import { isTauriRuntime } from "../../lib/engine";
import { usePreferences } from "../../lib/preferences";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import {
  simpleMachineFacts,
  simpleMachineSentence,
  systemFactsGet,
  type MachineFact,
  type SystemFactsDto,
} from "../../lib/systemFacts";
import {
  currentAnswers,
  modelRecommend,
  normalizeAnswers,
  writeStoredAnswers,
  type AnswersDto,
  type CandidateDto,
  type RecommendationDto,
} from "../../lib/recommender";
import { useMounted } from "../engine-studio/guided/useMounted";
import { useI18n } from "../../i18n/I18nProvider";
import { InstallProgress } from "./InstallProgress";
import { Questionnaire } from "./Questionnaire";
import { RecommendationView, candidateTitle } from "./RecommendationView";
import { useDownloads } from "../downloads/DownloadsProvider";
import { OpenPageButton } from "../settings/OpenPageButton";
import { PROJECT_LINKS, type ProjectLinks } from "../settings/projectLinks";
import { useTuneOffer } from "../performance/useTuneOffer";
import { DownloadNotice } from "../downloads/DownloadNotice";
import "../engine-studio/engine-studio.css";
import "./start.css";
import { errorText } from "../../lib/contractError";

type Screen = "welcome" | "questions" | "recommendation";

const FACT_ICON: Record<MachineFact["kind"], LucideIcon> = {
  os: Monitor,
  cpu: Cpu,
  memory: MemoryStick,
  gpu: Gpu,
  disk: HardDrive,
};

export function StartPage({
  navigate,
  links = PROJECT_LINKS,
}: {
  navigate: (id: PageId) => void;
  links?: ProjectLinks;
}) {
  const { userMode } = usePreferences();
  const simple = userMode !== "advanced";
  const desktop = isTauriRuntime();
  const mounted = useMounted();
  const { status } = useSupervisorStatus();
  const i18n = useI18n();
  const t = i18n.t.start;

  // Se guardan los hechos (no la frase) para que la frase siga el idioma.
  const [facts, setFacts] = useState<SystemFactsDto | null>(null);
  const [machineError, setMachineError] = useState(false);
  const machine = facts === null ? null : simpleMachineSentence(facts, i18n);
  const [answers, setAnswers] = useState<AnswersDto>(currentAnswers);
  const [screen, setScreen] = useState<Screen>("welcome");
  const [busy, setBusy] = useState(false);
  const [recommendation, setRecommendation] = useState<RecommendationDto | null>(null);
  const [recommendError, setRecommendError] = useState<string | null>(null);
  // El recorrido es global (T5, fase 4): si hay uno abierto, aunque se
  // empezara en otra página, «Empezar» lo enseña.
  const downloads = useDownloads();
  const { candidate: chosen, flow } = downloads;
  const tune = useTuneOffer(chosen?.engineId, navigate, downloads.close);

  useEffect(() => {
    if (!desktop) return;
    void (async () => {
      try {
        const cached = await systemFactsGet(false);
        if (mounted.current) setFacts(cached.facts);
      } catch {
        if (mounted.current) setMachineError(true);
      }
    })();
  }, [desktop, mounted]);

  const submit = useCallback(
    async (submitted: AnswersDto) => {
      const normalized = normalizeAnswers(submitted);
      setAnswers(normalized);
      writeStoredAnswers(normalized);
      setBusy(true);
      setRecommendError(null);
      try {
        const result = await modelRecommend(normalized);
        if (!mounted.current) return;
        setRecommendation(result);
        setScreen("recommendation");
      } catch (rejection) {
        if (!mounted.current) return;
        setRecommendError(
          errorText(rejection, i18n),
        );
      } finally {
        if (mounted.current) setBusy(false);
      }
    },
    [mounted],
  );

  // Con otro motor ya en marcha no se arranca un segundo (el supervisor
  // admite una sola ejecución): se dice antes de pulsar.
  const blockedReason = status?.active === true ? t.engineRunning : null;

  const install = (candidate: CandidateDto) => {
    downloads.start(candidate);
  };

  return (
    <div className="law-engine law-start">
      <PageHeader
        description={simple ? t.descriptionSimple : t.descriptionAdvanced}
      />

      {!desktop && (
        <p className="law-engine__hint">
          <CircleAlert size={14} aria-hidden="true" /> {t.desktopOnly}
        </p>
      )}

      {chosen === null && <DownloadNotice />}

      {chosen === null && screen === "welcome" && (
        <>
          <Card className="law-start__welcome">
            <ForjalLogo size={88} />
            <h2 className="law-spark-line">{i18n.t.settings.tagline}</h2>
            <p>{t.intro}</p>
            <Button variant="primary" disabled={!desktop} onClick={() => setScreen("questions")}>
              {t.begin}
            </Button>
          </Card>
          <Card title={t.yourMachine}>
            {facts === null ? (
              <p className="law-start__machine">
                {machineError ? t.machineError : desktop ? t.readingMachine : "—"}
              </p>
            ) : (
              <ul className="law-start__facts">
                {simpleMachineFacts(facts, i18n).map(({ kind, text }) => {
                  const Icon = FACT_ICON[kind];
                  return (
                    <li key={kind}>
                      <Icon size={18} aria-hidden="true" />
                      <span className="law-start__fact">{text}</span>
                    </li>
                  );
                })}
              </ul>
            )}
          </Card>
          {links.donations !== null && (
            <div className="law-start__support">
              <p>{i18n.t.settings.donateHint}</p>
              <OpenPageButton page="donations" icon={<Heart size={14} aria-hidden="true" />}>
                {i18n.t.settings.donateAction}
              </OpenPageButton>
            </div>
          )}
        </>
      )}

      {chosen === null && screen === "questions" && (
        <>
          <Questionnaire
            answers={answers}
            onChange={setAnswers}
            onSubmit={(submitted) => void submit(submitted)}
            onBack={() => setScreen("welcome")}
            busy={busy || !desktop}
          />
          {recommendError !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" /> {t.recommendFailed(recommendError)}
            </p>
          )}
        </>
      )}

      {chosen === null && screen === "recommendation" && recommendation !== null && (
        <RecommendationView
          recommendation={recommendation}
          answers={recommendation.answers}
          machine={machine}
          simple={simple}
          blockedReason={blockedReason}
          onInstall={install}
          onChangeAnswers={() => setScreen("questions")}
          onOpenEngineStudio={() => navigate("engine-studio")}
          onOpenCatalog={() => {
            downloads.requestTab("catalog");
            navigate("model-studio");
          }}
        />
      )}

      {chosen !== null && (
        <InstallProgress
          flow={flow}
          simple={simple}
          title={t.installTitle(candidateTitle(chosen, simple, i18n))}
          onOpenChat={() => {
            downloads.close();
            navigate("playground");
          }}
          onBack={downloads.close}
          onTune={tune}
        />
      )}
    </div>
  );
}
