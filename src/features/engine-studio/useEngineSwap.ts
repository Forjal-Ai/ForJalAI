/**
 * Poner el motor que es para la tarjeta de este equipo (T11, fase 2).
 *
 * El de llama.cpp se cambia: el que hay no se borra hasta que el nuevo está en su sitio y ve la
 * tarjeta, y la carpeta es la misma, así que los perfiles no se enteran. A Strata no se le quita
 * nada: baja él, al lado, el que le falta. Si algo falla, todo sigue como estaba.
 */
import { useCallback, useEffect, useState } from "react";
import { engineCardFit, readyToSwap, type CardFitDto } from "../../lib/cardFit";
import { asInstallCommandError, type EngineInstallError } from "../../lib/engineInstaller";
import type { EngineInstall } from "./hooks/useEngineInstall";
import type { EnginePrepare } from "./hooks/useEnginePrepare";
import { useMounted } from "./guided/useMounted";

export function useEngineSwap({
  enabled,
  installer,
  preparer,
  onSwapped,
}: {
  /** `false` fuera del escritorio, o si no hace falta mirarlo todavía. */
  enabled: boolean;
  /** Quienes llevan la instalación y la preparación en esta pantalla. */
  installer: EngineInstall;
  preparer: EnginePrepare;
  /** El motor nuevo ya está puesto. */
  onSwapped?: () => void;
}) {
  const mounted = useMounted();
  const { installJob, runInstall, cancelInstall, installError } = installer;
  const { prepareJob, runPrepare, cancelPrepare, prepareError } = preparer;
  const [fits, setFits] = useState<CardFitDto[]>([]);
  const [asking, setAsking] = useState(false);
  const [failed, setFailed] = useState<EngineInstallError | null>(null);
  /** Strata ha terminado bien, pero sigue sin motor para esta tarjeta. */
  const [unsolved, setUnsolved] = useState(false);

  const read = useCallback(async (): Promise<CardFitDto[]> => {
    // Si no se puede mirar, no se dice nada: arrancar sigue siendo posible.
    const all = await engineCardFit().catch(() => []);
    if (mounted.current) setFits(all);
    return all;
  }, [mounted]);

  // Al terminar cualquier trabajo, también uno que venía de otra pantalla, se vuelve a mirar.
  const working = installJob !== null || prepareJob !== null;
  useEffect(() => {
    if (enabled && !working) void read();
  }, [enabled, working, read]);

  /** `stop` = parar el motor en marcha, que tiene sus archivos abiertos; `null` = no hay. */
  const swap = async (fit: CardFitDto, stop: (() => Promise<unknown>) | null): Promise<void> => {
    const missing = fit.problem === "missing";
    setFailed(null);
    setUnsolved(false);
    setAsking(true);
    try {
      await stop?.();
      if (!missing) await readyToSwap(fit);
    } catch (rejection) {
      if (mounted.current) setFailed(asInstallCommandError(rejection));
      return;
    } finally {
      if (mounted.current) setAsking(false);
    }
    const report = missing
      ? await runPrepare({ id: fit.installationId })
      : await runInstall(fit.engineId, fit.version, false, true);
    if (report === null) return;
    if (missing && (await read()).some((one) => one.engineId === fit.engineId)) {
      if (mounted.current) setUnsolved(true);
      return;
    }
    if (mounted.current) onSwapped?.();
  };

  return {
    fitOf: (engineId: string | null): CardFitDto | null =>
      fits.find((fit) => fit.engineId === engineId) ?? null,
    /** Lo que se está haciendo con ese motor, si lo hay. */
    jobOf: (fit: CardFitDto) => ({
      install: installJob?.engineId === fit.engineId ? installJob : null,
      prepare: prepareJob?.installationId === fit.installationId ? prepareJob : null,
    }),
    errorOf: (fit: CardFitDto): EngineInstallError | null =>
      failed ?? (fit.problem === "missing" ? prepareError : installError),
    unsolved,
    /** Preguntando de dónde bajarlo, antes de que haya progreso que enseñar. */
    asking,
    /** El backend solo admite un trabajo a la vez. */
    working,
    swap: (fit: CardFitDto, stop: (() => Promise<unknown>) | null) => void swap(fit, stop),
    cancel: (fit: CardFitDto) =>
      void (fit.problem === "missing" ? cancelPrepare() : cancelInstall()),
  };
}

export type EngineSwap = ReturnType<typeof useEngineSwap>;
