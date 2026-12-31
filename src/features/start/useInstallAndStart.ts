/**
 * «Instalar y empezar» (T2, fase 4): secuenciador de UN botón. Reutiliza los
 * comandos existentes, sin lógica nueva de negocio:
 *
 * 1. Motor: instalación de la app (T1.5A, que ya incluye su preparación) o
 *    «Preparar» (T1.5B) si le faltan componentes; si está lista, se salta.
 * 2. Modelo: descarga de Basalt (T2 fase 2), de un GGUF para llama.cpp (T7,
 *    mismo comando) o de Strata (T1.7B); si ya está descargado, se salta. Si se le
 *    van a enseñar imágenes, también lo que necesita para verlas (T16).
 * 3. Configuración: Basalt, propuesta guiada (T1.6/T1.6B) —si dice que NO
 *    cabe, se para y se explica—; Strata — propuesta documentada (decisión
 *    73) con su plan de tarjetas—; llama.cpp, el contexto con el que el
 *    recomendador calculó que cabe. Un perfil equivalente se reutiliza.
 * 4. Arranque por el supervisor existente y espera a «listo».
 *
 * Cada paso comprueba antes de actuar: «Reintentar»/«Continuar» empieza en
 * el paso fallido sin repetir lo hecho. Detener conserva lo descargado.
 *
 * T5 (fase 4): el recorrido vive en `DownloadsProvider` (por encima de las
 * páginas), así que cambiar de página no lo toca. Si la interfaz se recarga,
 * `run({ reattach: true })` se engancha a lo que el backend ya esté haciendo
 * (instalación, descarga o arranque) en vez de empezarlo otra vez.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { useI18n } from "../../i18n/I18nProvider";
import type { CandidateDto } from "../../lib/recommender";
import {
  basaltModelDownload,
  basaltModelDownloadCancel,
  asBasaltDownloadError,
} from "../../lib/basaltModels";
import {
  engineInstall,
  engineInstallCancel,
  engineInstallStatus,
  enginePrepare,
  enginePrepareCancel,
  enginePrepareStatus,
  asInstallCommandError,
  simpleInstallFailureSentence,
  simplePrepareFailurePhrase,
} from "../../lib/engineInstaller";
import {
  engineInstallationsScan,
  type EngineInstallationDto,
} from "../../lib/engineInstallations";
import {
  engineCompatibility,
  engineInstallationDependencies,
  newestRecommendedRelease,
} from "../../lib/engineCompatibility";
import { engineCatalogGet, engineCatalogRefresh } from "../../lib/engineCatalog";
import { guidedSetupConfirm, guidedSetupSuggest } from "../../lib/guidedSetup";
import {
  describeRejection,
  notifyProfilesChanged,
  profilesList,
} from "../../lib/profiles";
import { findEquivalentBasalt, findEquivalentLlama, findEquivalentStrata } from "../../lib/profileEquivalence";
import {
  asStrataCommandError,
  strataModelCards,
  strataModelCatalog,
  strataModelDownload,
  strataModelDownloadCancel,
  strataModelsScan,
  type StrataCatalogRowDto,
} from "../../lib/strataModels";
import {
  STRATA_DEFAULT_CONTEXT_TOKENS,
  STRATA_DEFAULT_PORT,
  resolveStrataRunConfigRow,
  strataCardsMismatch,
  strataDownloadErrorSimpleMessage,
  strataEffectiveGpuIndex,
  strataInstallRootFromExe,
} from "../../lib/strataGuided";
import {
  strataProfilesCreate,
  strataProfilesList,
  strataServiceStart,
} from "../../lib/strataService";
import {
  LLAMA_DEFAULT_PORT,
  llamaProfilesCreate,
  llamaProfilesList,
  llamaServiceStart,
} from "../../lib/llamaService";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import {
  activeDownloadLine,
  activeDownloadStage,
  modelDownloadsStatus,
} from "../../lib/modelDownloads";
import {
  STEP_ORDER,
  appInstallationOf,
  basaltProgressLine,
  decideEngine,
  initialSteps,
  stepTitle,
  installProgressLine,
  prepareProgressLine,
  resumeIndex,
  strataProgressLine,
  strataStage,
  type StepId,
  type StepView,
} from "../../lib/installAndStart";
import { engineIncompatibility, missingComponentGuidance } from "../../lib/engineOverview";
import { shortageOf } from "../../lib/room";
import { slowStartOf, type SlowStart } from "../../lib/slowStart";
import { uiText, type UiTextDto } from "../../lib/uiText";
import { observeRunFailure } from "../engine-studio/guided/useGuidedLaunch";
import { useMounted } from "../engine-studio/guided/useMounted";
import { localizeAppMessage } from "../../lib/contractError";
import { errorText } from "../../lib/contractError";

/** Fallo de un paso: frase llana + detalle técnico (Avanzado). */
export interface StepFailure {
  step: StepId;
  message: string;
  detail: string | null;
  /** ¿Se detuvo a petición del usuario? (no es un error). */
  stopped: boolean;
  /** Memoria que faltaba, en bytes; `null` = falló por otra cosa (T12). */
  shortage: number | null;
  /** No es un fallo: va a ir muy despacio y falta decir que sí (decisión 199). */
  slow: SlowStart | null;
}

