/**
 * Instalación del paquete de un motor (la interfaz solo envía `engineId` +
 * `version`: el backend resuelve asset, digest, archive y ruta, y REVALIDA
 * la compatibilidad antes de instalar). Al terminar, la preparación del
 * entorno Python es fase más de la MISMA operación y su resultado viaja en
 * `preparation`.
 *
 * UNA sola operación a la vez (el backend la garantiza: plaza compartida
 * —la segunda concurrente recibe `installInProgress`), progreso por
 * `Channel` (bytes reales, nunca porcentajes inventados), cancelación
 * colaborativa y estado recuperable en un remontaje (`engine_install_status`
 * + sondeo 1/s mientras hay trabajo).
 *
 * Un solo consumidor, `useEngineOffers` (T6): las tarjetas y la tabla de
 * «Versiones» enseñan la misma instalación.
 */

import { useCallback, useEffect, useState } from "react";
import {
  asInstallCommandError,
  EngineInstallError,
  engineInstall,
  engineInstallCancel,
  engineInstallStatus,
  type InstallPhaseDto,
  type InstallProgressDto,
  type InstallReportDto,
  type InstallStatusDto,
} from "../../../lib/engineInstaller";

/** Lo que la interfaz ve de una instalación en curso: motor, versión y
 *  último progreso conocido (lo alimenta el canal de la invocación local o
 *  la recuperación por `engine_install_status` en un remontaje). */
export interface InstallJobView {
  engineId: string;
  version: string;
  progress: InstallProgressDto | null;
}

/** Orden de las fases (comparación monótona de progreso): la preparación
 *  del entorno Python es fase más de la MISMA operación
 *  (creatingEnvironment → installingPackages → verifyingEnvironment). */
function phaseRank(phase: InstallPhaseDto): number {
  if (phase === "verifyingEnvironment") return 5;
  if (phase === "installingPackages") return 4;
  if (phase === "creatingEnvironment") return 3;
  if (phase === "verifying") return 2;
  if (phase === "extracting") return 1;
  return 0;
}

/** ¿`candidate` es más reciente que `current`? Regla monótona: fase más
 *  alta, o la misma fase con más bytes recibidos. Evita que una respuesta
 *  de sondeo retrasada pise una actualización del canal más reciente. */
function progressIsNewer(
  candidate: InstallProgressDto,
  current: InstallProgressDto | null,
): boolean {
  if (current === null) return true;
  if (phaseRank(candidate.phase) !== phaseRank(current.phase)) {
    return phaseRank(candidate.phase) > phaseRank(current.phase);
  }
  return (candidate.receivedBytes ?? -1) >= (current.receivedBytes ?? -1);
}

/** Vista de la instalación en curso según el estado del backend; `null`
 *  si no hay ninguna (el backend es la autoridad de qué se está
 *  instalando). */
function jobFromStatus(status: InstallStatusDto): InstallJobView | null {
  if (!status.inProgress || status.engineId === null || status.version === null) {
    return null;
  }
  return {
    engineId: status.engineId,
    version: status.version,
    progress: status.progress,
  };
}

function asInstallError(error: unknown): EngineInstallError {
  // T3b 4b-3: el mensaje de Rust (texto con código) se conserva tal cual.
  return asInstallCommandError(error);
}

export type EngineInstall = ReturnType<typeof useEngineInstall>;

