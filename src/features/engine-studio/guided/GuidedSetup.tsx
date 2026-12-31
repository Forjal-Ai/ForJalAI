/**
 * Configuración guiada «Configurar y arrancar» (orquestador).
 *
 * Asistente de 3 pasos (motor → modelo → revisar y arrancar) que PROPONE una
 * configuración de perfil a partir del hardware real del equipo y de la
 * instalación/modelo elegidos, y la lanza por el supervisor existente. Las
 * piezas viven en este directorio:
 *
 * - `StepEngine`: paso 1 (instalaciones detectadas de los tres motores).
 * - `basalt/`: paso 2 (modelo `.basalt`) y paso 3 (sugerencia del backend
 *   + editor avanzado) de la rama Basalt.
 * - `strata/`: paso 2 (modelos presentes + catálogo documentado + descarga
 *   con confirmación explícita y progreso real) y paso 3 (propuesta local
 *   solo con lo documentado, decisión 73) de la rama Strata.
 * - `llama/`: paso 2 (GGUF del equipo + descarga) y paso 3 (configuración
 *   guardada o la que propone ForJalAI) de la rama llama.cpp.
 * - `useGuidedLaunch`: crear el perfil (una sola vez) + arrancar, detener y
 *   capturar el diagnóstico de un fallo de arranque (`LaunchFailure`).
 *
 * - `ModelList`, `useSavedSetups` y `SavedSetup`: lo que comparten las tres
 *   ramas en los pasos 2 y 3, para que se vean y se usen igual.
 *
 * El motor se elige en un solo sitio, el desplegable de arriba: el asistente
 * configura siempre ese.
 *
 * El asistente se muestra cuando NO hay motor gestionado en marcha: la
 * ejecución en marcha (también la que lanza el propio asistente) la muestra
 * «Tu motor», con «Abrir chat» y «Detener». Un fallo de arranque rechazado
 * al lanzar se queda en el asistente (`LaunchFailure`).
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Badge, Card } from "../../../components";
import { useSupervisorStatus } from "../../../lib/supervisorStatus";
import { usePreferences } from "../../../lib/preferences";
import { useI18n } from "../../../i18n/I18nProvider";
import { describeRejection } from "../../../lib/profiles";
import {
  engineInstallationsScan,
  type EngineInstallationDto,
} from "../../../lib/engineInstallations";
import { primaryInstallation } from "../../../lib/engineOverview";
import { pickPath } from "../../../lib/filePicker";
import { uiText } from "../../../lib/uiText";
import { modelTitle } from "../../model-studio/ModelRow";
import type { StrataRunConfigDto } from "../../../lib/strataModels";
import { presentFit, type GuidedEngineId } from "../../../lib/strataGuided";
import { BasaltModelStep } from "./basalt/BasaltModelStep";
import { BasaltProposal } from "./basalt/BasaltProposal";
import { useBasaltSetup } from "./basalt/useBasaltSetup";
import { LaunchFailure } from "./LaunchFailure";
import { LlamaModelStep } from "./llama/LlamaModelStep";
import { LlamaProposal } from "./llama/LlamaProposal";
import { useLlamaSetup } from "./llama/useLlamaSetup";
import { SavedReview, SetupSelect } from "./SavedSetup";
import { StepEngine } from "./StepEngine";
import { StrataModelStep } from "./strata/StrataModelStep";
import { StrataProposal } from "./strata/StrataProposal";
import { useStrataDownload } from "./strata/useStrataDownload";
import { useStrataModels } from "./strata/useStrataModels";
import { useStrataProposal } from "./strata/useStrataProposal";
import { strataChoiceKey, type Failure, type Phase } from "./labels";
import { useGuidedLaunch } from "./useGuidedLaunch";
import { useMounted } from "./useMounted";
import { useSavedSetups } from "./useSavedSetups";

/** Motores del asistente, en el orden de la lista del paso 1. */
const ENGINES: readonly string[] = ["basalt", "strata", "llama-cpp"] satisfies GuidedEngineId[];