/** Fallo ya compuesto (se lanza dentro de un paso). */
class StepError extends Error {
  constructor(
    message: string,
    readonly detail: string | null,
    readonly stopped = false,
  ) {
    super(message);
  }
}

/** Lo que cada paso deja para los siguientes. */
interface Context {
  installation: EngineInstallationDto | null;
  /** Basalt y llama.cpp: ruta del modelo. */
  modelPath: string | null;
  /** Strata: fila del catálogo y run config. */
  strataRow: StrataCatalogRowDto | null;
  runConfigPath: string | null;
  runConfigGpu: number[] | null;
  profileId: string | null;
}

/** Siempre uno nuevo: los pasos lo van rellenando, y lo de un modelo no puede
 *  llegar al recorrido del siguiente. */
const emptyContext = (): Context => ({
  installation: null,
  modelPath: null,
  strataRow: null,
  runConfigPath: null,
  runConfigGpu: null,
  profileId: null,
});

/** Cadencia con la que se sigue una tarea del backend ya empezada. */
const ATTACH_POLL_MS = 1_000;

export type InstallAndStartPhase = "idle" | "running" | "failed" | "ready";

export function useInstallAndStart(candidate: CandidateDto | null) {
  const mounted = useMounted();
  const { status, command, publish, refresh } = useSupervisorStatus();
  const [steps, setSteps] = useState<StepView[]>([]);
  const [phase, setPhase] = useState<InstallAndStartPhase>("idle");
  const [failure, setFailure] = useState<StepFailure | null>(null);
  /** Paso con una tarea larga que se puede detener. */
  const [stoppable, setStoppable] = useState<StepId | null>(null);
  const context = useRef<Context>(emptyContext());
  const running = useRef(false);
  /** ¿Esta pasada se reengancha tras recargar la interfaz? */
  const reattaching = useRef(false);
  /** El usuario pulsó «Detener» mientras se seguía una tarea ya empezada. */
  const stopRequested = useRef(false);
  /** Nuestro perfil ya se vio en marcha en esta pasada. */
  const startSeen = useRef(false);
  /** Paso «en curso» a la vista. El instalador de Strata también prepara la
   *  configuración: ese tramo se ve en SU paso, no en el de la descarga. */
  const shownStep = useRef<StepId>("engine");
  // Idioma: en un ref, para que cambiarlo a mitad no reinicie el recorrido.
  // Los textos de cada fase se escriben con el idioma del momento.
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;

  // Un candidato nuevo empieza de cero.
  useEffect(() => {
    context.current = emptyContext();
    setSteps(candidate === null ? [] : initialSteps(candidate, i18nRef.current));
    setPhase("idle");
    setFailure(null);
  }, [candidate]);

  // Cambio de idioma: los títulos de los pasos lo siguen (sin reiniciar).
  useEffect(() => {
    if (candidate === null) return;
    setSteps((current) =>
      current.map((step) => ({ ...step, title: stepTitle(step.id, candidate, i18n) })),
    );
  }, [i18n, candidate]);

  const update = useCallback(
    (id: StepId, patch: Partial<Pick<StepView, "status" | "detail">>) => {
      if (!mounted.current) return;
      setSteps((current) =>
        current.map((step) => (step.id === id ? { ...step, ...patch } : step)),
      );
    },
    [mounted],
  );

  /** Coloca el progreso de la descarga en el paso que de verdad está en curso. */
  const showModelProgress = useCallback(
    (configuring: boolean, line: string) => {
      shownStep.current = configuring ? "configure" : "model";
      if (configuring) {
        update("model", { status: "done", detail: i18nRef.current.t.start.downloaded });
        update("configure", { status: "running", detail: line });
      } else {
        update("model", { status: "running", detail: line });
        update("configure", { status: "pending", detail: null });
      }
    },
    [update],
  );

  /** Sigue una tarea que el backend YA está haciendo, sin empezar otra:
   *  `observe` da su frase de progreso o `null` si no hay (o ya acabó).
   *  Devuelve si había algo que seguir. Una consulta fallida no cuenta como
   *  tarea: el paso normal decide (y el backend rechaza una segunda).
   *  `show` = dónde se pinta la frase (por defecto, en el propio paso). */
  const attach = useCallback(
    async (
      step: StepId,
      observe: () => Promise<string | null>,
      show: (line: string) => void = (line) => update(step, { detail: line }),
    ): Promise<boolean> => {
      let attached = false;
      try {
        for (;;) {
          const line = await observe().catch(() => null);
          if (!mounted.current) throw new StepError("", null);
          if (line === null) return attached;
          if (!attached) stopRequested.current = false;
          attached = true;
          setStoppable(step);
          show(line);
          await new Promise((resolve) => setTimeout(resolve, ATTACH_POLL_MS));
        }
      } finally {
        if (attached && mounted.current) setStoppable(null);
      }
    },
    [mounted, update],
  );

  /* ── Paso 1: motor ─────────────────────────────────────────────────── */
  const runEngine = useCallback(
    async (target: CandidateDto): Promise<"done" | "skipped"> => {
      const tr = i18nRef.current;
      const t = tr.t.start;
      let attached = await attach("engine", async () => {
        const now = await engineInstallStatus();
        return now.inProgress && now.engineId === target.engineId
          ? installProgressLine(now.progress, i18nRef.current)
          : null;
      });
      const scan = await engineInstallationsScan([]);
      let installation = appInstallationOf(scan.installations, target.engineId);
      const installed = installation;
      if (installed !== null) {
        const prepared = await attach("engine", async () => {
          const now = await enginePrepareStatus();
          return now.inProgress && now.installationId === installed.id
            ? prepareProgressLine(now.progress, i18nRef.current)
            : null;
        });
        attached = attached || prepared;
      }
      let dependenciesReady: boolean | null = null;
      /** Qué debe instalar el usuario, si es eso lo que falta. */
      let guidance: UiTextDto | null = null;
      if (installation !== null) {
        try {
          const check = await engineInstallationDependencies([installation.exePath]);
          dependenciesReady = check.reports[0]?.ready ?? null;
          guidance = missingComponentGuidance(check.reports[0]?.checks ?? []);
        } catch {
          dependenciesReady = null;
        }
      }
      let recommendedVersion: string | null = null;
      /** Por qué no se sabe qué versiones hay. */
      let unknown: UiTextDto | null = null;
      if (installation === null) {
        try {
          let report = await engineCatalogGet(target.engineId);
          if (report.outdated) report = await engineCatalogRefresh(target.engineId);
          if (report.fetchedAtMs === null) {
            unknown = report.error?.message ?? null;
          } else {
            const overview = await engineCompatibility(target.engineId);
            recommendedVersion = newestRecommendedRelease(overview.releases)?.version ?? null;
            if (recommendedVersion === null && engineIncompatibility(overview) === null) {
              guidance = missingComponentGuidance(overview.dependencies);
            }
          }
        } catch {
          recommendedVersion = null;
        }
      }
      // llama.cpp no se prepara: lo que le falte lo pone el usuario.
      const nothingToPrepare = target.engineId === "llama-cpp" && dependenciesReady === false;
      if (guidance !== null && (nothingToPrepare || (installation === null && recommendedVersion === null))) {
        throw new StepError(uiText(guidance, tr), null);
      }
      const decision = decideEngine(
        {
          engineName: target.engineName,
          installation,
          dependenciesReady: nothingToPrepare ? null : dependenciesReady,
          recommendedVersion,
        },
        tr,
      );
      // Lo que se estaba siguiendo acabó sin dejar el motor listo: se dice, no
      // se vuelve a instalar sin preguntar.
      if (attached && decision.kind !== "use") {
        throw new StepError(
          stopRequested.current ? t.stoppedRetry : t.engineUnfinished(target.engineName),
          null,
          stopRequested.current,
        );
      }
      switch (decision.kind) {
        case "blocked":
          throw new StepError(
            unknown === null ? decision.reason : t.blockedBecause(target.engineName, uiText(unknown, tr)),
            null,
          );
        case "use":
          context.current.installation = decision.installation;
          update("engine", { detail: t.engineReadyInstalled(target.engineName) });
          return "skipped";
        case "prepare": {
          setStoppable("engine");
          update("engine", { detail: prepareProgressLine(null, tr) });
          try {
            const report = await enginePrepare(decision.installation.id, (progress) =>
              update("engine", { detail: prepareProgressLine(progress, i18nRef.current) }),
            );
            if (!report.ready) {
              throw new StepError(
                t.missingComponents(target.engineName),
                report.dependencies.notes.map((note) => uiText(note, i18nRef.current)).join(" "),
              );
            }
          } catch (rejection) {
            if (rejection instanceof StepError) throw rejection;
            const error = asInstallCommandError(rejection);
            throw new StepError(
              error.code === "cancelled"
                ? t.stoppedKept
                : t.prepareFailed(target.engineName, simplePrepareFailurePhrase(error.code, tr)),
              errorText(error, tr),
              error.code === "cancelled",
            );
          } finally {
            setStoppable(null);
          }
          context.current.installation = decision.installation;
          update("engine", { detail: t.engineReady(target.engineName) });
          return "done";
        }
        case "install": {
          setStoppable("engine");
          update("engine", { detail: installProgressLine(null, tr) });
          try {
            const report = await engineInstall(target.engineId, decision.version, (progress) =>
              update("engine", { detail: installProgressLine(progress, i18nRef.current) }),
            );
            const preparation = report.preparation;
            if (preparation !== null && preparation.status !== "ready") {
              throw new StepError(
                preparation.status === "failed"
                  ? t.installedNotPrepared(
                      `${target.engineName} ${report.version}`,
                      simplePrepareFailurePhrase(preparation.code, tr),
                    )
                  : preparation.status === "cancelled"
                    ? t.stoppedKept
                    : t.missingComponentsAfterInstall(`${target.engineName} ${report.version}`),
                preparation.status === "failed" ? uiText(preparation.message, i18nRef.current) : null,
                preparation.status === "cancelled",
              );
            }
          } catch (rejection) {
            if (rejection instanceof StepError) throw rejection;
            const error = asInstallCommandError(rejection);
            throw new StepError(
              error.code === "cancelled"
                ? t.stoppedNothing
                : simpleInstallFailureSentence(error.code, target.engineName, decision.version, tr),
              errorText(error, tr),
              error.code === "cancelled",
            );
          } finally {
            setStoppable(null);
          }
          const rescan = await engineInstallationsScan([]);
          installation = appInstallationOf(rescan.installations, target.engineId);
          if (installation === null) {
            throw new StepError(
              t.exeMissing(target.engineName),
              null,
            );
          }
          context.current.installation = installation;
          update("engine", { detail: t.installed(`${target.engineName} ${decision.version}`) });
          return "done";
        }
      }
    },
    [update, attach],
  );

  /* ── Paso 2: modelo ────────────────────────────────────────────────── */
  /** Si el backend ya descarga ESTA variante (desde cualquier página, o desde
   *  antes de recargar), se sigue esa descarga hasta su final real. Devuelve
   *  si la descarga de este recorrido acaba de terminar bien. */
  const followDownload = useCallback(
    async (target: CandidateDto): Promise<boolean> => {
      let configuring = false;
      let last: Awaited<ReturnType<typeof modelDownloadsStatus>>["last"] = null;
      const attached = await attach(
        "model",
        async () => {
          const now = await modelDownloadsStatus();
          last = now.last;
          if (now.active === null || now.active.target.variantId !== target.variantId) return null;
          configuring = activeDownloadStage(now.active) === "configuring";
          return activeDownloadLine(now.active, i18nRef.current);
        },
        (line) => showModelProgress(configuring, line),
      );
      const ended = last as Awaited<ReturnType<typeof modelDownloadsStatus>>["last"];
      if (!attached && !reattaching.current) return false;
      if (ended === null || ended.target.variantId !== target.variantId) return false;
      if (ended.outcome === "completed") return true;
      const tr = i18nRef.current;
      const stopped = ended.outcome === "cancelled";
      const detail = ended.message === null ? null : uiText(ended.message, tr);
      throw new StepError(
        stopped
          ? target.engineId === "strata"
            ? tr.t.start.stoppedRetry
            : tr.t.start.stoppedKeepDownload
          : target.engineId === "strata"
            ? strataDownloadErrorSimpleMessage(ended.code ?? "", detail ?? "", tr)
            : (detail ?? tr.t.downloads.failedPlain),
        detail,
        stopped,
      );
    },
    [attach, showModelProgress],
  );

  const runModel = useCallback(
    async (target: CandidateDto): Promise<"done" | "skipped"> => {
      const tr = i18nRef.current;
      const t = tr.t.start;
      const action = target.action;
      const followed = await followDownload(target);
      if (action.kind !== "strataModel") {
        const download = async (packId: string) => {
          setStoppable("model");
          update("model", { detail: basaltProgressLine(null, tr) });
          try {
            return await basaltModelDownload(packId, (progress) =>
              update("model", { detail: basaltProgressLine(progress, i18nRef.current) }),
            );
          } catch (rejection) {
            const error = asBasaltDownloadError(rejection);
            throw new StepError(
              error.code === "cancelled"
                ? t.stoppedKeepDownload
                : errorText(error, i18nRef.current),
              error.detail === null ? null : uiText(error.detail, i18nRef.current),
              error.code === "cancelled",
            );
          } finally {
            setStoppable(null);
          }
        };
        let already = true;
        if (target.present && target.presentPath !== null) {
          context.current.modelPath = target.presentPath;
        } else {
          const report = await download(action.packId);
          context.current.modelPath = report.path;
          already = report.outcome === "alreadyPresent" && !followed;
        }
        // Lo que le hace ver las imágenes va en otro archivo (T16).
        if (action.kind === "ggufModel" && action.visionPackId !== null) {
          const eyes = await download(action.visionPackId);
          already = already && eyes.outcome === "alreadyPresent";
        }
        update("model", { detail: already ? t.alreadyPresent : t.downloadedChecked });
        return already ? "skipped" : "done";
      }

      // Strata: fila documentada + run config presente o descarga.
      const installation = context.current.installation;
      if (installation === null) throw new StepError(t.missingEngine, null);
      const catalog = await strataModelCatalog(false);
      const row =
        catalog.rows.find((r) => r.family === action.family && r.model === action.model) ?? null;
      if (row === null) {
        throw new StepError(
          t.strataModelGone,
          `${action.family}/${action.model}`,
        );
      }
      context.current.strataRow = row;
      const findRunConfig = async () => {
        const scan = await strataModelsScan();
        return (
          scan.runConfigs.find(
            (config) => resolveStrataRunConfigRow(config, catalog.rows) === row,
          ) ?? null
        );
      };
      const existing = await findRunConfig();
      if (existing !== null) {
        context.current.runConfigPath = existing.path;
        context.current.runConfigGpu = existing.gpu;
        update("model", { detail: followed ? t.downloaded : t.alreadyPresent });
        return followed ? "done" : "skipped";
      }
      setStoppable("model");
      update("model", { detail: strataProgressLine(null, tr) });
      try {
        await strataModelDownload({
          installationId: installation.id,
          family: row.family,
          model: row.model,
          contextTokens: STRATA_DEFAULT_CONTEXT_TOKENS,
          gpuIndex: strataEffectiveGpuIndex(row.cardPlan, null),
          // El usuario pulsó «Instalar y empezar» viendo qué y cuánto se
          // descarga: esa es la confirmación explícita del contrato.
          confirmed: true,
          onProgress: (progress) =>
            showModelProgress(
              strataStage(progress) === "configuring",
              strataProgressLine(progress, i18nRef.current),
            ),
        });
      } catch (rejection) {
        const error = asStrataCommandError(rejection);
        throw new StepError(
          error.code === "cancelled"
            ? t.stoppedRetry
            : strataDownloadErrorSimpleMessage(error.code, errorText(error, tr), tr),
          errorText(error, tr),
          error.code === "cancelled",
        );
      } finally {
        setStoppable(null);
      }
      const written = await findRunConfig();
      if (written === null) {
        throw new StepError(
          t.strataModelMissing,
          null,
        );
      }
      context.current.runConfigPath = written.path;
      context.current.runConfigGpu = written.gpu;
      update("model", { detail: t.downloaded });
      return "done";
    },
    [update, followDownload, showModelProgress],
  );

  /* ── Paso 3: configuración (perfil) ────────────────────────────────── */
  const runConfigure = useCallback(
    async (target: CandidateDto): Promise<"done" | "skipped"> => {
      const t = i18nRef.current.t.start;
      const installation = context.current.installation;
      if (installation === null) throw new StepError(t.missingEngine, null);
      if (target.engineId === "basalt") {
        const modelPath = context.current.modelPath;
        if (modelPath === null) throw new StepError(t.missingModel, null);
        const suggestion = await guidedSetupSuggest(installation.exePath, modelPath);
        if (!suggestion.fit.fits) {
          throw new StepError(
            t.doesNotFit,
            uiText(suggestion.memoryPlan?.estimate ?? suggestion.fit.estimate, i18nRef.current),
          );
        }
        let profileId: string | null = null;
        try {
          profileId = findEquivalentBasalt(await profilesList(), suggestion.profile)?.profile.id ?? null;
        } catch {
          profileId = null;
        }
        const reused = profileId !== null;
        if (profileId === null) {
          const stored = await guidedSetupConfirm(suggestion.profile);
          profileId = stored.profile.id;
          notifyProfilesChanged();
        }
        context.current.profileId = profileId;
        update("configure", { detail: reused ? t.sameConfig : t.configSaved });
        return reused ? "skipped" : "done";
      }

      if (target.engineId === "llama-cpp") {
        const modelPath = context.current.modelPath;
        if (modelPath === null) throw new StepError(t.missingModel, null);
        const values = {
          exePath: installation.exePath,
          modelPath,
          port: LLAMA_DEFAULT_PORT,
          ...(target.contextTokens === null ? {} : { tuning: { maxContext: target.contextTokens } }),
        };
        let profileId: string | null = null;
        try {
          profileId = findEquivalentLlama(await llamaProfilesList(), values)?.profile.id ?? null;
        } catch {
          profileId = null;
        }
        const reused = profileId !== null;
        if (profileId === null) {
          const version = installation.version;
          const envelope = await llamaProfilesCreate({
            id: "",
            name: [target.engineName, ...(version === null ? [] : [version]), "·", target.label].join(" "),
            ...values,
          });
          profileId = envelope.profile.id;
          notifyProfilesChanged();
        }
        context.current.profileId = profileId;
        update("configure", { detail: reused ? t.sameConfig : t.configSaved });
        return reused ? "skipped" : "done";
      }

      // Strata.
      const row = context.current.strataRow;
      const runConfig = context.current.runConfigPath;
      const installRoot = strataInstallRootFromExe(installation.exePath);
      if (row === null || runConfig === null || installRoot === null) {
        throw new StepError(t.strataConfigFailed, installation.exePath);
      }
      // Tarjetas: si la configuración escrita no usa las del plan, se
      // reescribe sin volver a descargar (mismo criterio que el asistente).
      const effectiveGpu = strataEffectiveGpuIndex(row.cardPlan, null);
      if (strataCardsMismatch(effectiveGpu, context.current.runConfigGpu)) {
        await strataModelCards({
          installationId: installation.id,
          family: row.family,
          model: row.model,
          contextTokens: STRATA_DEFAULT_CONTEXT_TOKENS,
          gpuIndex: effectiveGpu,
          confirmed: true,
        });
      }
      const values = {
        installRoot,
        runConfig,
        family: row.family,
        model: row.model,
        contextTokens: STRATA_DEFAULT_CONTEXT_TOKENS,
        port: STRATA_DEFAULT_PORT,
      };
      let profileId: string | null = null;
      try {
        profileId = findEquivalentStrata(await strataProfilesList(), values)?.profile.id ?? null;
      } catch {
        profileId = null;
      }
      const reused = profileId !== null;
      if (profileId === null) {
        const version = installation.version;
        const envelope = await strataProfilesCreate({
          id: "",
          name: version !== null ? `Strata ${version} · ${row.label}` : `Strata · ${row.label}`,
          ...values,
        });
        profileId = envelope.profile.id;
        notifyProfilesChanged();
      }
      context.current.profileId = profileId;
      update("configure", { detail: reused ? t.sameConfig : t.configSaved });
      return reused ? "skipped" : "done";
    },
    [update],
  );

  /* ── Paso 4: arranque ──────────────────────────────────────────────── */
  const runStart = useCallback(
    async (target: CandidateDto): Promise<void> => {
      const profileId = context.current.profileId;
      const t = i18nRef.current.t.start;
      if (profileId === null) throw new StepError(t.missingConfig, null);
      update("start", { detail: t.startingEngine });
      if (reattaching.current) {
        // Se recargó con este perfil ya arrancando (o en marcha): no se
        // arranca dos veces; lo sigue el efecto de «listo».
        const now = await refresh();
        if (now !== null && now.active && now.profileId === profileId) return;
      }
      if (target.engineId === "strata") {
        publish(await strataServiceStart(profileId));
      } else if (target.engineId === "llama-cpp") {
        publish(await llamaServiceStart(profileId));
      } else {
        await command("start", profileId);
      }
      // «Listo» lo decide el estado real del supervisor (efecto de abajo).
    },
    [command, publish, refresh, update],
  );

  const run = useCallback(async (options?: { reattach?: boolean }) => {
    if (candidate === null || running.current) return;
    running.current = true;
    reattaching.current = options?.reattach === true;
    startSeen.current = false;
    setPhase("running");
    setFailure(null);
    let startAt = resumeIndex(steps) ?? 0;
    // La configuración pudo fallar DENTRO del instalador del modelo: sin el
    // modelo a mano se vuelve a su paso (no descarga otra vez lo que ya está).
    const { modelPath, runConfigPath } = context.current;
    if (startAt > 1 && modelPath === null && runConfigPath === null) startAt = 1;
    for (const id of STEP_ORDER.slice(startAt)) update(id, { status: "pending", detail: null });
    const runners: Record<StepId, (target: CandidateDto) => Promise<unknown>> = {
      engine: runEngine,
      model: runModel,
      configure: runConfigure,
      start: runStart,
    };
    try {
      for (const id of STEP_ORDER.slice(startAt)) {
        shownStep.current = id;
        update(id, { status: "running", detail: null });
        const outcome = await runners[id](candidate);
        // La interfaz se fue (recarga): sigue la nueva, no esta.
        if (!mounted.current) return;
        if (id !== "start") {
          update(id, { status: outcome === "skipped" ? "skipped" : "done" });
        }
      }
    } catch (rejection) {
      if (!mounted.current) return;
      const error =
        rejection instanceof StepError
          ? rejection
          : new StepError(describeRejection(rejection, i18nRef.current), null);
      // Las alertas de la app (respuesta con forma inesperada) en el idioma
      // de la interfaz; los mensajes de Rust, tal cual.
      const localize = (text: string) => localizeAppMessage(text, i18nRef.current);
      const current = shownStep.current;
      const slow = slowStartOf(rejection, context.current.profileId ?? "");
      update(current, { status: slow === null ? "failed" : "pending", detail: localize(error.message) });
      setFailure({
        step: current,
        message: localize(error.message),
        detail: error.detail === null ? null : localize(error.detail),
        stopped: error.stopped,
        shortage: shortageOf(rejection),
        slow,
      });
      setPhase("failed");
    } finally {
      running.current = false;
    }
  }, [candidate, steps, runEngine, runModel, runConfigure, runStart, update, mounted]);

  // «Listo» o fallo del arranque: estado REAL del supervisor.
  useEffect(() => {
    const profileId = context.current.profileId;
    if (phase !== "running" || status === null || profileId === null) return;
    const ours = status.profileId === profileId;
    if (ours && status.active) startSeen.current = true;
    if (startSeen.current && status.state !== "error" && !(ours && status.active)) {
      // Lo detuvieron (desde otra página) antes de estar listo: el recorrido
      // no puede quedarse «en marcha» para siempre.
      const message = i18nRef.current.t.start.startStopped;
      update("start", { status: "failed", detail: message });
      setFailure({ step: "start", message, detail: null, stopped: true, shortage: null, slow: null });
      setPhase("failed");
      return;
    }
    if (!ours) return;
    if (status.state === "ready") {
      update("start", { status: "done", detail: i18nRef.current.t.start.running });
      setPhase("ready");
      return;
    }
    if (status.state === "error") {
      let active = true;
      void (async () => {
        const observed = await observeRunFailure(
          status,
          candidate?.engineId === "strata" ? "strata" : null,
          i18nRef.current,
        );
        if (!active || !mounted.current) return;
        update("start", { status: "failed", detail: observed.message });
        setFailure({
          step: "start",
          message: i18nRef.current.t.start.startFailed,
          detail: observed.message,
          stopped: false,
          shortage: null,
          slow: null,
        });
        setPhase("failed");
      })();
      return () => {
        active = false;
      };
    }
  }, [status, phase, candidate, update, mounted]);

  /** Detiene la tarea larga en curso (conserva lo descargado). */
  const stop = useCallback(async () => {
    if (stoppable === null || candidate === null) return;
    stopRequested.current = true;
    try {
      if (stoppable === "engine") {
        await engineInstallCancel();
        await enginePrepareCancel();
      } else if (candidate.action.kind !== "strataModel") {
        await basaltModelDownloadCancel();
      } else {
        await strataModelDownloadCancel();
      }
    } catch {
      // La tarea sigue: el usuario puede volver a pulsar.
    }
  }, [stoppable, candidate]);

  return { steps, phase, failure, stoppable, run, stop };
}

export type InstallAndStart = ReturnType<typeof useInstallAndStart>;