export function useEngineInstall() {
  const [installJob, setInstallJob] = useState<InstallJobView | null>(null);
  const [installError, setInstallError] = useState<EngineInstallError | null>(null);
  // Versión cuyo rechazo se muestra (la frase llana del modo Sencillo la
  // nombra: «No se pudo instalar Basalt 0.7.2: …»).
  const [installErrorVersion, setInstallErrorVersion] = useState<string | null>(null);
  const [installCancelled, setInstallCancelled] = useState(false);
  const [installReport, setInstallReport] = useState<InstallReportDto | null>(null);

  /** Aplica el estado del backend a la vista del trabajo (fusión monótona:
   *  el backend es la autoridad de qué se está instalando; el progreso solo
   *  avanza). */
  const applyStatus = useCallback((status: InstallStatusDto) => {
    setInstallJob((current) => {
      const incoming = jobFromStatus(status);
      if (incoming === null) {
        // El backend ya no tiene instalación en curso: la vista se libera
        // (si la invocación local sigue viva, su `finally` la cerrará
        // también).
        return null;
      }
      if (current === null) return incoming;
      if (current.engineId !== incoming.engineId || current.version !== incoming.version) {
        // El backend instala OTRA instalación: manda el backend.
        return incoming;
      }
      // La misma instalación: el progreso solo avanza (monótono).
      if (
        incoming.progress !== null &&
        (current.progress === null || progressIsNewer(incoming.progress, current.progress))
      ) {
        return { ...current, progress: incoming.progress };
      }
      return current;
    });
  }, []);

  const runInstall = useCallback(
    /** El informe si se ha instalado; `null` si ha fallado o se ha cancelado. */
    async (
      forEngineId: string,
      version: string,
      acceptIncompatible: boolean,
      replace = false,
    ): Promise<InstallReportDto | null> => {
      setInstallJob({ engineId: forEngineId, version, progress: null });
      setInstallError(null);
      setInstallErrorVersion(null);
      setInstallCancelled(false);
      setInstallReport(null);
      try {
        const report = await engineInstall(
          forEngineId,
          version,
          (progress) => {
            // Actualización del canal (≤4/s de bytes): se aplica solo si la
            // vista sigue siendo esta invocación.
            setInstallJob((current) =>
              current !== null && current.engineId === forEngineId && current.version === version
                ? { ...current, progress }
                : current,
            );
          },
          acceptIncompatible,
          replace,
        );
        setInstallReport(report);
        return report;
      } catch (error) {
        const normalized = asInstallError(error);
        if (normalized.code === "cancelled") {
          // La cancelación NO es un fallo: se declara como tal (no se ha
          // instalado nada; la preparación se limpió).
          setInstallCancelled(true);
        } else {
          setInstallError(normalized);
          setInstallErrorVersion(version);
        }
        return null;
      } finally {
        // La vista se libera solo si sigue siendo ESTA invocación (un
        // remontaje pudo haberla recuperado para otro contexto).
        setInstallJob((current) =>
          current !== null && current.engineId === forEngineId && current.version === version
            ? null
            : current,
        );
      }
    },
    [],
  );

  /** Cancela la instalación en curso (colaborativa: el backend la recoge
   *  entre chunks/entradas; la preparación se limpia y la plaza se libera).
   *  El rechazo `cancelled` de la invocación lo trata su `catch`. */
  const cancelInstall = useCallback(async () => {
    try {
      await engineInstallCancel();
    } catch (error) {
      setInstallError(asInstallError(error));
    }
  }, []);

  // En el MONTAJE se recupera el estado de una
  // instalación en curso (el canal de la invocación anterior ya no tiene
  // oyente, pero el backend conserva el estado: qué motor/versión + último
  // progreso conocido).
  useEffect(() => {
    let disposed = false;
    void (async () => {
      try {
        const status = await engineInstallStatus();
        if (!disposed) applyStatus(status);
      } catch {
        // Recuperar el estado no es fatal: sin él, la interfaz simplemente
        // no ofrece una instalación en curso que no puede verificar.
      }
    })();
    return () => {
      disposed = true;
    };
  }, [applyStatus]);

  // Mientras hay instalación en curso, sondeo del estado (1/s): el canal
  // entrega las actualizaciones en vivo de la invocación local; el sondeo
  // cubre el caso del remontaje (canal viejo muerto). La fusión es
  // monótona: una respuesta retrasada nunca pisa una más reciente.
  const installBusy = installJob !== null;
  useEffect(() => {
    if (!installBusy) return;
    const timer = window.setInterval(() => {
      void (async () => {
        try {
          applyStatus(await engineInstallStatus());
        } catch {
          // Se conserva el último estado conocido.
        }
      })();
    }, 1000);
    return () => window.clearInterval(timer);
  }, [installBusy, applyStatus]);

  return {
    installJob,
    installError,
    installErrorVersion,
    installCancelled,
    installReport,
    runInstall,
    cancelInstall,
  };
}