export interface GuidedSetupProps {
  /** Motor elegido arriba: es el que se configura (`null` = cualquiera). */
  engine?: string | null;
  /** Cada incremento vuelve a buscar las instalaciones (cambiaron). */
  installSignal?: number;
  /** Abre la página Modelos. */
  onOpenModels?: () => void;
}

export function GuidedSetup({ engine = null, installSignal = 0, onOpenModels }: GuidedSetupProps) {
  const { userMode } = usePreferences();
  const i18n = useI18n();
  // Para los textos que se escriben en callbacks asíncronos.
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  const simple = userMode !== "advanced";
  // El estado del supervisor vive en el contexto compartido (la misma
  // fuente de verdad que el panel de supervisor y la ficha del motor
  // gestionado): una sola ejecución gestionada a la vez.
  const { status, unsupported } = useSupervisorStatus();
  const mounted = useMounted();

  const [step, setStep] = useState(1);

  // Paso 1 — instalación (de cualquiera de los tres motores).
  const [installations, setInstallations] = useState<EngineInstallationDto[] | null>(null);
  const [installationsError, setInstallationsError] = useState<string | null>(null);
  /** Motor elegido en el paso 1 (`null` = nada elegido todavía). */
  const [engineId, setEngineId] = useState<GuidedEngineId | null>(null);
  // Basalt y llama.cpp: ruta del ejecutable.
  const [exePath, setExePath] = useState<string | null>(null);
  // Strata: instalación elegida (su `id` alimenta la descarga y su ruta el
  // lanzador del que se deriva la raíz de instalación).
  const [strataInstallation, setStrataInstallation] = useState<EngineInstallationDto | null>(null);
  const [llamaInstallation, setLlamaInstallation] = useState<EngineInstallationDto | null>(null);
  /** La instalación seleccionada en el último cambio (evita que un
   *  reescaneo con una sola instalación pise una elección existente). */
  const selectionRef = useRef<EngineInstallationDto | null>(null);

  // Lanzamiento: el fallo y el perfil lanzado deciden la fase.
  const [failure, setFailure] = useState<Failure | null>(null);
  const [launchedProfileId, setLaunchedProfileId] = useState<string | null>(null);

  // ── Fase derivada del estado REAL del supervisor ─────────────────────
  // Con CUALQUIER ejecución gestionada en marcha (también la lanzada por el
  // propio asistente) los pasos ceden: la ejecución en marcha la muestra
  // «Tu motor» (motor, modelo, estado, «Abrir chat» y «Detener»). El
  // asistente conserva su estado mientras está oculto.
  const runActive = status?.active === true;
  const hidden = runActive;
  const phase: Phase = failure !== null ? "failed" : "steps";
  const stepsActive = !unsupported && !hidden && phase === "steps";

  // ── Ramas por motor ───────────────────────────────────────────────────
  const strata = useStrataModels({ stepsActive, step, engineId, strataInstallation });
  const strataKey = strataChoiceKey(strata.strataChoice);
  const basalt = useBasaltSetup({ stepsActive, step, engineId, exePath, strataKey });
  const proposal = useStrataProposal({
    engineId,
    strataInstallation,
    strataChoice: strata.strataChoice,
    installRoot: strata.installRoot,
    exePath,
    modelPath: basalt.modelPath,
    strataKey,
  });
  const download = useStrataDownload({
    stepsActive,
    step,
    engineId,
    strataInstallation,
    downloadAvailable: strata.downloadAvailable,
    cardsOverride: proposal.cardsOverride,
    setCardsOverride: proposal.setCardsOverride,
    setStrataChoice: strata.setStrataChoice,
    setStrataScan: strata.setStrataScan,
  });
  const llama = useLlamaSetup({ stepsActive, step, engineId, installation: llamaInstallation });
  // El modelo elegido, dicho igual para los tres motores.
  const known =
    engineId === "llama-cpp"
      ? llama.model
      : engineId === "basalt" && basalt.modelPath !== null
        ? basalt.known(basalt.modelPath)
        : null;
  const strataModel = engineId === "strata" ? strata.strataChoice : null;
  const strataFit = strataModel?.row == null ? null : presentFit(strataModel.row);
  const modelAt =
    engineId === "strata"
      ? (strataModel?.runConfigPath ?? null)
      : engineId === "llama-cpp"
        ? (llama.model?.path ?? null)
        : basalt.modelPath;
  const canPropose =
    engineId === "strata"
      ? strata.choiceUsable
      : engineId === "llama-cpp"
        ? llama.draft !== null
        : basalt.modelPath !== null;
  const setups = useSavedSetups({
    active: stepsActive && step !== 1,
    engineId,
    engineAt: engineId === "strata" ? strata.installRoot : exePath,
    modelAt,
    canPropose,
  });
  const usable = canPropose || setups.saved !== null;
  const launch = useGuidedLaunch({
    engineId,
    failure,
    setFailure,
    launchedProfileId,
    setLaunchedProfileId,
    draft: basalt.draft,
    strataChoice: strata.strataChoice,
    strataInstallation,
    installRoot: strata.installRoot,
    proposedName: proposal.proposedName,
    contextTokens: proposal.contextTokens,
    port: proposal.port,
    cardsOverride: proposal.cardsOverride,
    strataScan: strata.strataScan,
    setStrataScan: strata.setStrataScan,
    exePath,
    modelPath: basalt.modelPath,
    strataKey,
    savedId: setups.saved?.id ?? null,
    llama: llama.draft,
    llamaKey: llama.key,
  });

  const { clearModels } = basalt;
  const { setStrataChoice } = strata;
  const { resetForInstallation, clearMessages } = download;

  /** Aplica la elección de una instalación del paso 1 (de un solo motor):
   *  fija el motor y limpia la rama del otro motor (un solo motor por
   *  configuración; la elección no se mezcla). */
  const applyInstallationSelection = useCallback(
    (installation: EngineInstallationDto) => {
      selectionRef.current = installation;
      if (installation.engineId === "strata") {
        setEngineId("strata");
        setStrataInstallation(installation);
        // La rama Basalt se limpia (no se mezcla un ejecutable con Strata).
        setExePath(null);
        clearModels();
      } else if (installation.engineId === "llama-cpp") {
        setEngineId("llama-cpp");
        setExePath(installation.exePath);
        setStrataInstallation(null);
        clearModels();
      } else {
        setEngineId("basalt");
        setExePath(installation.exePath);
        setStrataInstallation(null);
      }
      setLlamaInstallation(installation.engineId === "llama-cpp" ? installation : null);
      // La elección de modelo y el estado de descarga se reinician: el
      // camino de configuración cambió.
      setStrataChoice(null);
      resetForInstallation();
    },
    [clearModels, setStrataChoice, resetForInstallation],
  );

  // Paso 1: instalaciones detectadas de los tres motores con ejecutable
  // presente. El escaneo se lanza una vez; «Reescanear» lo repite. Si SOLO
  // HAY UNA instalación ofrecida, se elige sola.
  const scanInstallations = useCallback(async () => {
    setInstallationsError(null);
    try {
      const report = await engineInstallationsScan();
      if (!mounted.current) return;
      const list = report.installations
        .filter(
          (installation) =>
            ENGINES.includes(installation.engineId) && installation.verification === "exeExists",
        )
        .sort((a, b) => ENGINES.indexOf(a.engineId) - ENGINES.indexOf(b.engineId));
      setInstallations(list);
      // La elegida ya no está (se desinstaló): no se arrastra.
      const selected = selectionRef.current;
      if (selected !== null && !list.some((item) => item.id === selected.id)) {
        selectionRef.current = null;
        setEngineId(null);
        setExePath(null);
        setStrataInstallation(null);
        setLlamaInstallation(null);
      }
    } catch (rejection) {
      if (!mounted.current) return;
      setInstallations([]);
      setInstallationsError(describeRejection(rejection, i18nRef.current));
    }
  }, [mounted]);

  /** Nada elegido: el motor de arriba no está instalado. */
  const clearSelection = useCallback(() => {
    selectionRef.current = null;
    setEngineId(null);
    setExePath(null);
    setStrataInstallation(null);
    setLlamaInstallation(null);
    clearModels();
    setStrataChoice(null);
    resetForInstallation();
  }, [clearModels, setStrataChoice, resetForInstallation]);

  // Solo las del motor de arriba. T1.8 — Sencillo ofrece solo las instalaciones hechas por la app
  // («Basalt 0.7.2»); las detectadas fuera de la app y las rutas son de
  // Avanzado.
  const offeredInstallations = useMemo(
    () =>
      installations === null
        ? null
        : installations.filter(
            (installation) =>
              (engine === null || installation.engineId === engine) &&
              (!simple || installation.source === "appInstallation"),
          ),
    [installations, simple, engine],
  );
  useEffect(() => {
    if (offeredInstallations?.length === 1 && selectionRef.current === null) {
      applyInstallationSelection(offeredInstallations[0]!);
    }
  }, [offeredInstallations, applyInstallationSelection]);

  // Al elegir motor arriba, el asistente vuelve al paso 1 con su instalación
  // más nueva, o sin ninguna si no está instalado. Dentro del mismo motor, lo
  // que se elija después en la lista se respeta.
  const followedEngine = useRef<string | null>(null);
  useEffect(() => {
    if (engine === null || offeredInstallations === null) return;
    const chosen = selectionRef.current !== null || exePath !== null;
    if (followedEngine.current === engine && chosen) return;
    const changed = followedEngine.current !== engine;
    followedEngine.current = engine;
    if (selectionRef.current?.engineId === engine) return;
    const newest = primaryInstallation(
      offeredInstallations.filter((item) => item.source === "appInstallation"),
    );
    if (newest !== null) applyInstallationSelection(newest);
    else if (changed) clearSelection();
    setStep(1);
  }, [engine, exePath, offeredInstallations, applyInstallationSelection, clearSelection]);

  useEffect(() => {
    if (!stepsActive || step !== 1) return;
    if (installations === null && installationsError === null) {
      void scanInstallations();
    }
  }, [stepsActive, step, installations, installationsError, scanInstallations]);

  // T3b, fase 5 — Al instalar o desinstalar desde el panel del motor, la lista se
  // pone al día sola (y el motor nuevo se elige solo si es el único). La señal del montaje no busca: de
  // eso se encarga el efecto anterior.
  const [seenInstallSignal, setSeenInstallSignal] = useState(installSignal);
  useEffect(() => {
    if (installSignal === seenInstallSignal) return;
    setSeenInstallSignal(installSignal);
    void scanInstallations();
  }, [installSignal, seenInstallSignal, scanInstallations]);

  const pickExeManually = async () => {
    try {
      const picked = await pickPath("engineExe", exePath ?? undefined, i18nRef.current);
      if (picked !== null && mounted.current) {
        setExePath(picked);
        // La ruta elegida a mano es del motor Basalt (la rama Strata elige
        // instalaciones detectadas; la descarga exige instalación de la app).
        setEngineId("basalt");
        setStrataInstallation(null);
        selectionRef.current = null;
      }
    } catch {
      if (mounted.current) {
        setInstallationsError(i18nRef.current.t.guided.pickerFailedExe);
      }
    }
  };

  /** Elige un modelo de Strata YA presente: la confirmación y los mensajes
   *  de descarga anteriores dejan de corresponder. */
  const chooseStrataExisting = (runConfig: StrataRunConfigDto) => {
    strata.chooseExisting(runConfig);
    clearMessages();
  };

  const tg = i18n.t.guided;
  // El asistente solo necesita el runtime de escritorio (todo es IPC real).
  if (unsupported) return null;
  // Con la ejecución gestionada de OTRA parte en marcha, los pasos ceden.
  if (hidden) return null;

  // ── Fase «fallo»: diagnóstico llano + detalle + reintento ────────────
  if (phase === "failed" && failure !== null) {
    return (
      <LaunchFailure
        failure={failure}
        profileId={launchedProfileId}
        simple={simple}
        launching={launch.launching}
        stopError={launch.stopError}
        onRetry={() => void launch.launch()}
        onStop={() => void launch.stop()}
        onChange={() => {
          setFailure(null);
          setStep(1);
        }}
      />
    );
  }

  // ── Fase «pasos»: asistente de 3 pasos ───────────────────────────────
  return (
    <Card
      className="law-guided"
      title={tg.title}
      description={simple ? tg.descriptionSimple : tg.descriptionAdvanced}
      actions={<Badge variant="neutral">{tg.stepOf(step)}</Badge>}
    >
      <ol className="law-guided__steps" aria-label={tg.progressLabel}>
        <li className={step === 1 ? "is-active" : step > 1 ? "is-done" : undefined}>{tg.stepEngine}</li>
        <li className={step === 2 ? "is-active" : step > 2 ? "is-done" : undefined}>{tg.stepModel}</li>
        <li className={step === 3 ? "is-active" : undefined}>{tg.stepReview}</li>
      </ol>

      {step === 1 && (
        <StepEngine
          simple={simple}
          engine={engine}
          installations={offeredInstallations}
          installationsError={installationsError}
          engineId={engineId}
          exePath={exePath}
          strataInstallation={strataInstallation}
          onSelect={applyInstallationSelection}
          onPickExe={() => void pickExeManually()}
          onRescan={() => void scanInstallations()}
          onContinue={() => setStep(2)}
        />
      )}

      {step === 2 && engineId === "basalt" && (
        <BasaltModelStep
          simple={simple}
          basalt={basalt}
          onOpenModels={onOpenModels}
          onBack={() => setStep(1)}
          onContinue={() => setStep(3)}
        />
      )}

      {step === 2 && engineId === "strata" && (
        <StrataModelStep
          simple={simple}
          strata={strata}
          download={download}
          cardsOverride={proposal.cardsOverride}
          setCardsOverride={proposal.setCardsOverride}
          onChooseExisting={chooseStrataExisting}
          usable={usable}
          onOpenModels={onOpenModels}
          onBack={() => setStep(1)}
          onContinue={() => setStep(3)}
        />
      )}

      {step === 2 && engineId === "llama-cpp" && (
        <LlamaModelStep
          simple={simple}
          llama={llama}
          usable={usable}
          onOpenModels={onOpenModels}
          onBack={() => setStep(1)}
          onContinue={() => setStep(3)}
        />
      )}

      {step === 3 && <SetupSelect setups={setups} disabled={launch.launching} />}
      {step === 3 && setups.saved !== null && (
        <SavedReview
          simple={simple}
          setup={setups.saved}
          title={
            known !== null
              ? modelTitle(known, simple)
              : (strataModel?.row?.label ?? (modelAt ?? "").replace(/^.*[\\/]/, ""))
          }
          fitText={
            known?.fit != null
              ? uiText(known.fit.reason, i18n)
              : strataFit !== null
                ? uiText(strataFit.detail, i18n)
                : null
          }
          doesNotFit={known?.fit?.verdict === "doesNotFit" || strataFit?.verdict === "doesNotFit"}
          launch={launch}
          onBack={() => setStep(2)}
        />
      )}

      {step === 3 && setups.saved === null && engineId === "llama-cpp" && (
        <LlamaProposal simple={simple} llama={llama} launch={launch} onBack={() => setStep(2)} />
      )}

      {step === 3 && setups.saved === null && engineId === "basalt" && (
        <BasaltProposal simple={simple} basalt={basalt} launch={launch} onBack={() => setStep(2)} />
      )}

      {step === 3 && setups.saved === null && engineId === "strata" && (
        <StrataProposal
          simple={simple}
          strata={strata}
          proposal={proposal}
          launch={launch}
          onBack={() => setStep(2)}
        />
      )}
    </Card>
  );
}
