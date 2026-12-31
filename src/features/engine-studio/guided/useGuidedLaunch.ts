/**
 * Asistente — lanzamiento: crear el perfil (una sola vez) y arrancarlo por
 * el supervisor existente (Basalt: `guided_setup_confirm` + `start`;
 * Strata: `strata_profiles_create` + `strata_service_start`; llama.cpp:
 * `llama_profiles_create` + `llama_service_start`), detener y
 * capturar el diagnóstico de un fallo de arranque.
 */

import type { LastLaunchEngine } from "../../../lib/lastLaunch";
import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { guidedSetupConfirm } from "../../../lib/guidedSetup";
import {
  asSupervisorError,
  managedRunDiagnostics,
  managedRunLogs,
  type ManagedRunDiagnosticsDto,
  type ManagedRunLogsDto,
  type SupervisorStatusDto,
} from "../../../lib/supervisor";
import { useSupervisorStatus } from "../../../lib/supervisorStatus";
import {
  describeRejection,
  notifyProfilesChanged,
  profilesList,
  type EngineProfileDto,
  type StoredProfileDto,
} from "../../../lib/profiles";
import {
  findEquivalentBasalt,
  findEquivalentLlama,
  findEquivalentStrata,
} from "../../../lib/profileEquivalence";
import {
  llamaProfilesCreate,
  llamaProfilesList,
  llamaServiceStart,
} from "../../../lib/llamaService";
import type { EngineInstallationDto } from "../../../lib/engineInstallations";
import {
  strataModelCards,
  strataModelsScan,
  type StrataModelsScanReportDto,
} from "../../../lib/strataModels";
import {
  strataProfilesCreate,
  strataProfilesList,
  strataServiceStart,
  strataServiceStatus,
  type StrataProfileEnvelopeDto,
} from "../../../lib/strataService";
import {
  strataCardsMismatch,
  strataEffectiveGpuIndex,
  type GuidedEngineId,
  type StrataCardsOverride,
} from "../../../lib/strataGuided";
import type { Failure, StrataModelChoice } from "./labels";
import type { LlamaDraft } from "./llama/useLlamaSetup";
import { useMounted } from "./useMounted";
import { useI18n } from "../../../i18n/I18nProvider";
import { ES, type I18n } from "../../../i18n";
import { uiText } from "../../../lib/uiText";
import { shortageOf } from "../../../lib/room";
import { SLOW_START } from "../../../lib/slowStart";

/** Lee el diagnóstico existente y las ÚLTIMAS líneas reales del registro
 *  (saneadas y redactadas); la ausencia de cada uno se DECLARA (nunca se
 *  simula). */
export async function readRunEvidence(i18n: I18n = ES): Promise<
  Pick<Failure, "diagnostics" | "diagnosticsError" | "logs" | "logsError">
> {
  let diagnostics: ManagedRunDiagnosticsDto | null = null;
  let diagnosticsError: string | null = null;
  try {
    diagnostics = await managedRunDiagnostics();
  } catch (rejection) {
    diagnosticsError = describeRejection(rejection, i18n);
  }
  let logs: ManagedRunLogsDto | null = null;
  let logsError: string | null = null;
  try {
    logs = await managedRunLogs();
  } catch (rejection) {
    logsError = describeRejection(rejection, i18n);
  }
  return { diagnostics, diagnosticsError, logs, logsError };
}

/** Compone el fallo de una orden de arranque RECHAZADA (camino síncrono):
 *  mensaje y código del rechazo tal cual + diagnóstico y líneas reales. */
export async function failureFromRejection(
  rejection: unknown,
  i18n: I18n = ES,
): Promise<Failure> {
  const error = asSupervisorError(rejection, i18n);
  const evidence = await readRunEvidence(i18n);
  return {
    message: error !== null ? uiText(error.message, i18n) : describeRejection(rejection, i18n),
    code: error?.code ?? null,
    slow: error?.code === SLOW_START ? error.message.code : null,
    shortage: shortageOf(rejection),
    issues: error?.issues ?? [],
    ...evidence,
    strataPhrase: null,
    strataPhase: null,
    strataExitCode: null,
  };
}

