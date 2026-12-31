/**
 * Preparación del entorno Python de una instalación hecha por la app
 * (botón «Preparar»): crea el entorno con el Python base detectado e
 * instala sus bibliotecas, ejecutando SIEMPRE por la capa de procesos. Solo
 * instalaciones CON recibo de la app (el backend lo exige). Es idempotente:
 * un entorno válido se conserva; uno no válido se reconstruye.
 *
 * UNA sola a la vez (el backend lo garantiza), progreso por fase +
 * cancelación colaborativa, estado recuperable en el remontaje y mensaje de
 * resultado (lista / preparada con componentes que pone el usuario /
 * fallida / cancelada).
 *
 * Un solo consumidor, `useEngineOffers` (T6): las tarjetas y las versiones
 * instaladas enseñan la misma preparación.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { isTauriRuntime } from "../../../lib/engine";
import { useI18n } from "../../../i18n/I18nProvider";
import type { EngineInstallationDto } from "../../../lib/engineInstallations";
import {
  asInstallCommandError,
  EngineInstallError,
  enginePrepare,
  enginePrepareCancel,
  enginePrepareStatus,
  type PrepareProgressDto,
  type PrepareReportDto,
} from "../../../lib/engineInstaller";

/** Preparación en curso vista por la interfaz. */
export interface PrepareJobView {
  installationId: string;
  progress: PrepareProgressDto | null;
}

function asInstallError(error: unknown): EngineInstallError {
  // T3b 4b-3: el mensaje de Rust (texto con código) se conserva tal cual.
  return asInstallCommandError(error);
}

export interface EnginePrepareOptions {
  /** Nombre legible de un motor por su id (para el mensaje de resultado). */
  displayName: (engineId: string) => string;
  /** Se llama al terminar (bien, mal o cancelada): la instalación cambió. */
  onFinished?: () => void;
}

export function useEnginePrepare({ displayName, onFinished }: EnginePrepareOptions) {
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  const [prepareJob, setPrepareJob] = useState<PrepareJobView | null>(null);
  const [prepareError, setPrepareError] = useState<EngineInstallError | null>(null);
  const [prepareMessage, setPrepareMessage] = useState<string | null>(null);
  // Reintento visible: ¿el fallo mostrado es de un NUEVO intento (el usuario
  // pulsó «Preparar» tras un fallo anterior)? El mensaje lo indica para que
  // sea evidente que la interfaz reintentó (no que un error viejo sigue
  // visible).
  const [prepareErrorIsRetry, setPrepareErrorIsRetry] = useState(false);
  // Contador de intentos de preparación (por montaje): se incrementa en cada
  // «Preparar» pulsado. >1 al fallar = reintento.
  const prepareAttemptRef = useRef(0);
  /** La preparación en curso la lanzó este montaje: la cierra su promesa. */
  const ownPrepare = useRef(false);

  const runPrepare = useCallback(
    /** `null` = no se ha preparado: ha fallado o se ha cancelado. */
    async (installation: Pick<EngineInstallationDto, "id">): Promise<PrepareReportDto | null> => {
      // Se limpia el mensaje/error anterior y se cuenta el intento (la fase
      // en curso se muestra: `prepareJob`).
      prepareAttemptRef.current += 1;
      const attempt = prepareAttemptRef.current;
      ownPrepare.current = true;
      setPrepareJob({ installationId: installation.id, progress: null });
      setPrepareError(null);
      setPrepareMessage(null);
      setPrepareErrorIsRetry(false);
      try {
        const report = await enginePrepare(installation.id, (progress) => {
          // Actualización del canal: se aplica solo si la vista sigue
          // siendo ESTA preparación.
          setPrepareJob((current) =>
            current !== null && current.installationId === installation.id
              ? { ...current, progress }
              : current,
          );
        });
        // Resultado: la instalación SIEMPRE existe; se declara su estado.
        const name = displayName(report.engineId);
        if (report.ready) {
          setPrepareMessage(i18nRef.current.t.engines.prepareReady(name, report.version));
        } else {
          setPrepareMessage(
            i18nRef.current.t.engines.preparePending(
              name,
              report.version,
              report.dependencies.pendingCount,
            ),
          );
        }
        return report;
      } catch (error) {
        const normalized = asInstallError(error);
        if (normalized.code === "cancelled") {
          // La cancelación NO es un fallo: la instalación sigue existiendo.
          setPrepareMessage(i18nRef.current.t.engines.prepareCancelled);
        } else {
          setPrepareError(normalized);
          // Si vuelve a fallar (intento > 1), el mensaje indica que es un
          // NUEVO intento (no un error viejo).
          setPrepareErrorIsRetry(attempt > 1);
        }
        return null;
      } finally {
        ownPrepare.current = false;
        setPrepareJob(null);
        onFinished?.();
      }
    },
    [displayName, onFinished],
  );

  /** Cancela la preparación en curso (colaborativa). El rechazo `cancelled`
   *  de la invocación lo trata su `catch` (mensaje «cancelada»). */
  const cancelPrepare = useCallback(async () => {
    try {
      await enginePrepareCancel();
    } catch (error) {
      setPrepareError(asInstallError(error));
    }
  }, []);

  // En el MONTAJE se recupera el estado de una preparación en curso (el
  // canal de la invocación anterior ya no tiene oyente, pero el backend
  // conserva el estado). Mientras hay preparación, sondeo del estado (1/s)
  // con fusión que nunca pisa una actualización más reciente.
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    void (async () => {
      try {
        const status = await enginePrepareStatus();
        if (!disposed && status.inProgress && status.installationId !== null) {
          setPrepareJob({
            installationId: status.installationId,
            progress: status.progress,
          });
        }
      } catch {
        // Recuperar el estado no es fatal: sin él, la interfaz simplemente
        // no ofrece una preparación en curso que no puede verificar.
      }
    })();
    return () => {
      disposed = true;
    };
  }, []);

  const prepareBusy = prepareJob !== null;
  useEffect(() => {
    if (!prepareBusy) return;
    const timer = window.setInterval(() => {
      void (async () => {
        try {
          const status = await enginePrepareStatus();
          if (status.inProgress && status.installationId !== null) {
            setPrepareJob((current) =>
              current !== null && current.installationId === status.installationId
                ? {
                    ...current,
                    progress: status.progress ?? current.progress,
                  }
                : current,
            );
          } else if (!status.inProgress && !ownPrepare.current) {
            // Seguía de una visita anterior y acabó: se libera y se relee.
            setPrepareJob(null);
            onFinished?.();
          }
        } catch {
          // Se conserva el último estado conocido.
        }
      })();
    }, 1000);
    return () => window.clearInterval(timer);
  }, [prepareBusy, onFinished]);

  return {
    prepareJob,
    prepareBusy,
    prepareError,
    prepareMessage,
    prepareErrorIsRetry,
    runPrepare,
    cancelPrepare,
  };
}

export type EnginePrepare = ReturnType<typeof useEnginePrepare>;
