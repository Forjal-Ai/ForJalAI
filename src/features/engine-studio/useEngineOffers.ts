/**
 * Lo que se puede hacer con los motores de este equipo: instalar, preparar o
 * pasar a una versión nueva (lo pinta `EnginePanel`). Una sola operación a la
 * vez para todos los motores: es lo que admite el backend.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import type { EngineInstallationDto } from "../../lib/engineInstallations";
import { useEngineInstall } from "./hooks/useEngineInstall";
import { useEnginePrepare } from "./hooks/useEnginePrepare";
import { useEngineRows } from "./useEngineRows";
import { useEngineSwap } from "./useEngineSwap";

export interface EngineOffersOptions {
  /** Cambió lo que hay instalado o preparado. */
  onChanged?: () => void;
}

export function useEngineOffers({ onChanged }: EngineOffersOptions = {}) {
  const { supported, rows, error, warnings, reload } = useEngineRows();

  const displayName = useCallback(
    (engineId: string) =>
      rows?.find((row) => row.engine.id === engineId)?.engine.displayName ?? engineId,
    [rows],
  );

  const changed = useCallback(() => {
    void reload();
    onChanged?.();
  }, [reload, onChanged]);

  const prepare = useEnginePrepare({ displayName, onFinished: changed });
  // Un solo trabajo de instalación para todos los motores (el backend solo
  // admite uno): el motor se elige al instalar.
  const job = useEngineInstall();
  const { runInstall, cancelInstall, installJob } = job;
  const swap = useEngineSwap({
    enabled: supported && rows !== null,
    installer: job,
    preparer: prepare,
  });
  // Al terminar (también uno que seguía de una visita anterior) se relee.
  const installing = installJob !== null;
  const wasInstalling = useRef(false);
  useEffect(() => {
    if (wasInstalling.current && !installing) changed();
    wasInstalling.current = installing;
  }, [installing, changed]);
  /** Motor del último intento: su nombre va en la frase del fallo. */
  const [attemptedEngineId, setAttemptedEngineId] = useState<string | null>(null);

  const install = useCallback(
    (engineId: string, version: string, acceptIncompatible = false) => {
      setAttemptedEngineId(engineId);
      void runInstall(engineId, version, acceptIncompatible);
    },
    [runInstall],
  );
  const cancel = useCallback(() => {
    if (installJob !== null) setAttemptedEngineId(installJob.engineId);
    void cancelInstall();
  }, [installJob, cancelInstall]);
  const runPrepare = useCallback(
    (installation: EngineInstallationDto) => void prepare.runPrepare(installation),
    [prepare],
  );

  return {
    supported,
    rows,
    error,
    warnings,
    displayName,
    /** Vuelve a leer los motores (p. ej. se consultó la fuente oficial). */
    reload,
    /** Algo cambió fuera de aquí: relee y avisa. */
    changed,
    installJob,
    installError: job.installError,
    installErrorVersion: job.installErrorVersion,
    installReport: job.installReport,
    installCancelled: job.installCancelled,
    attemptedEngineId,
    install,
    /** Poner el motor que es para la tarjeta de este equipo. */
    swap,
    cancelInstall: cancel,
    prepare,
    runPrepare,
  };
}

export type EngineOffersState = ReturnType<typeof useEngineOffers>;