/** Compone el fallo OBSERVADO de una ejecución que terminó en error: con
 *  Strata se consulta además el estado del servicio (su `failure.phrase` es
 *  la frase llana compuesta por el backend). Con los demás, si en los registros
 *  se reconoce el motivo, se dice ese, y no que el proceso terminó con tal
 *  código (T11). Sin ninguna de las dos cosas, el mensaje del supervisor tal
 *  cual. */
export async function observeRunFailure(
  status: SupervisorStatusDto,
  engineId: LastLaunchEngine | null,
  i18n: I18n = ES,
): Promise<Failure> {
  const evidence = await readRunEvidence(i18n);
  let strataPhrase: string | null = null;
  let strataPhase: string | null = null;
  let strataExitCode: number | null = null;
  if (engineId === "strata") {
    try {
      const service = await strataServiceStatus();
      if (service.failure !== null) {
        strataPhrase = uiText(service.failure.phrase, i18n);
        strataPhase = service.failure.phase;
        strataExitCode = service.failure.exitCode;
      }
    } catch {
      // La ausencia de frase llana se DECLARA: se usa el mensaje del
      // supervisor tal cual (nunca se fabrica un diagnóstico).
    }
  }
  const known = evidence.diagnostics?.findings.find(({ severity }) => severity === "error");
  return {
    message:
      strataPhrase ??
      (engineId !== "strata" && known !== undefined
        ? i18n.t.system.logFinding[known.code]
        : null) ??
      (status.lastError !== null ? uiText(status.lastError, i18n) : null) ??
      i18n.t.guided.engineEndedWithError,
    code: null,
    slow: null,
    shortage: null,
    issues: [],
    ...evidence,
    strataPhrase,
    strataPhase,
    strataExitCode,
  };
}

export interface GuidedLaunchInput {
  engineId: GuidedEngineId | null;
  failure: Failure | null;
  setFailure: Dispatch<SetStateAction<Failure | null>>;
  launchedProfileId: string | null;
  setLaunchedProfileId: Dispatch<SetStateAction<string | null>>;
  /** Basalt: borrador del perfil propuesto. */
  draft: EngineProfileDto | null;
  /** Strata: elección, instalación y propuesta. */
  strataChoice: StrataModelChoice | null;
  strataInstallation: EngineInstallationDto | null;
  installRoot: string | null;
  proposedName: string | null;
  contextTokens: number;
  port: number;
  cardsOverride: StrataCardsOverride;
  strataScan: StrataModelsScanReportDto | null;
  setStrataScan: Dispatch<SetStateAction<StrataModelsScanReportDto | null>>;
  /** Claves cuyo cambio descarta el perfil ya creado. */
  exePath: string | null;
  modelPath: string | null;
  strataKey: string | null;
  /** Configuración guardada que se arranca tal cual; `null` = la propuesta. */
  savedId: string | null;
  /** llama.cpp: la propuesta y su clave. */
  llama: LlamaDraft | null;
  llamaKey: string | null;
}

