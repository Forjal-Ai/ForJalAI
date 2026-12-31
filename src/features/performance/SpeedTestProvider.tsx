/**
 * Prueba de velocidad en curso, por encima de las páginas: cambiar de una a
 * otra no la toca, y al recargar la interfaz se reengancha a lo que diga Rust.
 * Se consulta una vez al montar y 1/s solo mientras haya una prueba.
 */
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { isTauriRuntime } from "../../lib/engine";
import {
  speedTestCancel,
  speedTestStart,
  speedTestStatus,
  tuneUpStart,
  type SpeedTestRequestDto,
  type SpeedTestStatusDto,
} from "../../lib/speedTest";
import { useSupervisorStatus } from "../../lib/supervisorStatus";

const POLL_MS = 1_000;

export interface SpeedTest extends SpeedTestStatusDto {
  /** Se rechaza si no se pudo empezar. */
  start: (request: SpeedTestRequestDto) => Promise<void>;
  /** Empieza a afinar una configuración. Como `start`: es lo mismo por dentro. */
  tune: (profileId: string) => Promise<void>;
  cancel: () => Promise<void>;
}

const SpeedTestContext = createContext<SpeedTest | null>(null);

export function SpeedTestProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<SpeedTestStatusDto>({ running: null, last: null });
  const { refresh: refreshSupervisor } = useSupervisorStatus();
  /** Solo cuenta la última respuesta pedida: una consulta lenta no pisa el
   *  principio ni el final de otra prueba. */
  const latest = useRef(0);

  const take = useCallback(async (ask: () => Promise<SpeedTestStatusDto>) => {
    const mine = ++latest.current;
    const answer = await ask();
    if (latest.current === mine) setStatus(answer);
  }, []);
  const poll = useCallback(() => {
    // Un fallo suelto no borra lo que ya se sabía: se vuelve a consultar.
    void take(speedTestStatus).catch(() => {});
  }, [take]);

  useEffect(() => {
    if (isTauriRuntime()) poll();
  }, [poll]);
  const { running, last } = status;
  useEffect(() => {
    if (running === null) return;
    const timer = window.setInterval(poll, POLL_MS);
    return () => window.clearInterval(timer);
  }, [running, poll]);

  // El motor lo arranca y lo para Rust: sin esto, el resto de la app no se
  // enteraría hasta la siguiente orden.
  const step = running === null ? null : `${running.side}:${running.step}:${running.tune?.attempt ?? ""}`;
  const seen = useRef<string | null>(null);
  useEffect(() => {
    if (seen.current === step) return;
    seen.current = step;
    void refreshSupervisor();
  }, [step, refreshSupervisor]);

  const value = useMemo<SpeedTest>(
    () => ({
      running,
      last,
      start: (request) => take(() => speedTestStart(request)),
      tune: (profileId) => take(() => tuneUpStart(profileId)),
      cancel: () => take(speedTestCancel),
    }),
    [running, last, take],
  );
  return <SpeedTestContext.Provider value={value}>{children}</SpeedTestContext.Provider>;
}

export function useSpeedTest(): SpeedTest {
  const value = useContext(SpeedTestContext);
  if (value === null) throw new Error("useSpeedTest necesita SpeedTestProvider");
  return value;
}