export function useGuidedLaunch({
  engineId,
  failure,
  setFailure,
  launchedProfileId,
  setLaunchedProfileId,
  draft,
  strataChoice,
  strataInstallation,
  installRoot,
  proposedName,
  contextTokens,
  port,
  cardsOverride,
  strataScan,
  setStrataScan,
  exePath,
  modelPath,
  strataKey,
  savedId,
  llama,
  llamaKey,
}: GuidedLaunchInput) {
  const mounted = useMounted();
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  const { status, unsupported, command, publish } = useSupervisorStatus();

  const [launching, setLaunching] = useState(false);
  const [confirmError, setConfirmError] = useState<string | null>(null);
  // Perfil YA creado por este asistente (si lo hubo): un relanzamiento
  // reutiliza ese perfil (nunca se crea un duplicado).
  const [createdProfile, setCreatedProfile] = useState<StoredProfileDto | null>(null);
  // Perfil de Strata YA creado por este asistente (mismo criterio).
  const [createdStrataProfile, setCreatedStrataProfile] =
    useState<StrataProfileEnvelopeDto | null>(null);
  const [stopError, setStopError] = useState<string | null>(null);
  // Confirmación EXPLÍCITA para intentar un modelo que CLARAMENTE no cabe.
  // Solo en modo avanzado: en el modo sencillo NO se ofrece «Crear y
  // arrancar» en ese caso.
  const [overrideConfirmed, setOverrideConfirmed] = useState(false);
  // Reescritura de tarjetas en curso durante el lanzamiento (paso 3).
  const [strataCardsApplying, setStrataCardsApplying] = useState(false);

  // Al cambiar la instalación o el modelo, el perfil ya creado (si lo hubo)
  // deja de corresponder: un nuevo camino de configuración merece su propio
  // perfil (la confirmación nunca sobrescribe).
  useEffect(() => {
    setCreatedProfile(null);
    setCreatedStrataProfile(null);
    setConfirmError(null);
    setOverrideConfirmed(false);
  }, [exePath, modelPath, engineId, strataKey, llamaKey]);

  // ── Fallo de arranque: diagnóstico existente + líneas reales ──────────
  const captureFailure = useCallback(
    async (rejection: unknown) => {
      const captured = await failureFromRejection(rejection, i18nRef.current);
      if (!mounted.current) return;
      setFailure(captured);
    },
    [mounted, setFailure],
  );

  // Si la ejecución del asistente termina en ERROR (estado observado), se
  // captura el diagnóstico una vez (la orden de arranque ya rechazó en el
  // camino síncrono; esto cubre el error observado después).
  useEffect(() => {
    if (
      status === null ||
      failure !== null ||
      launchedProfileId === null ||
      status.profileId !== launchedProfileId ||
      status.state !== "error"
    ) {
      return;
    }
    let active = true;
    void (async () => {
      const observed = await observeRunFailure(status, engineId, i18nRef.current);
      if (!active || !mounted.current) return;
      setFailure(observed);
    })();
    return () => {
      active = false;
    };
  }, [status, failure, launchedProfileId, engineId, mounted, setFailure]);

  // ── Lanzamiento: crear (una sola vez) + arrancar por el supervisor ────
  const launchBasalt = useCallback(async () => {
    if (draft === null || launching || unsupported) return;
    setLaunching(true);
    setConfirmError(null);
    setFailure(null);
    try {
      let profileId = createdProfile?.profile.id ?? null;
      if (profileId === null) {
        // 0. T1.8 (ajuste 11): si ya hay un perfil EQUIVALENTE (mismos
        //    valores salvo id y nombre), se reutiliza en vez de crear otro.
        //    Sin lista legible se crea, como antes (nunca se bloquea).
        try {
          const equivalent = findEquivalentBasalt(await profilesList(), draft);
          if (!mounted.current) return;
          if (equivalent !== null) {
            profileId = equivalent.profile.id;
            setCreatedProfile(equivalent);
          }
        } catch {
          // Sin lista: se crea el perfil.
        }
      }
      if (profileId === null) {
        // 1. Crear el perfil NUEVO: el backend garantiza el nombre único
        //    (nunca sobrescribe ni modifica un perfil existente). Un fallo
        //    de creación NO es un fallo de arranque: no hay ejecución que
        //    diagnosticar, se declara el rechazo tal cual.
        try {
          const stored: StoredProfileDto = await guidedSetupConfirm(draft);
          if (!mounted.current) return;
          profileId = stored.profile.id;
          setCreatedProfile(stored);
          // El selector del supervisor y el resto de consumidores se
          // re-suscriben.
          notifyProfilesChanged();
        } catch (rejection) {
          if (mounted.current) setConfirmError(describeRejection(rejection, i18nRef.current));
          return;
        }
      }
      setLaunchedProfileId(profileId);
      // 2. Arrancar por el supervisor EXISTENTE (una sola ejecución
      //    gestionada a la vez: el backend rechaza un segundo arranque).
      await command("start", profileId);
    } catch (rejection) {
      if (!mounted.current) return;
      await captureFailure(rejection);
    } finally {
      if (mounted.current) setLaunching(false);
    }
  }, [
    draft,
    launching,
    unsupported,
    createdProfile,
    command,
    captureFailure,
    mounted,
    setFailure,
    setLaunchedProfileId,
  ]);

  const launchStrata = useCallback(async () => {
    if (engineId !== "strata" || strataChoice === null) return;
    const row = strataChoice.row;
    if (row === null || installRoot === null || launching || unsupported) return;
    setLaunching(true);
    setConfirmError(null);
    setFailure(null);
    try {
      // 0. Tarjetas: si la elección difiere de las tarjetas QUE ESCRIBE la
      //    run config, reescríbela con el comando documentado SIN volver a
      //    descargar (el modelo ya está). Solo con instalación de la app (el
      //    comando localiza su recibo); con una instalación detectada ajena,
      //    la config se usa tal cual la escribió Strata.
      if (strataInstallation !== null) {
        const effectiveGpu = strataEffectiveGpuIndex(row.cardPlan, cardsOverride);
        const currentGpu =
          strataChoice.origin === "existing"
            ? strataChoice.runConfig.gpu
            : (strataScan?.runConfigs.find(
                (config) => config.path === strataChoice.runConfigPath,
              )?.gpu ?? null);
        if (strataCardsMismatch(effectiveGpu, currentGpu)) {
          setStrataCardsApplying(true);
          try {
            await strataModelCards({
              installationId: strataInstallation.id,
              family: row.family,
              model: row.model,
              contextTokens,
              gpuIndex: effectiveGpu,
              confirmed: true,
            });
            if (!mounted.current) return;
            // La run config cambió: el escaneo se refresca.
            try {
              const rescan = await strataModelsScan();
              if (mounted.current) setStrataScan(rescan);
            } catch {
              // El refresco es comodidad: su fallo no rompe el paso.
            }
          } finally {
            if (mounted.current) setStrataCardsApplying(false);
          }
        }
      }
      let profileId = createdStrataProfile?.profile.id ?? null;
      const values = {
        installRoot,
        runConfig: strataChoice.runConfigPath,
        family: row.family,
        model: row.model,
        contextTokens,
        port,
      };
      if (profileId === null) {
        // 0. T1.8 (ajuste 11): perfil EQUIVALENTE ya guardado → se
        //    reutiliza (mismo criterio que Basalt).
        try {
          const equivalent = findEquivalentStrata(await strataProfilesList(), values);
          if (!mounted.current) return;
          if (equivalent !== null) {
            profileId = equivalent.profile.id;
            setCreatedStrataProfile(equivalent);
          }
        } catch {
          // Sin lista: se crea el perfil.
        }
      }
      if (profileId === null) {
        // 1. Crear el perfil de Strata NUEVO (NUNCA sobrescribe: con el id
        //    vacío el backend asigna un slug único). Un fallo de creación
        //    NO es un fallo de arranque: se declara el rechazo tal cual.
        try {
          const envelope = await strataProfilesCreate({
            id: "",
            name: proposedName ?? row.label,
            ...values,
          });
          if (!mounted.current) return;
          profileId = envelope.profile.id;
          setCreatedStrataProfile(envelope);
          // T1.8: «Tu motor» y el supervisor (que listan los dos
          // almacenes) releen sus listas.
          notifyProfilesChanged();
        } catch (rejection) {
          if (mounted.current) setConfirmError(describeRejection(rejection, i18nRef.current));
          return;
        }
      }
      setLaunchedProfileId(profileId);
      // 2. Arrancar el servicio gestionado de Strata: el supervisor
      //    EXISTENTE sigue siendo el dueño del proceso (la respuesta nunca
      //    afirma disponibilidad; el contexto compartido vigila la
      //    transición hasta «listo»).
      const answer = await strataServiceStart(profileId);
      if (!mounted.current) return;
      publish(answer);
    } catch (rejection) {
      if (!mounted.current) return;
      await captureFailure(rejection);
    } finally {
      if (mounted.current) setLaunching(false);
    }
  }, [
    engineId,
    strataChoice,
    installRoot,
    launching,
    unsupported,
    createdStrataProfile,
    proposedName,
    strataInstallation,
    contextTokens,
    port,
    cardsOverride,
    strataScan,
    setStrataScan,
    captureFailure,
    publish,
    mounted,
    setFailure,
    setLaunchedProfileId,
  ]);

  /** Una configuración guardada: se arranca sin tocarla ni crear otra. */
  const launchSaved = useCallback(async () => {
    if (savedId === null || launching || unsupported) return;
    setLaunching(true);
    setConfirmError(null);
    setFailure(null);
    try {
      setLaunchedProfileId(savedId);
      if (engineId === "basalt") {
        await command("start", savedId);
        return;
      }
      const answer = await (engineId === "strata" ? strataServiceStart : llamaServiceStart)(savedId);
      if (mounted.current) publish(answer);
    } catch (rejection) {
      if (mounted.current) await captureFailure(rejection);
    } finally {
      if (mounted.current) setLaunching(false);
    }
  }, [
    savedId,
    launching,
    unsupported,
    engineId,
    command,
    publish,
    captureFailure,
    mounted,
    setFailure,
    setLaunchedProfileId,
  ]);

  const launchLlama = useCallback(async () => {
    if (llama === null || launching || unsupported) return;
    setLaunching(true);
    setConfirmError(null);
    setFailure(null);
    try {
      let profileId: string | null = null;
      // Uno guardado con los mismos valores se reutiliza (mismo criterio que
      // Basalt y Strata).
      try {
        profileId = findEquivalentLlama(await llamaProfilesList(), llama.values)?.profile.id ?? null;
      } catch {
        // Sin lista: se crea el perfil.
      }
      if (!mounted.current) return;
      if (profileId === null) {
        try {
          const envelope = await llamaProfilesCreate({ id: "", name: llama.name, ...llama.values });
          if (!mounted.current) return;
          profileId = envelope.profile.id;
          notifyProfilesChanged();
        } catch (rejection) {
          if (mounted.current) setConfirmError(describeRejection(rejection, i18nRef.current));
          return;
        }
      }
      setLaunchedProfileId(profileId);
      const answer = await llamaServiceStart(profileId);
      if (!mounted.current) return;
      publish(answer);
    } catch (rejection) {
      if (!mounted.current) return;
      await captureFailure(rejection);
    } finally {
      if (mounted.current) setLaunching(false);
    }
  }, [llama, launching, unsupported, publish, captureFailure, mounted, setFailure, setLaunchedProfileId]);

  const launch = useCallback(async () => {
    if (savedId !== null) {
      await launchSaved();
    } else if (engineId === "strata") {
      await launchStrata();
    } else if (engineId === "llama-cpp") {
      await launchLlama();
    } else {
      await launchBasalt();
    }
  }, [savedId, engineId, launchSaved, launchBasalt, launchStrata, launchLlama]);

  // «Detener» siempre disponible: la parada del supervisor es idempotente
  // (sin ejecución en curso no hace nada y devuelve el estado de reposo).
  // Sirve igual para Basalt y para Strata (el supervisor es el mismo).
  const stop = useCallback(async () => {
    setStopError(null);
    try {
      await command("stop", launchedProfileId ?? "");
    } catch (rejection) {
      if (mounted.current) setStopError(describeRejection(rejection, i18nRef.current));
    }
  }, [command, launchedProfileId, mounted]);

  return {
    launching,
    confirmError,
    createdProfile,
    createdStrataProfile,
    stopError,
    overrideConfirmed,
    setOverrideConfirmed,
    strataCardsApplying,
    launch,
    stop,
  };
}

export type GuidedLaunch = ReturnType<typeof useGuidedLaunch>;
